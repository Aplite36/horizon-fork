//! A bobber's `Entity.move` and `applyEffectsFromBlocks` in `FishingHook.tick`, which the server
//! and its clients both run.
use super::{FishingHost, NpcHook, RemoteHook, SIZE, bounds};
use horizon_client::{
    collisions::{PowderSnowSubject, SceneCollisions},
    entities::{
        body_blocks::{BodyOnBlocks, BounceRules},
        check_body_support, move_applies,
    },
    falling_block::{enters_powder_snow, inside_blocks},
    motion::{block_speed_factor_at, bubble_column_at},
    projectiles::{honey_slide, projectile_bubble_push, stuck_speed_of},
};
use horizon_core::geometry::Vec3;
use horizon_world::{
    entity_move::{MovementRecord, MoverType, horizontal_axis_blocked, scale_by_block_speed},
    ground_support::GroundState,
};

/// What `Entity.move` reads and writes of a bobber.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HookMotion {
    pub position: Vec3,
    pub velocity: Vec3,
    pub on_ground: bool,
    /// `Entity.stuckSpeedMultiplier`, zero unless the last move ended in a cobweb or powder snow.
    pub stuck: Vec3,
    /// `Entity.fallDistance`, which only the server counts.
    pub fall_distance: f64,
}

/// A hook that keeps the fields of a [`HookMotion`] as its own.
macro_rules! keeps_motion {
    ($($hook:ty),*) => {$(
        impl $hook {
            pub fn motion(&self) -> HookMotion {
                HookMotion {
                    position: self.position,
                    velocity: self.velocity,
                    on_ground: self.on_ground,
                    stuck: self.stuck,
                    fall_distance: self.fall_distance,
                }
            }
            pub fn set_motion(&mut self, motion: HookMotion) {
                self.position = motion.position;
                self.velocity = motion.velocity;
                self.on_ground = motion.on_ground;
                self.stuck = motion.stuck;
                self.fall_distance = motion.fall_distance;
            }
        }
    )*};
}
keeps_motion!(super::Hook, RemoteHook, NpcHook);

/// `FishingHook.tick` from its `move` on, for hook `id`. `flying`: it has not met water yet, so
/// the ground or a wall stops it.
pub fn move_hook<H: FishingHost + ?Sized>(h: &mut H, id: u32, flying: bool, m: &mut HookMotion) {
    let mut gate = horizon_client::move_gate::armed(
        h.loop_context(),
        id,
        "minecraft:fishing_bobber",
        MoverType::SelfMovement,
        m.velocity,
    );
    let mut wanted = gate.delta();
    if m.stuck.length_squared() > 1.0e-7 {
        wanted = wanted.multiply(m.stuck);
        m.stuck = Vec3::ZERO;
        m.velocity = Vec3::ZERO;
    }
    let mut scene = SceneCollisions {
        world: h.world(),
        binding: h.collision_binding(),
        subject: Some(PowderSnowSubject::falling(m.fall_distance)),
    };
    let from = m.position;
    let moved = horizon_client::move_gate::scene_resolve(
        &mut gate,
        &mut scene,
        bounds(from),
        wanted,
        0.0,
        m.on_ground,
    )
    .unwrap_or(Vec3::ZERO);
    let applied = move_applies(wanted, moved);
    if applied {
        m.position = from.add_vector(moved);
    }
    let horizontal =
        horizontal_axis_blocked(wanted.x, moved.x) || horizontal_axis_blocked(wanted.z, moved.z);
    if wanted.y != 0.0 || !h.is_remote() {
        m.on_ground = wanted.y < 0.0 && moved.y != wanted.y;
    }
    let mut support = GroundState::default();
    check_body_support(
        &mut scene,
        m.position,
        bounds(m.position),
        m.on_ground,
        Some(moved),
        None,
        &mut support,
    );
    let on_blocks = BodyOnBlocks {
        world: h.world(),
        facts: h.facts(),
        blocks: h.movement_properties(),
        position: m.position,
        support: support.supporting_block,
    };
    let rules = BounceRules {
        gravity: f64::from(0.03_f32),
        air_drag: 0.98,
        bounciness: 0.0,
        living: false,
    };
    m.velocity = on_blocks.restitute(rules, m.velocity, wanted, moved);
    let factor = block_speed_factor_at(
        h.world(),
        h.movement_properties(),
        h.loop_context(),
        m.position,
        support.supporting_block,
    );
    m.velocity = scale_by_block_speed(m.velocity, factor);
    m.velocity = on_blocks.slime_step(m.on_ground, m.velocity);
    let record = MovementRecord {
        from,
        to: m.position,
        original: applied.then_some(wanted),
    };
    let known = m.velocity;
    let surfaces = block_effects(h, m, record);
    h.entity_powder_snow_particles(from, m.position, bounds(m.position), known, false);
    if !h.is_remote() {
        for top in surfaces {
            h.bubble_column_particles(top);
        }
        m.fall_distance = if m.on_ground {
            0.0
        } else {
            h.hook_fall_after_move(m.fall_distance, record)
        };
    }
    if flying && (m.on_ground || horizontal) {
        m.velocity = Vec3::ZERO;
    }
    m.velocity = m.velocity.scale(0.92);
}

/// `Entity.checkInsideBlocks` of a bobber: the blocks its move went through hold it, slide it
/// or push it. Returns the bubble columns it is at the top of.
fn block_effects<H: FishingHost + ?Sized>(
    h: &H,
    m: &mut HookMotion,
    record: MovementRecord,
) -> Vec<horizon_core::position::BlockPos> {
    let (world, facts) = (h.world(), h.facts());
    let mut surfaces = Vec::new();
    inside_blocks(
        bounds,
        record.from,
        record.to,
        record.original,
        |p, precise, start, end| {
            let state = world.block(p.x, p.y, p.z);
            if state == world.air {
                return true;
            }
            let name = &*facts.get(state).name;
            if let Some(stuck) = stuck_speed_of(name) {
                let held = name != "minecraft:powder_snow"
                    || enters_powder_snow(p, m.fall_distance, bounds(start), end.subtract(start));
                if held {
                    m.stuck = stuck;
                    m.fall_distance = 0.0;
                }
                return held;
            }
            if name == "minecraft:honey_block" {
                let cell = [p.x, p.y, p.z];
                if let Some(slid) = honey_slide(m.velocity, m.position, m.on_ground, SIZE, cell) {
                    m.velocity = slid;
                    m.fall_distance = 0.0;
                }
            } else if precise
                && let Some(column) =
                    bubble_column_at(world, h.block_registry(), facts, h.collision_binding(), p)
            {
                m.velocity.y += projectile_bubble_push(column.drag, column.surface);
                if column.surface {
                    surfaces.push(p);
                } else {
                    m.fall_distance = 0.0;
                }
            }
            true
        },
    );
    surfaces
}
