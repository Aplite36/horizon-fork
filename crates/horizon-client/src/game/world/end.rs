//! The End: End portal frames filled with eyes of ender, End portal and End
//! gateway travel, the obsidian arrival platform, the exit portal and the End
//! sky. The dragon fight itself lives in game/mobs/dragon.rs: the podium is
//! inactive until the dragon dies.
use super::entity::{Entity, entity_lists_of, for_each_entity};
use super::initial_spawn::{SpawnChunkFailed, SpawnWait};
use super::nether_portal::{PROJECTILE_DELAY, PortalPass};
use super::{Dim, Game};
use horizon_client::{
    Result,
    containers::BlockEntity,
    environment::Environment,
    items::ItemStack,
    join_seq::{JoinSeq, Joined as _},
    mesher::Vertex,
    mobs::Who,
    particles::{ParticleOptions, ParticleType},
    portal_sections::PortalSections,
    projectiles::{Projectile, ProjectileKind},
    vanillagen::VanillaTerrain,
    world_spawn::PlayerSpawnFinder,
};
use horizon_core::{
    geometry::{Aabb, Vec3},
    position::BlockPos,
    random::{LegacyRandom, RandomSource},
};

use std::{collections::HashMap, sync::Arc};

/// `TicketType.PORTAL`'s timeout, in ticks.
const PORTAL_TICKET: u32 = 300;

/// The guest whose ender pearl `p` is, or the host (`Some(None)`); None for another shot.
pub(super) fn pearl_thrower(p: &horizon_client::projectiles::Projectile) -> Option<Option<u32>> {
    (p.kind == ProjectileKind::EnderPearl && p.owner == Some(Who::Player)).then_some(p.guest)
}

/// ServerLevel.END_SPAWN_POINT.
pub(super) const END_SPAWN: [i32; 3] = [100, 50, 0];

/// A gateway teleport waiting for its destination chunks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GatewayJob {
    /// TheEndGatewayBlockEntity.findOrCreateValidTeleportPos from this gateway.
    /// `exact` is the gateway's own `ExactTeleport`, read while its chunk is loaded.
    Find { gateway: [i32; 3], exact: bool },
    /// A known exit (exact, or findExitPosition around it).
    Known { exit: [i32; 3], exact: bool },
    /// No exit and not in the End: `getPortalPosition` returns null.
    NoDestination,
}

/// An entity travelling through an End gateway: the entity and the job that
/// finds where it lands (`TheEndGatewayBlockEntity.getPortalPosition`).
#[derive(Clone, Debug)]
pub(super) struct GatewayArrival {
    /// The entity, as it waits for the exit's chunks.
    traveller: Arriving,
    /// The gateway's exit, or the search for one.
    job: GatewayJob,
    /// The spot to load before the job is resolved.
    target: Vec3,
}

impl GatewayArrival {
    /// Destination chunk that must be loaded to resolve this arrival.
    pub(super) fn target_chunk(&self) -> (i32, i32) {
        (
            (self.target.x.floor() as i32) >> 4,
            (self.target.z.floor() as i32) >> 4,
        )
    }

    pub(super) fn live_id(&self) -> Option<u32> {
        match self.traveller {
            Arriving::Live(id) => Some(id),
            Arriving::Pearl(_) => None,
        }
    }

    pub(super) fn pearl_id(&self) -> Option<u32> {
        match &self.traveller {
            Arriving::Pearl(pearl) => Some(pearl.id),
            Arriving::Live(_) => None,
        }
    }
}

#[cfg(test)]
impl GatewayArrival {
    pub(super) fn live_for_test(id: u32, exit: [i32; 3]) -> Self {
        Self::for_test(Arriving::Live(id), exit)
    }

    pub(super) fn pearl_for_test(pearl: Projectile, exit: [i32; 3]) -> Self {
        Self::for_test(Arriving::Pearl(Box::new(pearl)), exit)
    }

    fn for_test(traveller: Arriving, exit: [i32; 3]) -> Self {
        Self {
            traveller,
            job: GatewayJob::Known { exit, exact: true },
            target: Vec3::new(
                f64::from(exit[0]) + 0.5,
                f64::from(exit[1]),
                f64::from(exit[2]) + 0.5,
            ),
        }
    }
}

/// What waits at a gateway's exit.
#[derive(Clone, Debug)]
enum Arriving {
    /// A thrown ender pearl (projectiles are not saved).
    Pearl(Box<Projectile>),
    /// An ordinary entity remains live in this level while its destination loads.
    Live(u32),
}

impl GatewayJob {
    /// The spot to load for this gateway, before issuing any chunk tickets.
    pub(super) fn plan(
        dim: Dim,
        world: &horizon_client::world::World,
        gateway: [i32; 3],
    ) -> (Self, Vec3) {
        let job = GatewayJob::for_gateway(
            gateway,
            world
                .block_entities
                .get(&(gateway[0], gateway[1], gateway[2])),
        );
        // `getPortalPosition` creates a missing exit in the End alone: outside
        // it, a gateway without a saved exit has no destination.
        let job = match job {
            GatewayJob::Find { .. } if dim != Dim::End => GatewayJob::NoDestination,
            job => job,
        };
        let destination = match job {
            GatewayJob::Known { exit, .. } => Vec3::new(
                f64::from(exit[0]) + 0.5,
                f64::from(exit[1]),
                f64::from(exit[2]) + 0.5,
            ),
            GatewayJob::Find { gateway, .. } => {
                let d = glam::DVec2::new(f64::from(gateway[0]), f64::from(gateway[2]))
                    .normalize_or_zero()
                    * 1024.0;
                Vec3::new(d.x, 75.0, d.y)
            }
            GatewayJob::NoDestination => Vec3::ZERO,
        };
        (job, destination)
    }

    /// The source of a new exit must stay loaded until its block entity is updated.
    pub(super) fn source_chunk(self) -> Option<(i32, i32)> {
        match self {
            Self::Find { gateway, .. } => Some((gateway[0] >> 4, gateway[2] >> 4)),
            Self::Known { .. } | Self::NoDestination => None,
        }
    }

    /// TheEndGatewayBlockEntity.getPortalPosition, using the gateway block entity:
    /// its saved exit, or the search for one (which `getPortalPosition` runs in
    /// the End alone: see [`Game::gateway_job`]).
    fn for_gateway(gateway: [i32; 3], entity: Option<&BlockEntity>) -> Self {
        let configured = match entity {
            Some(BlockEntity::EndGateway(g)) => g.exit_portal.map(|exit| (exit, g.exact_teleport)),
            _ => None,
        };
        match configured {
            Some((exit, exact)) => Self::Known { exit, exact },
            None => Self::Find {
                gateway,
                exact: exact_teleport(entity),
            },
        }
    }
}

/// `TheEndGatewayBlockEntity.exactTeleport` of the block entity at a gateway
/// (false without one).
fn exact_teleport(entity: Option<&BlockEntity>) -> bool {
    matches!(entity, Some(BlockEntity::EndGateway(g)) if g.exact_teleport)
}

/// The end of `getPortalPosition`: the exit itself when the teleport is exact,
/// else the spot [`Game::resolve_gateway`] finds around it (`findExitPosition`).
fn exit_target(exit: [i32; 3], exact: bool, find: impl FnOnce([i32; 3]) -> [i32; 3]) -> [i32; 3] {
    if exact { exit } else { find(exit) }
}

/// `findOrCreateValidTeleportPos`'s `findTallestBlock(level, pos, 16, true)`.
const TALLEST_REACH: i32 = 16;
/// `findExitPosition`'s `findTallestBlock(level, exitPortal.above(2), 5, false)`.
pub(super) const FIND_EXIT_REACH: i32 = 5;

/// The chunks holding a block within `reach` of `around` in x and z.
pub(super) fn chunks_around(around: [i32; 3], reach: i32) -> impl Iterator<Item = (i32, i32)> {
    let span = move |v: i32| ((v - reach) >> 4)..=((v + reach) >> 4);
    span(around[2]).flat_map(move |cz| span(around[0]).map(move |cx| (cx, cz)))
}

/// `TeleportTransition` for a traveller through an End portal: where it
/// lands, the angles it faces (`None`: a relative rotation, so unchanged) and
/// whether the respawn block it named is gone.
pub(super) struct EndArrival {
    pub at: Vec3,
    pub yaw: Option<f32>,
    pub pitch: Option<f32>,
    pub missing_respawn_block: bool,
}

/// The one fallback when neither a level's own spawn nor the world spawn is set. Vanilla's
/// `LevelData.RespawnData.DEFAULT` names the Overworld's `BlockPos.ZERO`; the spawn finder
/// then raises that to a standing spot on the surface. Horizon's finders and column landings
/// override this block's height whenever the column is loaded, so the pre-finder default is
/// sea level at the origin column, the same for an End exit, a death with no respawn block
/// and a rider's vehicle (`respawn_at_world_spawn`): one helper, no second default.
const DEFAULT_SHARED_SPAWN: [i32; 3] = [0, 64, 0];

pub(super) fn fallback_spawn(own: Option<Vec3>, world: Option<[i32; 3]>) -> Vec3 {
    let s = own.unwrap_or_else(|| {
        let [x, y, z] = world.unwrap_or(DEFAULT_SHARED_SPAWN);
        Vec3::new(f64::from(x), f64::from(y), f64::from(z))
    });
    Vec3::new(s.x.floor() + 0.5, s.y, s.z.floor() + 0.5)
}

/// [`Game::end_arrival`] with the angles and the missing respawn block too:
/// `TeleportTransition` for a traveller through an End portal.
pub(super) fn end_arrival_transition(
    game: &mut Game<'_>,
    target: Vec3,
    finder: &mut Option<PlayerSpawnFinder>,
    own_point: bool,
) -> Result<Option<EndArrival>> {
    if game.dim == Dim::End {
        // EndPlatformFeature.createEndPlatform below the spawn point.
        let origin = [END_SPAWN[0], END_SPAWN[1] - 1, END_SPAWN[2]];
        for dz in -2..=2 {
            for dx in -2..=2 {
                for dy in -1..3 {
                    let p = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                    let name = if dy == -1 {
                        "minecraft:obsidian"
                    } else {
                        "minecraft:air"
                    };
                    // Portal arrivals rebuild the platform with drops enabled.
                    game.drop_previous_and_set(p, name)?;
                }
            }
        }
        game.native_portal_create("minecraft:the_end", origin);
        // EndPortalBlock.getPortalDestination: Direction.WEST.toYRot(),
        // the pitch a relative X_ROT of 0, so the traveller keeps its own.
        return Ok(Some(EndArrival {
            at: target,
            yaw: Some(90.0),
            pitch: None,
            missing_respawn_block: false,
        }));
    }
    // ServerPlayer.findRespawnPositionAndUseSpawnBlock: where the bed or
    // anchor puts the player, facing it and level; else the level's own
    // spawn point and angles.
    let mut target = target;
    let mut missing = false;
    if let Some(c) = game
        .respawn_config
        .filter(|c| own_point && c.dim == game.dim)
    {
        if !game.respawn_point_fails(c)
            && let Some((at, yaw, pitch)) = game.find_respawn_and_use(c, false)?
        {
            return Ok(Some(EndArrival {
                at,
                yaw: Some(yaw),
                pitch: Some(pitch),
                missing_respawn_block: false,
            }));
        }
        // TeleportTransition.missingRespawnBlock: the shared spawn, and
        // the player is told its spawn block is gone.
        target = fallback_spawn(game.spawn, game.level.world_spawn);
        missing = true;
    }
    // TeleportTransition.createDefault and missingRespawnBlock: the
    // respawn data's angles, which ServerPlayer.teleport sets whole. A
    // vehicle's rider keeps its own, as before.
    let angles = own_point.then_some(game.level.world_spawn_angle);
    let arrival = |at| EndArrival {
        at,
        yaw: angles.map(|[yaw, _]| yaw),
        pitch: angles.map(|[_, pitch]| pitch),
        missing_respawn_block: missing,
    };
    let (x, z) = (target.x.floor() as i32, target.z.floor() as i32);
    // PlayerSpawnFinder around the world spawn.
    if let Some(world) = game.level.world_spawn.filter(|w| w[0] == x && w[2] == z) {
        return Ok(match game.search_spawn(world, finder) {
            Ok(at) => Some(arrival(at)),
            Err(SpawnWait::Loading(chunk)) => {
                game.spawn_wait.push((game.dim, chunk));
                None
            }
            Err(SpawnWait::Failed(chunk)) => return Err(SpawnChunkFailed(chunk).into()),
        });
    }
    let y = game.land_column(x, z).map_or(target.y, f64::from);
    Ok(Some(arrival(Vec3::new(target.x, y, target.z))))
}

/// Ticks to cache a foreign-gateway exit resolved via `GatewayJob::Find` while concurrent
/// travellers arrive and the source owner applies the propagated `exit_portal` update.
pub(super) const RESOLVED_EXIT_TTL: u16 = 40;

/// Travellers and the chunks their exits keep loaded move with the level,
/// including levels other than the End. The player cooldown stays with the game.
#[derive(Default)]
pub(super) struct GatewayTravel {
    pub(super) travellers: HashMap<u32, horizon_client::end_gateway::Traveller>,
    /// The entities that went through a gateway, waiting for its exit.
    pub(super) arrivals: Vec<GatewayArrival>,
    /// The ids of those that a gateway moved in their own tick, after they touched
    /// the blocks on their way there: they touch none at the exit before the next.
    pub(super) came_out: Vec<u32>,
    /// The chunks kept loaded for those arrivals.
    pub(super) areas: Vec<(i32, i32)>,
    /// `Entity.placePortalTicket` of the pearls that came out of a gateway:
    /// the chunk each landed in, kept loaded for the ticks left of its
    /// `TicketType.PORTAL`, so that it can come down and take its owner there.
    pub(super) tickets: Vec<((i32, i32), u32)>,
}
#[derive(Default)]
pub(super) struct EndState {
    /// Ticks until the player can use a gateway again (TheEndGatewayBlockEntity cooldown).
    gateway_cooldown: u32,
    pub(super) travel: GatewayTravel,
    /// Every candidate chunk an exit search has tested
    /// (`findExitPortalXZPosTentative`), by the gateway whose exit it looks
    /// for: kept loaded with the areas until no traveller waits for that
    /// gateway, so that a retry never finds an earlier candidate unloaded.
    search: Vec<([i32; 3], Vec<(i32, i32)>)>,
    /// The Overworld generator, for stronghold positions (ServerLevel.findNearestMapStructure).
    locator: std::sync::Mutex<Option<Arc<VanillaTerrain>>>,
    /// Thrown eyes of ender in flight.
    pub(super) eyes: Vec<EyeOfEnder>,
    flash: EndFlash,
    /// Gateways waiting for their 3x3 footprint chunks to load before placing.
    pub(super) pending_gateways: Vec<[i32; 3]>,
    /// Per-chunk section palettes holding an End gateway (`PortalSections`):
    /// with no gateway block in any loaded palette (nearly always outside
    /// the End) the per-tick gateway scan reads nothing. Kept here rather
    /// than per level: the cache re-reads a swapped level's chunks, whose
    /// weak handles and map identity differ.
    pub(super) gateway_sections: horizon_client::portal_sections::PortalSections,
    /// Exits already created on this game for a foreign source gateway (`GatewayJob::Find`),
    /// paired with a short tick TTL (`RESOLVED_EXIT_TTL`), so concurrent arrivals from the same
    /// unsaved gateway share one exit portal before the source owner applies the propagated
    /// `exit_portal` update without retaining stale exits indefinitely.
    resolved_exits: horizon_core::fast_hash::FxHashMap<[i32; 3], ([i32; 3], u16)>,
}

/// EndFlashState: a purple flash in the End sky every 600 ticks that also
/// lights the world (the lightmap's sky factor).
#[derive(Default)]
struct EndFlash {
    seed: Option<i64>,
    offset: i32,
    duration: i32,
    intensity: f32,
    old_intensity: f32,
    x_angle: f32,
    y_angle: f32,
}
impl EndFlash {
    fn tick(&mut self, clock: i64) {
        let seed = clock.div_euclid(600);
        if self.seed != Some(seed) {
            let mut random = LegacyRandom::new(seed);
            random.next_float();
            let between = |r: &mut LegacyRandom, lo: i32, hi: i32| {
                r.next_int_bound(hi - lo + 1).unwrap_or(0) + lo
            };
            self.offset = between(&mut random, 0, 200);
            self.duration = between(&mut random, 100, 380.min(600 - self.offset));
            self.x_angle = random.next_float() * 70.0 - 60.0;
            self.y_angle = random.next_float() * 360.0 - 180.0;
            self.seed = Some(seed);
        }
        self.old_intensity = self.intensity;
        let t = clock.rem_euclid(600) as i32;
        self.intensity = if t >= self.offset && t <= self.offset + self.duration {
            ((t - self.offset) as f32 * std::f32::consts::PI / self.duration as f32).sin()
        } else {
            0.0
        };
    }
    /// `EndFlashState.flashStartedThisTick`.
    fn started_this_tick(&self) -> bool {
        self.intensity > 0.0 && self.old_intensity <= 0.0
    }
    fn intensity(&self, partial: f32) -> f32 {
        self.old_intensity + (self.intensity - self.old_intensity) * partial
    }
    /// SkyRenderer.renderEndFlash's pose: the sprite at height 100 turned to the flash.
    fn pose(&self) -> glam::Mat4 {
        flash_pose(self.x_angle, self.y_angle)
    }
}

fn flash_pose(x_angle: f32, y_angle: f32) -> glam::Mat4 {
    glam::Mat4::from_rotation_y((180.0 - y_angle).to_radians())
        * glam::Mat4::from_rotation_x((-90.0 - x_angle).to_radians())
}
impl EndState {
    pub(super) fn locator(&self) -> Option<Arc<VanillaTerrain>> {
        self.locator.lock().unwrap().clone()
    }
    pub(super) fn set_locator(&self, terrain: Option<Arc<VanillaTerrain>>) {
        *self.locator.lock().unwrap() = terrain;
    }
}

impl EndState {
    /// The eyes' entity ids, for a server to number them.
    pub(super) fn eye_ids(&mut self) -> impl Iterator<Item = &mut u32> {
        self.eyes.iter_mut().map(|e| &mut e.id)
    }
    /// The numbered eyes as a server's clients track them: (id, position, motion, item).
    pub(super) fn eyes_tracked(
        &self,
    ) -> impl Iterator<Item = (u32, [f64; 3], [f64; 3], &ItemStack)> {
        self.eyes
            .iter()
            .filter(|e| e.id != 0)
            .map(|e| (e.id, e.position.to_array(), e.velocity.to_array(), &e.item))
    }
    /// `handleAddEntity` for an eye of ender on a server's client: it flies
    /// where the server says.
    pub(super) fn add_remote_eye(&mut self, id: u32, at: [f64; 3], velocity: [f64; 3]) {
        self.eyes.retain(|e| e.id != id);
        let at = glam::DVec3::from_array(at);
        self.eyes.push(EyeOfEnder {
            join: horizon_client::join_seq::JoinSeq::next(),
            id,
            position: at,
            previous: at,
            velocity: glam::DVec3::from_array(velocity),
            target: at,
            life: 0,
            survive: false,
            item: EyeOfEnder::default_item(),
        });
    }
    /// `EyeOfEnder.DATA_ITEM_STACK` on a server's client: the stack the eye is
    /// drawn as. False when `id` isn't one.
    pub(super) fn remote_eye_item(&mut self, id: u32, stack: ItemStack) -> bool {
        let Some(e) = self.eyes.iter_mut().find(|e| e.id == id) else {
            return false;
        };
        e.item = EyeOfEnder::stack_of(&stack);
        true
    }
    /// An explicit empty `DATA_ITEM_STACK` from the server: the client assigns it as it is
    /// (`SynchedEntityData.assignValue`, not `setItem`), so the eye draws nothing.
    pub(super) fn remote_eye_cleared(&mut self, id: u32) {
        if let Some(e) = self.eyes.iter_mut().find(|e| e.id == id) {
            e.item = ItemStack::new("minecraft:air", 0);
        }
    }
    /// The ids and positions at the last and current tick of the eyes in flight.
    pub(super) fn eye_motions(&self) -> impl Iterator<Item = (u32, glam::DVec3, glam::DVec3)> + '_ {
        self.eyes.iter().map(|e| (e.id, e.previous, e.position))
    }
    /// `EyeOfEnder.tick` on a server's client: it moves by its last known
    /// motion; only the server steers it.
    pub(super) fn step_remote_eyes(&mut self) {
        for e in &mut self.eyes {
            e.previous = e.position;
            e.life += 1;
            e.position += e.velocity;
        }
    }
    /// A server's move: an eye has no interpolation handler, so
    /// `moveOrInterpolateTo` puts it there at once. False when `id` isn't one.
    pub(super) fn move_remote_eye(&mut self, id: u32, at: [f64; 3]) -> bool {
        let Some(e) = self.eyes.iter_mut().find(|e| e.id == id) else {
            return false;
        };
        e.position = glam::DVec3::from_array(at);
        true
    }
    /// `handleSetEntityMotion` for an eye. False when `id` isn't one.
    pub(super) fn remote_eye_motion(&mut self, id: u32, velocity: [f64; 3]) -> bool {
        let Some(e) = self.eyes.iter_mut().find(|e| e.id == id) else {
            return false;
        };
        e.velocity = glam::DVec3::from_array(velocity);
        true
    }
    pub(super) fn remove_remote_eye(&mut self, id: u32) {
        self.eyes.retain(|e| e.id != id);
    }
    pub(super) fn clear_remote_eyes(&mut self) {
        self.eyes.clear();
    }
    /// Where each eye is, for `status`.
    pub(super) fn eye_positions(&self) -> impl Iterator<Item = (u32, [f64; 3])> {
        self.eyes.iter().map(|e| (e.id, e.position.to_array()))
    }
    /// The pearls that wait at a gateway's exit and entered it in the chunks `owns_chunk` names.
    pub(super) fn waiting_pearls_in(
        &self,
        owns_chunk: impl Fn((i32, i32)) -> bool,
    ) -> impl Iterator<Item = u32> {
        self.travel
            .arrivals
            .iter()
            .filter_map(move |arrival| match &arrival.traveller {
                Arriving::Pearl(p) => owns_chunk((
                    (p.position.x.floor() as i32) >> 4,
                    (p.position.z.floor() as i32) >> 4,
                ))
                .then_some(p.id),
                Arriving::Live(_) => None,
            })
    }
    /// Moves gateway travel, exit search, ticket and pending-gateway state owned by a lent
    /// region into `dest`. `moved_ids` holds its `waiting_pearls_in` too.
    pub(super) fn lend_region_state(
        &mut self,
        dest: &mut Self,
        moved_ids: &horizon_core::fast_hash::FxHashSet<u32>,
        owns_chunk: impl Fn((i32, i32)) -> bool,
    ) {
        let mut kept_arrivals = Vec::with_capacity(self.travel.arrivals.len());
        for arrival in std::mem::take(&mut self.travel.arrivals) {
            let id = match &arrival.traveller {
                Arriving::Live(id) => *id,
                Arriving::Pearl(p) => p.id,
            };
            if moved_ids.contains(&id) {
                dest.travel.arrivals.push(arrival);
            } else {
                kept_arrivals.push(arrival);
            }
        }
        self.travel.arrivals = kept_arrivals;
        for &id in moved_ids {
            if let Some(t) = self.travel.travellers.remove(&id) {
                dest.travel.travellers.insert(id, t);
            }
        }
        let mut kept_tickets = Vec::with_capacity(self.travel.tickets.len());
        for (chunk, ticks) in std::mem::take(&mut self.travel.tickets) {
            if owns_chunk(chunk) {
                dest.travel.tickets.push((chunk, ticks));
            } else {
                kept_tickets.push((chunk, ticks));
            }
        }
        self.travel.tickets = kept_tickets;
        let mut kept_search = Vec::with_capacity(self.search.len());
        for (gateway, chunks) in std::mem::take(&mut self.search) {
            if owns_chunk((gateway[0] >> 4, gateway[2] >> 4)) {
                dest.search.push((gateway, chunks));
            } else {
                kept_search.push((gateway, chunks));
            }
        }
        self.search = kept_search;
        let mut kept_pending = Vec::with_capacity(self.pending_gateways.len());
        for pos in std::mem::take(&mut self.pending_gateways) {
            if owns_chunk((pos[0] >> 4, pos[2] >> 4)) {
                dest.pending_gateways.push(pos);
            } else {
                kept_pending.push(pos);
            }
        }
        self.pending_gateways = kept_pending;
        let mut kept_eyes = Vec::with_capacity(self.eyes.len());
        for eye in std::mem::take(&mut self.eyes) {
            let chunk = (
                (eye.position.x.floor() as i32) >> 4,
                (eye.position.z.floor() as i32) >> 4,
            );
            if owns_chunk(chunk) {
                dest.eyes.push(eye);
            } else {
                kept_eyes.push(eye);
            }
        }
        self.eyes = kept_eyes;
    }
    /// Removes and returns pending `Arriving::Live` gateway arrivals whose entity id is in `ids`.
    pub(super) fn take_live_arrivals(
        &mut self,
        ids: &horizon_core::fast_hash::FxHashSet<u32>,
    ) -> Vec<GatewayArrival> {
        let mut taken = Vec::new();
        let mut kept = Vec::with_capacity(self.travel.arrivals.len());
        for arrival in std::mem::take(&mut self.travel.arrivals) {
            if matches!(arrival.traveller, Arriving::Live(id) if ids.contains(&id)) {
                taken.push(arrival);
            } else {
                kept.push(arrival);
            }
        }
        self.travel.arrivals = kept;
        taken
    }
    /// Absorbs gateway travel, exit search, ticket and pending-gateway state back from a
    /// returning or merged region.
    pub(super) fn take_region_state_back(&mut self, from: &mut Self) {
        self.travel
            .travellers
            .extend(from.travel.travellers.drain());
        self.travel.arrivals.append(&mut from.travel.arrivals);
        self.travel.tickets.append(&mut from.travel.tickets);
        self.eyes.append(&mut from.eyes);
        for (gateway, chunks) in from.search.drain(..) {
            if let Some((_, existing)) = self.search.iter_mut().find(|(g, _)| *g == gateway) {
                for c in chunks {
                    if !existing.contains(&c) {
                        existing.push(c);
                    }
                }
            } else {
                self.search.push((gateway, chunks));
            }
        }
        for pos in from.pending_gateways.drain(..) {
            if !self.pending_gateways.contains(&pos) {
                self.pending_gateways.push(pos);
            }
        }
        for (gateway, (exit, ttl)) in from.resolved_exits.drain() {
            self.resolved_exits
                .entry(gateway)
                .and_modify(|(_, existing_ttl)| *existing_ttl = (*existing_ttl).max(ttl))
                .or_insert((exit, ttl));
        }
        from.travel.areas.clear();
    }
    /// Decrements `resolved_exits` TTLs by one tick and drops expired entries.
    pub(super) fn tick_resolved_exits(&mut self) {
        self.resolved_exits.retain(|_, (_, ttl)| {
            *ttl = ttl.saturating_sub(1);
            *ttl > 0
        });
    }
    #[cfg(test)]
    pub(super) fn resolved_exit_for_test(&self, gateway: [i32; 3]) -> Option<[i32; 3]> {
        self.resolved_exits.get(&gateway).map(|&(exit, _)| exit)
    }
    /// Clears all per-level/per-region End state when returning a game to the spare pool.
    pub(super) fn clear_region_state(&mut self) {
        self.gateway_cooldown = 0;
        self.travel.travellers.clear();
        self.travel.arrivals.clear();
        self.travel.areas.clear();
        self.search.clear();
        self.travel.tickets.clear();
        self.eyes.clear();
        self.pending_gateways.clear();
        self.resolved_exits.clear();
    }
}

/// An eye of ender from `/summon` or a saved chunk. `signalTo` never ran for
/// it, so it has no target and `surviveAfterDeath` stays false.
#[derive(Clone, Copy, Debug)]
pub(in crate::game) struct SummonedEye {
    /// `getDeltaMovement`, which nothing changes without a target.
    pub(super) motion: Vec3,
    /// `EyeOfEnder.life`: not saved, so a loaded eye starts again at 0.
    life: u32,
}
impl SummonedEye {
    /// `Entity.load`'s motion and `EyeOfEnder.readAdditionalSaveData`'s
    /// `setItem`, which keeps one of the saved item, or an eye of ender.
    pub(super) fn load(tag: &mut horizon_core::nbt::Tag) -> Self {
        use horizon_core::nbt::Tag;
        let motion = horizon_client::entity_nbt::loaded_motion(tag);
        if let Tag::Compound(c) = tag {
            let mut item = match c.remove(&"Item".into()) {
                Some(Tag::Compound(item)) => item,
                _ => Default::default(),
            };
            let id = match item.get(&"id".into()) {
                Some(Tag::String(s)) => {
                    horizon_client_core::identifier::normalize_id(&s.to_string_lossy())
                }
                _ => None,
            }
            .filter(|id| id != "minecraft:air");
            if id.is_none() {
                item.clear();
            }
            let id = id.unwrap_or_else(|| "minecraft:ender_eye".into());
            item.insert("id".into(), Tag::String(id.as_str().into()));
            item.insert("count".into(), Tag::Int(1));
            c.insert("Item".into(), Tag::Compound(item));
        }
        Self { motion, life: 0 }
    }
}

impl Game<'_> {
    /// `EyeOfEnder.tick` for the summoned and loaded eyes: they fly on by
    /// their motion and shatter on tick 81, dropping nothing.
    pub(super) fn tick_summoned_eyes(&mut self) {
        let ticking = self.entity_ticking_area();
        let mut shattered = Vec::new();
        self.others.retain_mut(|o| {
            let Some(eye) = o.eye.as_mut() else {
                return true;
            };
            // ServerLevel.tick: only entities in entity-ticking chunks tick.
            if !ticking(o.position.x.floor() as i32, o.position.z.floor() as i32) {
                return true;
            }
            // Entity.baseTick: the loaded PortalCooldown and a burning eye's
            // loaded Fire count down.
            if let Some(raw) = self.persist.raw.get_mut(&o.id) {
                horizon_client::entity_nbt::count_down_portal_cooldown(raw);
                horizon_client::entity_nbt::count_down_fire(raw);
            }
            let m = eye.motion;
            o.position = Vec3::new(o.position.x + m.x, o.position.y + m.y, o.position.z + m.z);
            eye.life += 1;
            if eye.life <= 80 {
                return true;
            }
            shattered.push([o.position.x, o.position.y, o.position.z]);
            false
        });
        for at in shattered {
            self.audio
                .play("minecraft:entity.ender_eye.death", Some(at), 1.0, 1.0);
            self.level_event_at(2003, at.map(|v| v.floor() as i32), 0);
        }
    }
}

/// The EyeOfEnder entity.
pub(super) struct EyeOfEnder {
    join: horizon_client::join_seq::JoinSeq,
    /// Its entity id once a server's clients track it (0 until then).
    id: u32,
    position: glam::DVec3,
    previous: glam::DVec3,
    velocity: glam::DVec3,
    target: glam::DVec3,
    life: u32,
    survive: bool,
    /// `DATA_ITEM_STACK`: one of the stack it was thrown from, which it is
    /// drawn as and drops back.
    item: ItemStack,
}
horizon_client::impl_joined!(EyeOfEnder);
impl EyeOfEnder {
    /// `EyeOfEnder.getDefaultItem`.
    fn default_item() -> ItemStack {
        ItemStack::new("minecraft:ender_eye", 1)
    }
    /// `EyeOfEnder.setItem`: one of `source` (with its components), or the
    /// plain eye for an empty stack.
    fn stack_of(source: &ItemStack) -> ItemStack {
        if source.count == 0 || &*source.item == "minecraft:air" {
            return Self::default_item();
        }
        ItemStack {
            count: 1,
            ..source.clone()
        }
    }
    /// EyeOfEnder.updateDeltaMovement.
    fn update_delta(old: glam::DVec3, position: glam::DVec3, target: glam::DVec3) -> glam::DVec3 {
        let horizontal = glam::DVec3::new(target.x - position.x, 0.0, target.z - position.z);
        let length = horizontal.length();
        let old_horizontal = (old.x * old.x + old.z * old.z).sqrt();
        let mut wanted_speed = old_horizontal + 0.0025 * (length - old_horizontal);
        let mut y = old.y;
        if length < 1.0 {
            wanted_speed *= 0.8;
            y *= 0.8;
        }
        let wanted_y = if position.y - old.y < target.y {
            1.0
        } else {
            -1.0
        };
        horizontal * (wanted_speed / length)
            + glam::DVec3::new(0.0, y + (wanted_y - y) * 0.015, 0.0)
    }
}

impl Game<'_> {
    /// The environment attributes the frame draws: the packs' Polytone layers over the
    /// current dimension's, when a pack has some. Gameplay keeps `dim_environment`.
    pub(super) fn view_environment(&self) -> &Environment {
        if let Some(own) = self
            .remote
            .as_ref()
            .and_then(|r| r.level_environment.as_ref())
        {
            return own.view();
        }
        self.pack
            .environment_of(self.dim.id())
            .unwrap_or_else(|| self.dim_environment())
    }

    /// The environment attributes of the current dimension.
    pub(super) fn dim_environment(&self) -> &Environment {
        if let Some(own) = self.bound_environment(self.dim) {
            return own;
        }
        self.res.environment_of(&self.dimension_type().id)
    }

    /// `EnvironmentAttributes.CREAKING_ACTIVE` at `pos`
    /// (`CreakingHeartBlock`'s `getValue(CREAKING_ACTIVE, pos)`): the gameplay
    /// environment sampled through its dimension, biome and timeline layers,
    /// each timeline on the clock it names. A dimension whose data sets no
    /// sampled value (no timeline track) keeps the default false.
    pub(super) fn creaking_active_at(&self, pos: BlockPos) -> bool {
        let (environment, weather, _) = self.level_environment_in(&self.world, self.dim);
        let biomes = world_biomes!(self);
        let noise = self
            .world
            .chunks
            .get(&(pos.x >> 4, pos.z >> 4))
            .map(|c| &biomes.get(c.biome(pos.x, pos.y, pos.z)).attributes);
        let clock = |name: &str| self.named_clock_time(name);
        match environment.value_at("gameplay/creaking_active", &clock, weather, noise, None) {
            Some(horizon_world::environment_attributes::Value::Bool(active)) => active,
            _ => false,
        }
    }

    /// SkyRenderer.renderEndFlash, drawn after the renderer's resident sky mesh.
    pub(super) fn end_flash_geometry(&self) -> Vec<Vertex> {
        let mut out = Vec::new();
        // The old combined sky/flash draw also skipped the flash without a sky sprite.
        if !self.gui.atlas.sprites.contains_key("environment/end_sky") {
            return out;
        }
        // SkyRenderer.renderEndFlash: the end_flash sprite at height 100, scale 60.
        let intensity = self.end.flash.intensity(self.clock.fraction() as f32);
        if intensity > 1e-5
            && let Some(r) = self
                .gui
                .atlas
                .sprites
                .get("environment/celestial/end_flash")
                .copied()
        {
            let pose = self.end.flash.pose();
            let level = (intensity.clamp(0.0, 1.0) * 255.0) as u32;
            let color = level << 24 | level << 16 | level << 8 | level;
            let corners = [
                (-1.0, -1.0, [r.u0, r.v0]),
                (1.0, -1.0, [r.u1, r.v0]),
                (1.0, 1.0, [r.u1, r.v1]),
                (-1.0, 1.0, [r.u0, r.v1]),
            ];
            for (x, z, uv) in corners {
                let p = pose.transform_point3(glam::Vec3::new(x * 60.0, 100.0, z * 60.0));
                out.push(Vertex {
                    normal: [0; 4],
                    pos: p.to_array(),
                    uv,
                    layer: 2,
                    color,
                    light: 0,

                    glint_uv: [0.0, 0.0],
                });
            }
        }
        out
    }

    /// Iris's `endFlashIntensity` and the flash's direction (camera-relative, length 100: the
    /// sprite's centre), for shader packs; no flash outside the End.
    pub(super) fn end_flash_for_pack(&self, partial: f32) -> (f32, glam::Vec3) {
        if self.dimension_type().skybox != horizon_world::dimension_type::Skybox::End {
            return (0.0, glam::Vec3::ZERO);
        }
        let flash = &self.end.flash;
        (
            flash.intensity(partial).clamp(0.0, 1.0),
            flash
                .pose()
                .transform_point3(glam::Vec3::new(0.0, 100.0, 0.0)),
        )
    }

    /// LightmapRenderStateExtractor: End flashes add to the sky light factor
    /// unless Hide Lightning Flashes is on (the sky sprite is not gated), a
    /// third of it under a boss bar's world fog.
    pub(super) fn end_flash_sky(&self, sky: &mut horizon_client::environment::Sky, partial: f64) {
        if self.dimension_type().skybox == horizon_world::dimension_type::Skybox::End
            && !self.settings.file.bool("hideLightningFlashes")
        {
            let intensity = self.end.flash.intensity(partial as f32);
            sky.sky_light_factor += if self.boss_overlay.should_create_world_fog() {
                intensity / 3.0
            } else {
                intensity
            };
        }
    }

    pub(super) fn block_name(&self, p: [i32; 3]) -> std::sync::Arc<str> {
        self.res
            .facts()
            .get(self.world.block(p[0], p[1], p[2]))
            .name
            .clone()
    }

    /// [`Self::block_name`] without the `Arc` clone (an atomic count up and down per look), for a caller that only
    /// compares the name.
    pub(super) fn block_name_ref(&self, p: [i32; 3]) -> &str {
        &self
            .res
            .facts()
            .get(self.world.block(p[0], p[1], p[2]))
            .name
    }

    /// EnderEyeItem.use's `getPlayerPOVHitResult`: whether the block aimed
    /// at is an End portal frame (the use passes there).
    pub(super) fn aims_at_end_portal_frame(&self) -> bool {
        self.pick_without_ghosts()
            .is_some_and(|hit| &*self.block_name(hit.pos) == "minecraft:end_portal_frame")
    }

    /// EnderEyeItem.useOn: fill an empty End portal frame, then light the
    /// portal when the ring of twelve filled frames is complete.
    pub(super) fn use_ender_eye(&mut self, stack: &ItemStack, use_on_block: bool) -> Result<bool> {
        if &*stack.item != "minecraft:ender_eye" {
            return Ok(false);
        }
        let registry = &self.pack.assets.registry;
        let target = self.pick().and_then(|hit| {
            let state = registry.state(self.world.block(hit.pos[0], hit.pos[1], hit.pos[2]))?;
            (state.name == "minecraft:end_portal_frame").then(|| (hit, state.clone()))
        });
        let Some((hit, state)) = target else {
            // EnderEyeItem.useOn passes off a frame: a guest's UseItem throws it.
            if matches!(self.guest_use, Some(super::GuestUse::OnBlock(_))) {
                return Ok(false);
            }
            // EnderEyeItem.use: startUsingItem (getUseDuration 0, so the use
            // lasts until the button lets go), then the eye is thrown towards
            // the nearest stronghold if there is one (CONSUME without).
            self.start_using_item();
            self.throw_ender_eye(stack);
            return Ok(true);
        };
        if !use_on_block {
            // EnderEyeItem.use passes on a frame; only useOn can insert an eye.
            return Ok(false);
        }
        if state.properties.get("eye").map(String::as_str) == Some("true") {
            // Both useOn and use pass on a filled frame.
            return Ok(true);
        }
        let mut filled = state;
        filled.properties.insert("eye".into(), "true".into());
        let id = registry.resolve(&filled)?;
        self.level_set(hit.pos, id)?;
        // Block.pushEntitiesUp: the eye raises the frame's top from 13/16 to a full block.
        if let Some(p) = self.player.as_mut() {
            let top = f64::from(hit.pos[1]) + 1.0;
            let w = f64::from(p.dimensions.width) / 2.0;
            let over = |c: f64, b: i32| c + w > f64::from(b) && c - w < f64::from(b) + 1.0;
            if over(p.position.x, hit.pos[0])
                && over(p.position.z, hit.pos[2])
                && p.position.y >= top - 0.25
                && p.position.y < top
            {
                p.position.y = top;
            }
        }
        self.award_stat("used", "minecraft:ender_eye", 1);
        self.consume_held();
        self.swing_arm();
        // EnderEyeItem.useOn emits this event for all nearby players.
        self.level_event_at(1503, hit.pos, 0);
        if let Some(c) = self.portal_ring_center(hit.pos) {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let p = [c[0] + dx, c[1], c[2] + dz];
                    let at = BlockPos::new(p[0], p[1], p[2]);
                    self.with_level(|b, level, ticks| {
                        b.destroy_block(level, ticks, at, true);
                    });
                    self.set_state_named(p, "minecraft:end_portal", &[])?;
                }
            }
            self.process_level_events()?;
            // EnderEyeItem.useOn: global level event 1038 (END_PORTAL_SPAWN),
            // heard by every player (vanilla places it at the frame's corner
            // + (1, 0, 1); only its direction matters).
            self.global_level_event(1038, c, 0);
        }
        Ok(true)
    }

    /// EndPortalFrameBlock.getOrCreatePortalShape matched around `frame`: a 5×5
    /// ring (corners free) of filled frames, all facing the centre or all
    /// facing away from it. Returns the centre of the 3×3 opening.
    fn portal_ring_center(&self, frame: [i32; 3]) -> Option<[i32; 3]> {
        let registry = &self.pack.assets.registry;
        // (offset from the centre, facing when the frames face the centre)
        let mut ring = Vec::with_capacity(12);
        for i in -1..=1 {
            ring.push(([i, -2], "south"));
            ring.push(([i, 2], "north"));
            ring.push(([-2, i], "east"));
            ring.push(([2, i], "west"));
        }
        let opposite = |f: &str| match f {
            "south" => "north",
            "north" => "south",
            "east" => "west",
            _ => "east",
        };
        for &([ox, oz], _) in &ring {
            let c = [frame[0] - ox, frame[1], frame[2] - oz];
            for inward in [true, false] {
                let ok = ring.iter().all(|&([dx, dz], facing)| {
                    let id = self.world.block(c[0] + dx, c[1], c[2] + dz);
                    let Some(s) = registry.state(id) else {
                        return false;
                    };
                    let want = if inward { facing } else { opposite(facing) };
                    s.name == "minecraft:end_portal_frame"
                        && s.properties.get("eye").map(String::as_str) == Some("true")
                        && s.properties.get("facing").map(String::as_str) == Some(want)
                });
                if ok {
                    return Some(c);
                }
            }
        }
        None
    }

    /// `ClientLevel.tick`'s End flash, on every client in the End:
    /// `EndFlashState.tick`, and when a flash starts (not under the credits)
    /// its `DirectionalSoundInstance`, played 30 ticks later from the camera
    /// toward the flash.
    pub(super) fn tick_end_flash(&mut self) {
        if self.dimension_type().skybox != horizon_world::dimension_type::Skybox::End {
            return;
        }
        // getDefaultClockTime: the End's own clock (the client keeps the
        // dimension's default clock in day_time), not the game time.
        self.end.flash.tick(self.world.day_time);
        if self.end.flash.started_this_tick() && self.win.is_none() {
            let flash = &self.end.flash;
            let instance = horizon_client::sound_engine::SoundInstance::directional(
                "minecraft:weather.end_flash",
                horizon_client::sound_engine::WEATHER,
                horizon_client::random_source::create(),
                self.audio.listener,
                flash.x_angle,
                flash.y_angle,
            );
            self.audio.play_instance_after(instance, 30);
        }
    }

    /// End portals, End gateways and the exit portal, once per tick.
    pub(super) fn tick_end(&mut self) -> Result<()> {
        self.end.gateway_cooldown = self.end.gateway_cooldown.saturating_sub(1);
        self.tick_fight();
        // A dragon or its fireball can leave a cloud in any dimension,
        // even one without an EnderDragonFight.
        self.tick_breath();
        let dragon_steps: Vec<_> = self
            .dragon
            .iter()
            .map(|dragon| {
                (
                    dragon.id,
                    [dragon.previous.x, dragon.previous.y, dragon.previous.z],
                    [dragon.position.x, dragon.position.y, dragon.position.z],
                )
            })
            .collect();
        for (id, from, to) in dragon_steps {
            self.entity_section_step(id, from, to);
        }
        // The spikes' crystals (placed above) join before they light a fire:
        // a mod that cancels one keeps its fire out too.
        self.native_joins_flush(false, 0);
        self.tick_crystals();
        self.tick_eyes();
        self.tick_pending_gateways()?;
        if self.dimension_type().has_ender_dragon_fight {
            self.ensure_exit_portal()?;
        }
        Ok(())
    }

    /// Whether a `width` by `height` box at `position` is inside an End
    /// portal (its entity-inside shape), and the End gateway it touches: the
    /// point the mod API publishes (docs/layers.md), kept at its four-parameter
    /// signature. The game's own move sweeps from `Entity.oldPosition` through
    /// [`horizon_client::end_gateway::end_portals_inside`], which this cannot
    /// carry, so nothing calls it.
    #[allow(dead_code)]
    pub(super) fn inside_end_portals(
        &self,
        position: Vec3,
        width: f64,
        height: f64,
    ) -> (bool, Option<[i32; 3]>) {
        let (portal, gateway) = horizon_client::end_gateway::end_portals_inside(
            position,
            position,
            width,
            height,
            |p| self.block_name([p.x, p.y, p.z]),
        );
        (portal, gateway.map(|p| [p.x, p.y, p.z]))
    }

    /// EndPortalBlock.getPortalDestination for the pending enter_dimension.
    pub(super) fn end_destination(&self, target: Dim) -> Option<Vec3> {
        if !self.end_portal_travel {
            return None;
        }
        if target == Dim::End {
            // Vec3.atBottomCenterOf(END_SPAWN_POINT), one block lower for players.
            return Some(Vec3::new(
                f64::from(END_SPAWN[0]) + 0.5,
                f64::from(END_SPAWN[1] - 1),
                f64::from(END_SPAWN[2]) + 0.5,
            ));
        }
        // Leaving the End: the respawn position, a bed's found once it has
        // loaded (findRespawnPositionAndUseSpawnBlock, not using it up).
        if let Some(c) = self.respawn_config.filter(|c| c.dim == target) {
            return Some(Vec3::new(
                f64::from(c.pos[0]) + 0.5,
                f64::from(c.pos[1]),
                f64::from(c.pos[2]) + 0.5,
            ));
        }
        Some(fallback_spawn(self.spawn, self.level.world_spawn))
    }

    /// Where an End portal's traveller lands once `target` has loaded, and
    /// the yaw it faces there: the platform below the End's spawn point,
    /// facing west, or the top of the Overworld's spawn column.
    /// None while a candidate of the world spawn's search loads (`finder`
    /// keeps it, see `search_spawn`). `own_point`: out of the End a player's
    /// bed or anchor puts them down; a rider (`false`) goes where their
    /// vehicle does, to the world spawn.
    pub(super) fn end_arrival(
        &mut self,
        target: Vec3,
        finder: &mut Option<PlayerSpawnFinder>,
        own_point: bool,
    ) -> Result<Option<(Vec3, Option<f32>)>> {
        Ok(end_arrival_transition(self, target, finder, own_point)?.map(|a| (a.at, a.yaw)))
    }

    /// EnderDragonFight without a dragon: once the centre of the main island
    /// is loaded, place the exit portal (EndPodiumFeature) if it is not there
    /// yet. Like scanState and spawnExitPortal, only while the fight has no
    /// exit portal location: a podium that is later broken stays broken. No
    /// gateway: vanilla places one only when the dragon dies
    /// (`setDragonKilled` → `spawnNewGateway`), and a removed one stays removed.
    pub(super) fn ensure_exit_portal(&mut self) -> Result<()> {
        if !self.podium_lit() || !self.fight_ready() {
            return Ok(());
        }
        let won = self.fight.previously_killed;
        if self.exit_portal().is_none() {
            // findExitPortal remembers the location of a podium that is already there.
            if let Some(level) = self.podium_level() {
                self.set_exit_portal([0, level, 0]);
            }
        }
        if self.exit_portal().is_some() {
            return Ok(());
        }
        let origin = self.podium_ground();
        self.set_exit_portal(origin);
        self.place_podium(origin, won)?;
        Ok(())
    }
    /// `spawnExitPortal`'s place for a portal the fight knows no location of:
    /// `getHeightmapPos(MOTION_BLOCKING_NO_LEAVES, podium location).below()`.
    fn podium_ground(&self) -> [i32; 3] {
        let mut y = self.motion_blocking_no_leaves(0, 0) - 1;
        while &*self.block_name([0, y, 0]) == "minecraft:bedrock" && y > 63 {
            y -= 1;
        }
        [0, y.max(self.world.bottom_y() + 1), 0]
    }
    /// Whether the chunks the podium stands in are here to read.
    fn podium_lit(&self) -> bool {
        (-1..=0).all(|cz| (-1..=0).all(|cx| self.streaming.is_lit(cx, cz)))
    }
    /// The portal level of the podium around the centre column, read from the
    /// bedrock that EndPodiumFeature places (rim at the portal level, disc
    /// below it, the torch column) so a broken column does not hide it.
    fn podium_level(&self) -> Option<i32> {
        let mut offsets: Vec<[i32; 3]> = (0..4).map(|dy| [0, dy, 0]).collect();
        for z in -4..=4i32 {
            for x in -4..=4i32 {
                let flat = f64::from(x * x + z * z);
                if (6.25..12.25).contains(&flat) {
                    offsets.push([x, 0, z]);
                } else if flat + 1.0 < 6.25 {
                    offsets.push([x, -1, z]);
                }
            }
        }
        (1..253)
            .map(|y| {
                let score = offsets
                    .iter()
                    .filter(|o| &*self.block_name([o[0], y + o[1], o[2]]) == "minecraft:bedrock")
                    .count();
                (score, y)
            })
            .filter(|&(score, _)| score >= 3)
            .max()
            .map(|(_, y)| y)
    }
    /// `spawnExitPortal(true)` after the dragon dies. The fight remembers a
    /// place it did not know yet, for the respawn's crystals.
    pub(super) fn activate_exit_portal(&mut self) -> Result<()> {
        let origin = match self.exit_portal() {
            Some(o) => o,
            // The rim's level, found without assuming the centre column is intact.
            None if self.podium_lit() => {
                let origin = self
                    .podium_level()
                    .map_or_else(|| self.podium_ground(), |level| [0, level, 0]);
                self.set_exit_portal(origin);
                origin
            }
            None => [0, 61, 0],
        };
        self.place_podium(origin, true)
    }
    /// `spawnNewGateway(pos)`: `END_GATEWAY_DELAYED` at `pos`. Vanilla's level
    /// loads the chunks it writes; Horizon's drops a write to an unloaded
    /// chunk, so a gateway whose chunks are not loaded waits in
    /// `pending_gateways` until they are.
    pub(super) fn place_gateway_at(&mut self, pos: [i32; 3]) -> Result<()> {
        if !self.gateway_footprint_loaded(pos) {
            if !self.end.pending_gateways.contains(&pos) {
                self.end.pending_gateways.push(pos);
                self.fight.dirty = true;
            }
            return Ok(());
        }
        self.place_gateway(pos)
    }

    /// Whether every chunk holding a block in the gateway's 3x3 footprint is loaded.
    pub(super) fn gateway_footprint_loaded(&self, origin: [i32; 3]) -> bool {
        Self::is_gateway_footprint_loaded(&self.world, origin)
    }

    pub(super) fn is_gateway_footprint_loaded(
        world: &horizon_client::world::World,
        origin: [i32; 3],
    ) -> bool {
        (-1..=1).all(|dx| (-1..=1).all(|dz| world.loaded(origin[0] + dx, origin[2] + dz)))
    }

    /// Places the queued gateways whose footprint has loaded. The queue belongs
    /// to the End's fight, so only the level with that fight drains it.
    pub(super) fn tick_pending_gateways(&mut self) -> Result<()> {
        if self.end.pending_gateways.is_empty() || !self.dimension_type().has_ender_dragon_fight {
            return Ok(());
        }
        let pending = std::mem::take(&mut self.end.pending_gateways);
        for (i, &pos) in pending.iter().enumerate() {
            if self.gateway_footprint_loaded(pos) {
                // A placement that fails stays queued with the rest (placing again is
                // harmless: it writes the same blocks).
                if let Err(e) = self.place_gateway(pos) {
                    self.end.pending_gateways.extend_from_slice(&pending[i..]);
                    return Err(e);
                }
                self.fight.dirty = true;
            } else {
                self.end.pending_gateways.push(pos);
            }
        }
        Ok(())
    }

    /// `EndPodiumFeature.dropPreviousAndSetBlock`: another block at `pos` is
    /// destroyed with its drops before `name` takes its place.
    fn drop_previous_and_set(&mut self, pos: [i32; 3], name: &str) -> Result<()> {
        if &*self.block_name(pos) != name {
            self.with_level(|b, level, ticks| {
                b.destroy_block(level, ticks, BlockPos::new(pos[0], pos[1], pos[2]), true);
            });
            self.set_state_named(pos, name, &[])?;
        }
        Ok(())
    }

    /// EndPodiumFeature(active).place at `origin` (the portal level). The active
    /// one drops what it replaces with end stone, air or portal; bedrock never does.
    pub(super) fn place_podium(&mut self, origin: [i32; 3], active: bool) -> Result<()> {
        // BlockPos.betweenClosed: x fastest, then y, then z.
        for z in origin[2] - 4..=origin[2] + 4 {
            for y in origin[1] - 1..=origin[1] + 32 {
                for x in origin[0] - 4..=origin[0] + 4 {
                    let d =
                        (x - origin[0]).pow(2) + (y - origin[1]).pow(2) + (z - origin[2]).pow(2);
                    let d = f64::from(d);
                    let inside_rim = d < 2.5 * 2.5;
                    if !(inside_rim || d < 3.5 * 3.5) {
                        continue;
                    }
                    let name = if y < origin[1] {
                        if inside_rim {
                            "minecraft:bedrock"
                        } else {
                            "minecraft:end_stone"
                        }
                    } else if y > origin[1] {
                        "minecraft:air"
                    } else if !inside_rim {
                        "minecraft:bedrock"
                    } else if active {
                        "minecraft:end_portal"
                    } else {
                        "minecraft:air"
                    };
                    if active && name != "minecraft:bedrock" {
                        self.drop_previous_and_set([x, y, z], name)?;
                    } else {
                        self.set_state_named([x, y, z], name, &[])?;
                    }
                }
            }
        }
        for dy in 0..4 {
            self.set_state_named(
                [origin[0], origin[1] + dy, origin[2]],
                "minecraft:bedrock",
                &[],
            )?;
        }
        let registry = &self.pack.assets.registry.clone();
        for (facing, d) in [
            ("north", [0, -1]),
            ("east", [1, 0]),
            ("south", [0, 1]),
            ("west", [-1, 0]),
        ] {
            let Some(default) = registry.default_state("minecraft:wall_torch") else {
                continue;
            };
            let mut state = registry.state(default).cloned().ok_or("wall torch")?;
            state.properties.insert("facing".into(), facing.into());
            let id = registry.resolve(&state)?;
            self.level_set([origin[0] + d[0], origin[1] + 2, origin[2] + d[1]], id)?;
        }
        Ok(())
    }

    /// EndGatewayFeature.place: the gateway block in a bedrock cross.
    fn place_gateway(&mut self, origin: [i32; 3]) -> Result<()> {
        if !self.gateway_footprint_loaded(origin) {
            return Err("gateway footprint chunk is not loaded".into());
        }
        for y in -2i32..=2 {
            for z in -1..=1 {
                for x in -1..=1 {
                    let (same_x, same_y, same_z) = (x == 0, y == 0, z == 0);
                    let end = y.abs() == 2;
                    let name = if same_x && same_y && same_z {
                        "minecraft:end_gateway"
                    } else if same_y {
                        "minecraft:air"
                    } else if end && same_x && same_z || (same_x || same_z) && !end {
                        "minecraft:bedrock"
                    } else {
                        "minecraft:air"
                    };
                    self.set_state_named([origin[0] + x, origin[1] + y, origin[2] + z], name, &[])?;
                }
            }
        }
        self.world
            .block_entities
            .get_or_insert_with((origin[0], origin[1], origin[2]), || {
                BlockEntity::EndGateway(Default::default())
            });
        Ok(())
    }

    /// `TheEndGatewayBlockEntity.setExitPosition`: the block entity alone owns the exit.
    fn set_gateway_exit(&mut self, gateway: [i32; 3], exit: [i32; 3], exact: bool) -> Result<()> {
        let chunk = (gateway[0] >> 4, gateway[2] >> 4);
        if !self.world.chunks.contains_key(&chunk) {
            return Err("gateway source chunk is not loaded".into());
        }
        // A gateway removed while an entity waits for the destination stays removed.
        if &*self.block_name(gateway) != "minecraft:end_gateway" {
            return Ok(());
        }
        if let BlockEntity::EndGateway(g) = self
            .world
            .block_entities
            .get_or_insert_with((gateway[0], gateway[1], gateway[2]), || {
                BlockEntity::EndGateway(Default::default())
            })
        {
            g.exit_portal = Some(exit);
            g.exact_teleport = exact;
            self.world.mark_dirty(chunk);
        }
        Ok(())
    }

    /// Sends a newly discovered gateway exit back to the region/server that owns `gateway`'s
    /// source chunk so its block entity records `exit_portal` without the resolver needing to
    /// load a foreign chunk.
    fn propagate_gateway_exit(
        &self,
        owner: super::region_map::RegionId,
        gateway: [i32; 3],
        exit: [i32; 3],
        exact: bool,
    ) {
        let dim = self.dim;
        self.regions.tasks.region(
            owner,
            move |w| w.apply_remote_gateway_exit(dim, gateway, exit, exact, 4),
            self.regions.abandoned.as_deref(),
        );
    }

    /// Applies a gateway exit discovered by another region/server to the local source gateway
    /// block entity, forwarding if chunk ownership moved while the task was in flight.
    pub(super) fn apply_remote_gateway_exit(
        &mut self,
        dim: Dim,
        gateway: [i32; 3],
        exit: [i32; 3],
        exact: bool,
        hops: u8,
    ) {
        let chunk = (gateway[0] >> 4, gateway[2] >> 4);
        if let Some(owner) = self.foreign_chunk_owner(dim, chunk) {
            if hops > 0 {
                self.regions.tasks.region(
                    owner,
                    move |w| w.apply_remote_gateway_exit(dim, gateway, exit, exact, hops - 1),
                    self.regions.abandoned.as_deref(),
                );
            }
            return;
        }
        if self.dim == dim {
            let _ = self.set_gateway_exit(gateway, exit, exact);
        } else if let Some(p) = self.levels.parked.get_mut(&dim) {
            if !p.world.chunks.contains_key(&chunk) {
                return;
            }
            let block_id = p.world.block(gateway[0], gateway[1], gateway[2]);
            if &*self.res.facts().get(block_id).name != "minecraft:end_gateway" {
                return;
            }
            if let BlockEntity::EndGateway(g) = p
                .world
                .block_entities
                .get_or_insert_with((gateway[0], gateway[1], gateway[2]), || {
                    BlockEntity::EndGateway(Default::default())
                })
            {
                g.exit_portal = Some(exit);
                g.exact_teleport = exact;
                p.world.mark_dirty(chunk);
            }
        }
    }

    fn known_gateway_exit(&self, gateway: [i32; 3]) -> Option<([i32; 3], bool)> {
        match self
            .world
            .block_entities
            .get(&(gateway[0], gateway[1], gateway[2]))
        {
            Some(BlockEntity::EndGateway(g)) => g.exit_portal.map(|e| (e, g.exact_teleport)),
            _ => None,
        }
    }

    /// Where `gateway` leads (TheEndGatewayBlockEntity.getPortalPosition):
    /// its exit, or the search for one, and the spot to load before either
    /// is resolved ([`Game::resolve_gateway`]).
    pub(super) fn gateway_job(&mut self, gateway: [i32; 3]) -> (GatewayJob, Vec3) {
        let (job, destination) = GatewayJob::plan(self.dim, &self.world, gateway);
        if let Some(c) = job.source_chunk()
            && !self.end.travel.areas.contains(&c)
        {
            self.end.travel.areas.push(c);
            self.streaming.extra.push((c, 1));
        }
        (job, destination)
    }

    /// `TheEndGatewayBlockEntity.isChunkEmpty` for the exit search. Vanilla's
    /// `getChunk` loads the candidate on the spot; here the search asks for it
    /// ([`EndState::search`]) and waits, so that which chunks happen to be
    /// loaded cannot change where it ends. Every chunk tested stays asked for.
    fn search_chunk_empty(&mut self, gateway: [i32; 3], x: f64, z: f64) -> Option<bool> {
        let key = ((x / 16.0).floor() as i32, (z / 16.0).floor() as i32);
        self.ask_search_chunk(gateway, key);
        let chunk = self.world.chunks.get(&key)?;
        Some(chunk.sections.iter().all(|s| s.is_uniform(0)))
    }

    /// Asks for `key` as one of `gateway`'s search chunks ([`EndState::search`]),
    /// kept until no traveller waits for that gateway.
    fn ask_search_chunk(&mut self, gateway: [i32; 3], key: (i32, i32)) {
        let corridor = match self.end.search.iter().position(|(g, _)| *g == gateway) {
            Some(i) => &mut self.end.search[i].1,
            None => {
                self.end.search.push((gateway, Vec::new()));
                &mut self.end.search.last_mut().expect("just pushed").1
            }
        };
        if !corridor.contains(&key) {
            corridor.push(key);
        }
    }

    /// Whether every chunk with a block within `reach` of `around` (in x and z)
    /// is loaded. Vanilla's `Level.getBlockState` and `setBlock` load the chunk
    /// they touch (`getChunk(x, z)`), so a lookup that would read or write an
    /// unloaded chunk waits for it here instead of seeing it as air.
    fn chunks_loaded_around(&self, around: [i32; 3], reach: i32) -> bool {
        chunks_around(around, reach).all(|c| self.world.chunks.contains_key(&c))
    }

    /// [`Self::chunks_loaded_around`] for `gateway`'s exit search, which asks
    /// for each of those chunks as it goes ([`Self::ask_search_chunk`]).
    fn search_chunks_loaded(&mut self, gateway: [i32; 3], around: [i32; 3], reach: i32) -> bool {
        for c in chunks_around(around, reach) {
            self.ask_search_chunk(gateway, c);
        }
        self.chunks_loaded_around(around, reach)
    }

    /// TheEndGatewayBlockEntity.findTallestBlock: the level's own build height
    /// (`Level.getMaxY()` down to `Level.getMinY()`), which outside the End is
    /// not 255 to 1.
    fn tallest_block(&self, around: [i32; 3], dist: i32, allow_bedrock: bool) -> [i32; 3] {
        self.tallest_block_in(&self.world, around, dist, allow_bedrock)
    }

    /// [`Self::tallest_block`] on any open level's world (in place or parked).
    pub(super) fn tallest_block_in(
        &self,
        world: &horizon_client::world::World,
        around: [i32; 3],
        dist: i32,
        allow_bedrock: bool,
    ) -> [i32; 3] {
        let min_y = world.shape.min_y;
        let max_y = min_y + world.shape.height - 1;
        let mut tallest: Option<[i32; 3]> = None;
        for xd in -dist..=dist {
            for zd in -dist..=dist {
                if xd == 0 && zd == 0 && !allow_bedrock {
                    continue;
                }
                let floor = tallest.map_or(min_y, |t| t[1]);
                let mut y = max_y;
                while y > floor {
                    let p = [around[0] + xd, y, around[2] + zd];
                    let f = self.res.facts().get(world.block(p[0], p[1], p[2]));
                    if f.full_collision && (allow_bedrock || &*f.name != "minecraft:bedrock") {
                        tallest = Some(p);
                        break;
                    }
                    y -= 1;
                }
            }
        }
        tallest.unwrap_or(around)
    }

    /// `findExitPosition` of a known exit: None while a chunk it reads is not loaded.
    fn known_landing(&self, exit: [i32; 3], exact: bool) -> Option<Vec3> {
        if !exact && !self.chunks_loaded_around(exit, FIND_EXIT_REACH) {
            return None;
        }
        Some(horizon_client::end_gateway::bottom_center(exit_target(
            exit,
            exact,
            |exit| self.exit_position(exit),
        )))
    }

    /// `TheEndGatewayBlockEntity.findExitPosition`: on the tallest block near `exit`.
    fn exit_position(&self, exit: [i32; 3]) -> [i32; 3] {
        let p = self.tallest_block([exit[0], exit[1] + 2, exit[2]], FIND_EXIT_REACH, false);
        [p[0], p[1] + 1, p[2]]
    }

    /// The teleport position of a gateway job, creating the exit gateway (and
    /// an island when the chunk has no landing spot) for new destinations.
    /// `None` while the exit search waits for a candidate chunk to load.
    pub(super) fn resolve_gateway(
        &mut self,
        job: GatewayJob,
        target: Vec3,
    ) -> Result<Option<Vec3>> {
        let bottom_center = horizon_client::end_gateway::bottom_center;
        match job {
            GatewayJob::Known { exit, exact } => Ok(self.known_landing(exit, exact)),
            GatewayJob::NoDestination => Err("gateway has no destination".into()),
            GatewayJob::Find { gateway, exact } => {
                let source_chunk = (gateway[0] >> 4, gateway[2] >> 4);
                let foreign_source = self.foreign_chunk_owner(self.dim, source_chunk);
                if foreign_source.is_none() && !self.world.chunks.contains_key(&source_chunk) {
                    return Err("gateway source chunk is not loaded".into());
                }
                // The player and the entities may resolve the same gateway: the
                // first one to arrive finds the exit, the others use it.
                let known = if foreign_source.is_none() {
                    self.known_gateway_exit(gateway)
                } else {
                    self.end
                        .resolved_exits
                        .get(&gateway)
                        .copied()
                        .map(|(exit, _)| (exit, exact))
                };
                if let Some((exit, exact)) = known {
                    if !exact && !self.search_chunks_loaded(gateway, exit, FIND_EXIT_REACH) {
                        return Ok(None);
                    }
                    return Ok(Some(bottom_center(exit_target(exit, exact, |e| {
                        self.exit_position(e)
                    }))));
                }
                // findExitPortalXZPosTentative: back while the candidate's chunk is
                // not empty, then forward while it is, 16 steps each way.
                let dir = glam::DVec2::new(f64::from(gateway[0]), f64::from(gateway[2]))
                    .normalize_or_zero();
                let mut pos = glam::DVec2::new(target.x, target.z);
                let mut limit = 16;
                while limit > 0 {
                    match self.search_chunk_empty(gateway, pos.x, pos.y) {
                        Some(false) => {
                            limit -= 1;
                            pos -= dir * 16.0;
                        }
                        Some(true) => break,
                        None => return Ok(None),
                    }
                }
                let mut limit = 16;
                while limit > 0 {
                    match self.search_chunk_empty(gateway, pos.x, pos.y) {
                        Some(true) => {
                            limit -= 1;
                            pos += dir * 16.0;
                        }
                        Some(false) => break,
                        None => return Ok(None),
                    }
                }
                let (cx, cz) = ((pos.x / 16.0).floor() as i32, (pos.y / 16.0).floor() as i32);
                // findValidSpawnInChunk: end stone with two non-full blocks above, closest to 0,0,0.
                // BlockPos.betweenClosed walks x fastest, then y, then z: the first
                // of two spots at the same distance wins.
                let mut closest: Option<([i32; 3], f64)> = None;
                for z in cz * 16..cz * 16 + 16 {
                    for y in 30..256 {
                        for x in cx * 16..cx * 16 + 16 {
                            if &*self.block_name([x, y, z]) != "minecraft:end_stone"
                                || self
                                    .res
                                    .facts()
                                    .get(self.world.block(x, y + 1, z))
                                    .full_collision
                                || self
                                    .res
                                    .facts()
                                    .get(self.world.block(x, y + 2, z))
                                    .full_collision
                            {
                                continue;
                            }
                            let d = (f64::from(x) + 0.5).powi(2)
                                + (f64::from(y) + 0.5).powi(2)
                                + (f64::from(z) + 0.5).powi(2);
                            if closest.is_none_or(|c| d < c.1) {
                                closest = Some(([x, y, z], d));
                            }
                        }
                    }
                }
                let island = closest.is_none();
                let spot = match closest {
                    Some((p, _)) => p,
                    None => [
                        (pos.x + 0.5).floor() as i32,
                        75,
                        (pos.y + 0.5).floor() as i32,
                    ],
                };
                // Everything from here reads and writes through the level, which
                // loads each chunk it touches: the island (within 6 blocks of the
                // spot), findTallestBlock (16), then around the exit it finds, the
                // exit gateway (1) and findExitPosition (5). Nothing is written
                // until all of them are loaded, so a retry starts from the same blocks.
                let reach = TALLEST_REACH + if exact { 1 } else { FIND_EXIT_REACH };
                if !self.search_chunks_loaded(gateway, spot, reach) {
                    return Ok(None);
                }
                if island {
                    self.place_end_island(spot)?;
                }
                let tallest = self.tallest_block(spot, TALLEST_REACH, true);
                let exit = [tallest[0], tallest[1] + 10, tallest[2]];
                self.place_gateway(exit)?;
                self.set_gateway_exit(exit, gateway, false)?;
                // setExitPosition keeps the gateway's own exactTeleport.
                if let Some(owner) = foreign_source {
                    self.end
                        .resolved_exits
                        .insert(gateway, (exit, RESOLVED_EXIT_TTL));
                    self.propagate_gateway_exit(owner, gateway, exit, exact);
                } else {
                    self.set_gateway_exit(gateway, exit, exact)?;
                }
                Ok(Some(bottom_center(exit_target(exit, exact, |e| {
                    self.exit_position(e)
                }))))
            }
        }
    }

    /// EndIslandFeature with RandomSource.create(pos.asLong()).
    fn place_end_island(&mut self, origin: [i32; 3]) -> Result<()> {
        let packed = ((i64::from(origin[0]) & 0x3FF_FFFF) << 38)
            | ((i64::from(origin[2]) & 0x3FF_FFFF) << 12)
            | (i64::from(origin[1]) & 0xFFF);
        let mut random = LegacyRandom::new(packed);
        let mut size = random.next_int_bound(3).unwrap_or(0) as f32 + 4.0;
        let mut y = 0;
        while size > 0.5 {
            for x in (-size).floor() as i32..=size.ceil() as i32 {
                for z in (-size).floor() as i32..=size.ceil() as i32 {
                    if (x * x + z * z) as f32 <= (size + 1.0) * (size + 1.0) {
                        self.set_state_named(
                            [origin[0] + x, origin[1] + y, origin[2] + z],
                            "minecraft:end_stone",
                            &[],
                        )?;
                    }
                }
            }
            size -= random.next_int_bound(2).unwrap_or(0) as f32 + 0.5;
            y -= 1;
        }
        Ok(())
    }

    /// EndCrystalRenderer and EndCrystalModel for the end crystals, and the
    /// beam to a crystal's target (the spikes being summoned back).
    pub(super) fn end_crystal_geometry(
        &self,
        camera: glam::DVec3,
    ) -> impl FnMut(&super::dragon::Crystal, &mut Vec<Vertex>) + '_ {
        let model = self.crystal_model.as_ref();
        let sprite = self
            .gui
            .atlas
            .sprites
            .get("entity/end_crystal/end_crystal")
            .copied();
        let partial = self.clock.fraction() as f32;
        move |crystal, out| {
            let (Some(model), Some(r)) = (model, sprite) else {
                return;
            };
            let uv = [r.u0, r.v0, r.u1, r.v1];
            let feet = glam::DVec3::new(crystal.position.x, crystal.position.y, crystal.position.z);
            let rel = feet - camera;
            if rel.length_squared() > 256.0 * 256.0 {
                return;
            }
            self.mark_object_motion(out.len(), crystal.id);
            let outline = self.drawn_outline(crystal.id, false, || "minecraft:end_crystal");
            if !self.mod_entity_pre(camera, out, || {
                super::native_thing_draw::Thing::new(
                    crystal.id,
                    "minecraft:end_crystal",
                    partial,
                    feet,
                    feet,
                )
                .turned(None, crystal.rotation)
                .aged(crystal.time as f32)
                .outlined(outline)
            }) {
                return;
            }
            self.mark_entity(out.len(), "minecraft:end_crystal");
            let age = crystal.time as f32 + partial;
            let light = self.world.light(
                feet.x.floor() as i32,
                feet.y.floor() as i32,
                feet.z.floor() as i32,
            );
            let packed = (u32::from(light >> 4) * 16) | ((u32::from(light & 15) * 16) << 8);
            let poses = horizon_client::end_crystal::poses(model, age, crystal.show_bottom);
            // poseStack.scale(2) then translate(0, -0.5, 0), not flipped.
            let base = glam::Mat4::from_translation(rel.as_vec3())
                * glam::Mat4::from_scale(glam::Vec3::splat(2.0))
                * glam::Mat4::from_translation(glam::Vec3::new(0.0, -0.5, 0.0));
            let start = out.len();
            horizon_client::mobs::render::draw(
                model,
                base,
                &poses,
                uv,
                0xFFFF_FFFF,
                packed,
                0,
                out,
            );
            // HDR output: the crystal shines; its tier's window leaves the dark base alone
            // (entity.wgsl hdr_entity_mark).
            for v in &mut out[start..] {
                v.layer |= u32::from(horizon_client::mesher::BRIGHT) << 16;
            }
            self.lit_entity(start..out.len());
            // Before the beam, which has no outline.
            if let Some(rgb) = outline {
                self.mark_outline(&out[start..], rgb);
            }
            if let Some(target) = crystal.beam {
                // The beam from the target's centre up to the bobbing crystal.
                let from = glam::DVec3::new(
                    f64::from(target[0]) + 0.5,
                    f64::from(target[1]) + 0.5,
                    f64::from(target[2]) + 0.5,
                );
                let delta = feet - from
                    + glam::DVec3::new(0.0, f64::from(horizon_client::end_crystal::y(age)), 0.0);
                self.crystal_beam(from, delta, age, camera, out);
            }
        }
    }

    /// EnderEyeItem.use: findNearestMapStructure over the stronghold rings,
    /// then an EyeOfEnder signalled towards it, carrying one of `stack`
    /// (`setItem`). Without a stronghold (other dimensions) nothing is thrown.
    fn throw_ender_eye(&mut self, stack: &ItemStack) {
        let Some(p) = self.player.as_ref() else {
            return;
        };
        // ChunkGenerator.getNearestGeneratedStructure: the ring chunk closest to
        // its (8, 32, 8) block, located at the chunk's corner.
        let block = [p.position.x.floor() as i32, p.position.z.floor() as i32];
        let locator = self.end.locator.lock().unwrap();
        let nearest = locator
            .as_ref()
            .and_then(|t| t.nearest_ring_position("minecraft:strongholds", block));
        drop(locator);
        let Some(nearest) = nearest else {
            return;
        };
        let target = glam::DVec3::new(f64::from(nearest.x * 16), 0.0, f64::from(nearest.z * 16));
        let start = glam::DVec3::new(
            p.position.x,
            p.position.y + f64::from(p.dimensions.height) * 0.5,
            p.position.z,
        );
        // EyeOfEnder.signalTo.
        let delta = target - start;
        let horizontal = (delta.x * delta.x + delta.z * delta.z).sqrt();
        let target = if horizontal > 12.0 {
            start
                + glam::DVec3::new(
                    delta.x / horizontal * 12.0,
                    8.0,
                    delta.z / horizontal * 12.0,
                )
        } else {
            target
        };
        let survive = self.world.random.next_int_bound(5).unwrap_or(0) > 0;
        let at = [p.position.x, p.position.y, p.position.z];
        let ctx = self.player_context(None);
        self.post_game_event(
            "minecraft:projectile_shoot",
            [start.x, start.y, start.z],
            ctx,
        );
        let id = self.take_entity_id();
        self.end.eyes.push(EyeOfEnder {
            join: horizon_client::join_seq::JoinSeq::next(),
            id,
            position: start,
            previous: start,
            velocity: glam::DVec3::ZERO,
            target,
            life: 0,
            survive,
            item: EyeOfEnder::stack_of(stack),
        });
        let r = self.world.random.next_float();
        let pitch = 0.33 + r * (0.5 - 0.33);
        self.audio
            .play("minecraft:entity.ender_eye.launch", Some(at), 1.0, pitch);
        // CriteriaTriggers.USED_ENDER_EYE, against the feature's block.
        let (dx, dz) = (
            at[0] - f64::from(nearest.x * 16),
            at[2] - f64::from(nearest.z * 16),
        );
        self.trigger_used_ender_eye(dx * dx + dz * dz);
        self.consume_held();
        self.award_stat("used", "minecraft:ender_eye", 1);
        self.swing_arm();
    }

    /// EyeOfEnder.tick: fly, then drop (4 in 5) or shatter after 80 ticks.
    fn tick_eyes(&mut self) {
        let _save_lease = horizon_client::join_seq::visibility::PassLease::enter();
        let mut eyes = std::mem::take(&mut self.end.eyes);
        let mut shattered = Vec::new();
        eyes.retain_mut(|eye| {
            eye.previous = eye.position;
            let next = eye.position + eye.velocity;
            eye.velocity = EyeOfEnder::update_delta(eye.velocity, next, eye.target);
            eye.position = next;
            // Its move is filed at once (told with the dragon's step), also for one about to go.
            self.entity_section_step(eye.id, eye.previous.to_array(), next.to_array());
            eye.life += 1;
            if eye.life <= 80 {
                return true;
            }
            let at = eye.position.to_array();
            self.audio
                .play("minecraft:entity.ender_eye.death", Some(at), 1.0, 1.0);
            if eye.survive {
                // new ItemEntity(level, x, y, z, getItem()): the thrown
                // stack, with a random spread and 0.2 up.
                let vx = self.world.random.next_double() * 0.2 - 0.1;
                let vz = self.world.random.next_double() * 0.2 - 0.1;
                self.spawn_item(eye.item.clone(), at, [vx, 0.2, vz], 0);
            } else {
                shattered.push(at.map(|v| v.floor() as i32));
            }
            false
        });
        self.end.eyes = eyes;
        for pos in shattered {
            self.level_event_at(2003, pos, 0);
        }
    }

    /// `LevelEventHandler` 2003: a shattered eye's item crumbs and two rings
    /// of portal particles drawn in towards it.
    pub(super) fn eye_break_particles(&mut self, pos: [i32; 3]) {
        let (x, y, z) = (
            f64::from(pos[0]) + 0.5,
            f64::from(pos[1]),
            f64::from(pos[2]) + 0.5,
        );
        let crumbs = self.item_particle(&ItemStack::new("minecraft:ender_eye", 1));
        for _ in 0..8 {
            let r = self.particles.random();
            let v = [
                r.next_gaussian() * 0.15,
                r.next_double() * 0.2,
                r.next_gaussian() * 0.15,
            ];
            self.particles.add(&crumbs, [x, y, z], v);
        }
        let portal = ParticleOptions::simple(ParticleType::Portal);
        let mut angle = 0.0f64;
        while angle < std::f64::consts::PI * 2.0 {
            let (c, s) = (angle.cos(), angle.sin());
            let at = [x + c * 5.0, y - 0.4, z + s * 5.0];
            self.particles.add(&portal, at, [c * -5.0, 0.0, s * -5.0]);
            self.particles.add(&portal, at, [c * -7.0, 0.0, s * -7.0]);
            angle += std::f64::consts::PI / 20.0;
        }
    }

    /// `EyeOfEnder.tick` on a client: behind each eye (a quarter of its last
    /// move back), four bubbles in water, else a portal particle.
    pub(super) fn eye_particles(&mut self) {
        for i in 0..self.end.eyes.len() {
            let e = &self.end.eyes[i];
            let movement = (e.position - e.previous).to_array();
            let origin = (e.position - (e.position - e.previous) * 0.25).to_array();
            let block = origin.map(|v| v.floor() as i32);
            let water = self
                .res
                .facts()
                .get(self.world.block(block[0], block[1], block[2]))
                .fluid
                == horizon_client::blocks::Fluid::Water;
            if water {
                let bubble = ParticleOptions::simple(ParticleType::Bubble);
                for _ in 0..4 {
                    self.particles.add(&bubble, origin, movement);
                }
            } else {
                let r = self.particles.random();
                let x = origin[0] + r.next_double() * 0.6 - 0.3;
                let z = origin[2] + r.next_double() * 0.6 - 0.3;
                let portal = ParticleOptions::simple(ParticleType::Portal);
                self.particles
                    .add(&portal, [x, origin[1] - 0.5, z], movement);
            }
        }
    }
    /// `ThrownItemRenderer` (scale 1, full-bright) for the eyes in flight: the
    /// stack each carries (`ItemSupplier.getItem`, `DATA_ITEM_STACK`) as its
    /// GROUND item model, turned to face the camera.
    pub(super) fn eye_geometry(
        &self,
        camera: glam::DVec3,
    ) -> impl FnMut(&EyeOfEnder, &mut Vec<Vertex>) + '_ {
        let alpha = self.clock.fraction();
        let orientation = glam::Mat4::from_quat(self.camera_orientation());
        let light = horizon_client::block_entity_render::vertex_light(0xFF);
        move |eye, out| {
            self.mark_entity(out.len(), "minecraft:eye_of_ender");
            self.mark_object_motion(out.len(), eye.id);
            let p = eye.previous + (eye.position - eye.previous) * alpha;
            if !self.mod_entity_pre(camera, out, || {
                super::native_thing_draw::Thing::new(
                    eye.id,
                    "minecraft:eye_of_ender",
                    alpha as f32,
                    eye.previous,
                    eye.position,
                )
                .aged(eye.life as f32)
                .lit(light)
            }) {
                return;
            }
            let owner = super::item_draw::owner_at(p.to_array(), 0.0, "minecraft:eye_of_ender");
            let state = self.resolve_item(
                &eye.item,
                horizon_assets::item_model::DisplayContext::Ground,
                Some(&owner),
                0,
            );
            if state.is_empty() {
                return;
            }
            let pose = glam::Mat4::from_translation((p - camera).as_vec3()) * orientation;
            self.submit_item_world(&state, pose, light, out);
        }
    }

    // ---- End gateway travel for the entities ----

    /// `EndGatewayBlock.entityInside` for the entities: the gateway blocks
    /// their box swept through. A falling block enters in its own tick
    /// (`falling_through_gateway`). It has no dimension
    /// test, so a gateway outside the End takes them in too (without a saved
    /// exit it has no destination there). A gateway that is cooling down
    /// (`TheEndGatewayBlockEntity.triggerCooldown`) takes nobody in.
    /// `entityInside` comes from the entity's own tick
    /// (`applyEffectsFromBlocks`), and `ServerLevel.tick` ticks only the
    /// entities in entity-ticking chunks: one past the simulation distance
    /// enters none (and costs nothing here, however many lie there).
    pub(super) fn find_end_gateway_portals(&mut self) {
        if self.remote.is_some() {
            return;
        }
        // No loaded End gateway (nearly always outside the End): the walk would find
        // nothing. Travellers already inside one (removed under them) still advance.
        let mut sections = std::mem::take(&mut self.end.gateway_sections);
        if !self.level_may_hold_gateway(&mut sections) {
            self.end.gateway_sections = sections;
            self.handle_gateways(PortalPass::AfterMove);
            return;
        }
        let mut inside = self.entities_in_gateways(&mut sections);
        self.end.gateway_sections = sections;
        // `ServerLevel.tick` goes by the order they joined: the first one in
        // starts the gateway's cooldown.
        inside.sort_by_key(|&(join, ..)| join);
        // Every box is swept before any owner trigger runs: a trigger can place
        // blocks (an advancement reward function), and a later entity must not
        // be looked for among them.
        for &(_, id, pos, _) in &inside {
            let pearl = self.creatures.projectiles.iter().find(|p| p.id == id);
            if let Some(guest) = pearl.and_then(pearl_thrower) {
                self.pearl_owner_in_gateway(guest, pos);
            }
        }
        for (_, id, pos, after_move) in inside {
            // One entity at a time: the gateway cools down for 40 ticks.
            if !self.gateway_enter([pos.x, pos.y, pos.z]) {
                continue;
            }
            // An entity that just came through any portal stays out of this one.
            if self.restart_portal_cooldown(id) {
                // `handlePortal` comes after the gateway's block effect in the same tick.
                if after_move && let Some(state) = self.portals.level.entities.get_mut(&id) {
                    state.cooldown -= 1;
                }
                continue;
            }
            let delay = self.dimension_changing_delay(id);
            self.end
                .travel
                .travellers
                .entry(id)
                .or_default()
                .enter_with_delay(pos, delay);
        }
        // The shots apply the gateway's block effect before `Entity.handlePortal`.
        self.handle_gateways(PortalPass::AfterMove);
    }

    /// The entities in End gateways that `Entity.canUsePortal` lets through, and
    /// whether their tick calls `handlePortal` after it moved them.
    fn entities_in_gateways(
        &self,
        sections: &mut PortalSections,
    ) -> Vec<(JoinSeq, u32, BlockPos, bool)> {
        let ticking = self.entity_ticking_area();
        let frozen = self.mobs_below_off_level();
        let mut inside: Vec<(JoinSeq, u32, BlockPos, bool)> = Vec::new();
        for_each_entity!(entity_lists_of!(self), entity => {
            let (id, to) = (entity.id(), entity.position());
            let Some(bounds) = entity.portal_bounds(to).filter(|_| entity.portal_sweeps()) else {
                continue;
            };
            let began = entity
                .portal_from()
                .unwrap_or_else(|| self.portals.before.get(&id).copied().unwrap_or(to));
            if frozen.contains(&id)
                || !ticking(began.x.floor() as i32, began.z.floor() as i32)
                || !entity.can_use_portal(self)
            {
                continue;
            }
            let from = if entity.portal_on_the_way(self) { began } else { to };
            if let Some(pos) = self.swept_gateway(from, to, bounds, sections) {
                let after_move = PortalPass::of(entity) == PortalPass::AfterMove;
                inside.push((entity.join_seq(), id, pos, after_move));
            }
        });
        for crystal in &self.crystals {
            let at = crystal.position;
            if ticking(at.x.floor() as i32, at.z.floor() as i32)
                && let Some(pos) = self.swept_gateway(at, at, crystal.bounds(), sections)
            {
                inside.push((crystal.join_seq(), crystal.id, pos, true));
            }
        }
        // `Entity.canUsePortal`: a passenger goes with its vehicle, but a
        // `ThrowableProjectile` may always use one.
        inside.retain(|&(_, id, ..)| {
            !self.waiting_at_gateway(id) && (self.is_throwable(id) || !self.rides(id))
        });
        inside
    }

    /// Whether a loaded section has an End gateway state in its palette. Not without a
    /// gateway block entity in the level: every placement path makes it beside the block
    /// (the gateway feature, block edits, chunk saves).
    pub(super) fn level_may_hold_gateway(&self, sections: &mut PortalSections) -> bool {
        let listed = horizon_client::block_entities::Listed::EndGateway;
        self.world.block_entities.listed(listed).next().is_some()
            && sections.any(&self.world.chunks, |v| self.is_gateway_state(v))
    }

    /// An End gateway state, by its id in a palette. A global palette asks
    /// about state ids no registry holds, which `state_count` turns away.
    fn is_gateway_state(&self, v: u32) -> bool {
        let state = horizon_world::registry::BlockStateId(v);
        let behaviours = self.res.behaviours();
        (v as usize) < behaviours.table.state_count()
            && (&*self.res.facts().get(state).name == "minecraft:end_gateway"
                || behaviours
                    .data(state)
                    .is(horizon_world::level::classes::Class::EndGateway))
    }

    /// The End gateway block a box, `bounds` at `to`, swept through from `from`.
    /// A section without one in its palette is not searched.
    fn swept_gateway(
        &self,
        from: Vec3,
        to: Vec3,
        bounds: Aabb,
        sections: &mut PortalSections,
    ) -> Option<BlockPos> {
        let start = bounds.move_by(from.subtract(to));
        let reach = bounds.union_bounds(start).inflate(Vec3::new(1.0, 1.0, 1.0));
        let (min, max) = (reach.min_position(), reach.max_position());
        if min.is_finite()
            && max.is_finite()
            && !sections.may_hold(
                &self.world.chunks,
                self.world.bottom_y(),
                self.world.layout().sections() as i32 - 1,
                BlockPos::containing(min),
                BlockPos::containing(max),
                |v| self.is_gateway_state(v),
            )
        {
            return None;
        }
        horizon_client::end_gateway::swept_gateway_box(from, to, bounds, |p| {
            &*self.res.facts().get(self.world.block(p.x, p.y, p.z)).name == "minecraft:end_gateway"
        })
    }

    /// Whether entity `id` is a passenger.
    fn rides(&self, id: u32) -> bool {
        self.vehicle_rides(id)
            || (self.armor_stands.iter()).any(|stand| stand.id == id && stand.vehicle.is_some())
    }

    /// A `ThrowableProjectile`.
    fn is_throwable(&self, id: u32) -> bool {
        (self.creatures.projectiles.iter())
            .any(|p| p.id == id && (p.is_thrown() || p.kind == ProjectileKind::ExperienceBottle))
    }

    /// Whether entity `id` went into an End gateway whose exit is still loading:
    /// vanilla has it there at once, so it does not tick until then.
    pub(super) fn waiting_at_gateway(&self, id: u32) -> bool {
        (self.end.travel.arrivals.iter()).any(|arrival| arrival.live_id() == Some(id))
    }

    /// The gateway that `Entity.handlePortal` takes shot `p` through right after
    /// it flew from `from` to `to`, before it hits anything, and where it comes
    /// out: None while that is not known or loaded. The gateway takes an entity
    /// that joined the level before the shot first.
    pub(super) fn gateway_in_flight(
        &self,
        p: &(impl Entity + horizon_client::join_seq::Joined),
        from: Vec3,
        to: Vec3,
        sections: &mut PortalSections,
    ) -> Option<(BlockPos, Option<Vec3>)> {
        use horizon_client::nether_portal::portal_cooldown;
        let (id, bounds) = (p.id(), p.portal_bounds(to).filter(|_| p.portal_sweeps())?);
        if portal_cooldown(&self.portals.level.entities, id) > 0
            || (self.end.travel.travellers.get(&id)).is_some_and(|t| t.cooldown() > 0)
        {
            return None;
        }
        let pos = self.swept_gateway(from, to, bounds, sections)?;
        if !self.gateway_available([pos.x, pos.y, pos.z])
            || self.rides(id)
            || self.older_in_gateway(p.join_seq(), pos, sections)
        {
            return None;
        }
        let (job, target) = GatewayJob::plan(self.dim, &self.world, [pos.x, pos.y, pos.z]);
        (job != GatewayJob::NoDestination).then(|| (pos, self.loaded_exit(job, target)))
    }

    /// Whether an entity that joined before `join` is in the gateway at `pos`.
    fn older_in_gateway(
        &self,
        join: JoinSeq,
        pos: BlockPos,
        sections: &mut PortalSections,
    ) -> bool {
        (self.entities_in_gateways(sections).iter())
            .any(|&(older, _, gateway, _)| older < join && gateway == pos)
    }

    /// Where a gateway leads, if its exit is known and loaded.
    fn loaded_exit(&self, job: GatewayJob, target: Vec3) -> Option<Vec3> {
        match job {
            GatewayJob::Known { exit, exact }
                if self.world.chunks.contains_key(&Self::chunk_of(target)) =>
            {
                self.known_landing(exit, exact)
            }
            _ => None,
        }
    }

    /// A shot went through `gateway` at the end of its `move_there`, came out at
    /// `exit` ([`Self::gateway_in_flight`]) and hit what it met.
    pub(super) fn shot_through_gateway(
        &mut self,
        target: super::commands::Target,
        move_there: super::block_ticks::BodyContact,
        gateway: BlockPos,
        exit: Vec3,
    ) {
        let (id, from) = (move_there.id, move_there.movement.to);
        // `applyEffectsFromBlocks` comes before the gateway.
        self.leaving_body_contacts(move_there);
        self.gateway_enter([gateway.x, gateway.y, gateway.z]);
        let state = self.portals.level.entities.entry(id).or_default();
        state.cooldown = PROJECTILE_DELAY;
        self.came_through_gateway(target, id, from, exit);
    }

    /// `Entity.teleportSameDimension` of an entity that a gateway moved from
    /// `from` to `exit` in its own tick.
    fn came_through_gateway(
        &mut self,
        target: super::commands::Target,
        id: u32,
        from: Vec3,
        exit: Vec3,
    ) {
        self.end.travel.came_out.push(id);
        let (from, to) = (from.components(), exit.components());
        self.teleport_passengers(target, from, to, None);
        if self.options.dedicated.is_some() {
            self.native_entity_teleport(self.dim.id(), id, from, to);
        }
        self.place_portal_ticket(Self::chunk_of(exit));
    }

    /// `FallingBlockEntity.tick`: the block enters the End gateway it fell
    /// through and comes out of it before it lands. Whether it waits for the
    /// gateway's exit instead.
    /// `cooldown` is its portal cooldown from before this tick.
    pub(super) fn falling_through_gateway(
        &mut self,
        f: &mut super::FallingBlock,
        cooldown: i32,
    ) -> bool {
        if self.remote.is_some() || f.id == 0 {
            return false;
        }
        let mut sections = std::mem::take(&mut self.end.gateway_sections);
        let entry = self
            .level_may_hold_gateway(&mut sections)
            .then(|| self.swept_gateway(f.previous, f.position, f.bounds(), &mut sections))
            .flatten()
            .filter(|&pos| !self.older_in_gateway(f.join, pos, &mut sections));
        self.end.gateway_sections = sections;
        let Some(pos) = entry else {
            return false;
        };
        let gateway = [pos.x, pos.y, pos.z];
        if self.rides(f.id) || !self.gateway_enter(gateway) {
            return false;
        }
        f.portal.cooldown = self.dimension_changing_delay(f.id);
        if cooldown > 0 {
            // `setAsInsidePortal` starts it again before `handlePortal` counts it down.
            f.portal.cooldown -= 1;
            return false;
        }
        let (job, target) = self.gateway_job(gateway);
        if job == GatewayJob::NoDestination {
            return false;
        }
        let Some(at) = self.loaded_exit(job, target) else {
            self.end.travel.arrivals.push(GatewayArrival {
                traveller: Arriving::Live(f.id),
                job,
                target,
            });
            return true;
        };
        let (id, from) = (f.id, f.position);
        let move_there = super::block_ticks::BodyContact::of(&Box::new(f.clone()));
        (f.position, f.previous) = (at, at);
        self.with_entity_held_out(id, |game| {
            game.leaving_body_contacts(move_there);
            game.came_through_gateway(super::commands::Target::Falling(id), id, from, at);
        });
        false
    }

    /// `ThrownEnderpearl.onInsideBlock` in an End gateway: its owner's
    /// `ServerPlayer.onInsideBlock`, the enter_block trigger, as if they had
    /// walked in. A guest's pearl triggers theirs; one whose guest has left
    /// has no owner.
    pub(super) fn pearl_owner_in_gateway(&mut self, guest: Option<u32>, pos: BlockPos) {
        let state = self.world.block(pos.x, pos.y, pos.z);
        let Some(conn) = guest else {
            self.trigger_enter_block(state);
            return;
        };
        self.as_guest(conn, |g| g.trigger_enter_block(state));
    }

    /// `Entity.getPortalCooldown` of an ender pearl: an End gateway keeps its
    /// own count, the other portals the level's portal state (zero when it has none).
    pub(super) fn pearl_portal_cooldown(&self, id: u32) -> i32 {
        self.end.travel.travellers.get(&id).map_or_else(
            || horizon_client::nether_portal::portal_cooldown(&self.portals.level.entities, id),
            |t| t.cooldown(),
        )
    }

    /// Advance this item's gateway cooldown and travel just before its own
    /// movement. An earlier hopper or merge can already have taken it.
    pub(super) fn handle_item_gateway(&mut self, join: horizon_client::join_seq::JoinSeq) {
        let Some(i) = self.dropped.locate(join) else {
            return;
        };
        let item = &self.dropped[i];
        let at = item.position;
        let ticks = self.entity_ticking_area()(at.x.floor() as i32, at.z.floor() as i32);
        self.advance_gateway_travellers([(item.id, true, ticks)]);
    }

    /// Drive just the gateway phase in portal fixtures.
    #[cfg(test)]
    pub(super) fn handle_item_gateway_portals(&mut self) {
        let joins: Vec<_> = self.dropped.iter().map(|item| item.join).collect();
        for join in joins {
            self.handle_item_gateway(join);
        }
    }

    /// `Entity.handlePortal` for the mobs and a shulker's bullets in an End gateway.
    pub(super) fn handle_end_gateway_portals(&mut self) {
        self.handle_gateways(PortalPass::BeforeMove);
    }

    /// [`Game::handle_portals`] for the End gateways.
    pub(super) fn handle_gateways(&mut self, pass: PortalPass) {
        // Nobody in a gateway: nothing to look up.
        if self.remote.is_some() || self.end.travel.travellers.is_empty() {
            return;
        }
        // `handlePortal` runs in the entity's tick: one past the simulation
        // distance waits in its gateway, its state kept as it is.
        let ticking = self.entity_ticking_area();
        let travellers = &self.end.travel.travellers;
        // Items advance their cooldown at their own ordered turn.
        let mut present: std::collections::HashSet<u32> =
            self.dropped.iter().map(|item| item.id).collect();
        let mut ids: Vec<(u32, bool, bool)> = Vec::new();
        for_each_entity!(entity_lists_of!(self), entity => {
            let id = entity.id();
            let Some(traveller) = travellers.get(&id) else {
                continue;
            };
            let item = !present.insert(id);
            let again = pass == PortalPass::AfterMove
                && entity.portal_again_after_move()
                && traveller.is_inside();
            if !item && !entity.skips_base_tick() && (PortalPass::of(entity) == pass || again) {
                // It ticks by where that tick began, however far it moved since.
                let moved_from = entity.portal_from().filter(|_| pass == PortalPass::AfterMove);
                let at = moved_from.unwrap_or(entity.position());
                ids.push((
                    id,
                    entity.can_use_portal(self),
                    ticking(at.x.floor() as i32, at.z.floor() as i32),
                ));
            }
        });
        for crystal in &self.crystals {
            present.insert(crystal.id);
            if pass == PortalPass::AfterMove {
                let at = crystal.position;
                let ticks = ticking(at.x.floor() as i32, at.z.floor() as i32);
                ids.push((crystal.id, true, ticks));
            }
        }
        // A pearl waiting for its exit keeps its portal cooldown.
        present.extend(self.end.travel.arrivals.iter().map(|a| match &a.traveller {
            Arriving::Pearl(p) => p.id,
            Arriving::Live(id) => *id,
        }));
        self.end
            .travel
            .travellers
            .retain(|id, _| present.contains(id));
        self.advance_gateway_travellers(ids);
    }

    fn advance_gateway_travellers(&mut self, ids: impl IntoIterator<Item = (u32, bool, bool)>) {
        let mut leaving: Vec<(u32, BlockPos)> = Vec::new();
        for (id, allowed, ticking) in ids {
            if !ticking {
                continue;
            }
            // Only an entity in a gateway has a state: skip the others before
            // the per-id lookups below, which walk the entity lists.
            if !self.end.travel.travellers.contains_key(&id) {
                continue;
            }
            let delay = self.dimension_changing_delay(id);
            let Some(state) = self.end.travel.travellers.get_mut(&id) else {
                continue;
            };
            // The End gateway has no transition time (Portal.getPortalTransitionTime).
            if let Some(entry) = state.travel_with_delay(allowed, delay) {
                leaving.push((id, entry));
            }
            if state.is_done() {
                self.end.travel.travellers.remove(&id);
            }
        }
        for (id, entry) in leaving {
            self.send_through_gateway(id, entry);
        }
    }

    /// `Entity.teleportToPortalDestination` for an entity that goes through an
    /// End gateway: an ordinary same-level entity stays live while the exit loads.
    /// A gateway's destination is its own level (`EndGatewayBlock` builds the
    /// transition in the source level), so `Entity.canTeleport`'s
    /// End-to-Overworld credits gate never applies here, passengers included.
    fn send_through_gateway(&mut self, id: u32, gateway: BlockPos) {
        let pearl = (self.creatures.projectiles.iter())
            .position(|p| p.id == id && p.kind == ProjectileKind::EnderPearl);
        let (job, target) = self.gateway_job([gateway.x, gateway.y, gateway.z]);
        if job == GatewayJob::NoDestination {
            return;
        }
        let traveller = if let Some(i) = pearl {
            self.unlink_passenger(id);
            let pearl = Box::new(self.creatures.projectiles.remove(i));
            self.native_leave_skip(id);
            Arriving::Pearl(pearl)
        } else {
            Arriving::Live(id)
        };
        let arrival = GatewayArrival {
            traveller,
            job,
            target,
        };
        // It is at the exit before it moves this tick, once that has loaded.
        if let Some(waiting) = self.arrive_through_gateway(arrival) {
            self.end.travel.arrivals.push(waiting);
        }
    }

    /// The pearls that wait at a gateway's exit: in no list of the level, but not destroyed.
    pub(in crate::game) fn waiting_pearl_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.end
            .travel
            .arrivals
            .iter()
            .filter_map(GatewayArrival::pearl_id)
    }

    /// The entities that reached a gateway's exit: they land where the
    /// gateway leads, once its chunks have loaded.
    pub(super) fn resolve_end_gateway_arrivals(&mut self) -> Result<()> {
        if self.remote.is_some() {
            return Ok(());
        }
        for arrival in std::mem::take(&mut self.end.travel.arrivals) {
            if let Some(waiting) = self.arrive_through_gateway(arrival) {
                self.end.travel.arrivals.push(waiting);
            }
        }
        Ok(())
    }

    /// `Entity.teleport` of a gateway traveller once its exit's chunk has
    /// loaded: the ordinary entity moves live and a pearl flies on from there.
    /// The traveller comes back while it still waits.
    fn arrive_through_gateway(&mut self, arrival: GatewayArrival) -> Option<GatewayArrival> {
        let chunk = |at: Vec3| ((at.x.floor() as i32) >> 4, (at.z.floor() as i32) >> 4);
        if !self.world.chunks.contains_key(&chunk(arrival.target))
            || arrival.job.source_chunk().is_some_and(|c| {
                self.foreign_chunk_owner(self.dim, c).is_none()
                    && !self.world.chunks.contains_key(&c)
            })
        {
            return Some(arrival);
        }
        let at = match self.resolve_gateway(arrival.job, arrival.target) {
            Ok(Some(at)) => at,
            // The exit search waits for a candidate chunk to load.
            Ok(None) => return Some(arrival),
            Err(e) => {
                // The traveller waits for the exit: the failure is retried.
                log::warn!("End gateway: {e}");
                return Some(arrival);
            }
        };
        let key = chunk(at);
        match arrival.traveller {
            Arriving::Live(id) => {
                if let Some(target) = self.level_entity(id as i32) {
                    // Entity.teleportSameDimension keeps the live entity and moves every
                    // passenger in the same operation. The gateway's transition has
                    // `Relative.DELTA`: the motion `/tp`'s rule in there stops is put back.
                    let motion = self.transition_motion(target);
                    // `Entity.teleport`: a `ThrowableProjectile` leaves its vehicle.
                    if self.rides(id) {
                        self.unlink_passenger(id);
                    }
                    let crystal_fall = self.crystals.iter().find(|c| c.id == id).map(|c| c.fall);
                    self.teleport_to_in_level(
                        target,
                        [at.x, at.y, at.z],
                        None,
                        [false; 3],
                        false,
                        false,
                    );
                    if let Some(motion) = motion {
                        self.restore_transition_motion(target, motion);
                    }
                    if let Some(fall) = crystal_fall
                        && let Some(crystal) = self.crystals.iter_mut().find(|c| c.id == id)
                    {
                        crystal.fall = fall;
                    }
                    self.set_gateway_cooldown(target, id);
                    self.place_portal_ticket(key);
                }
            }
            Arriving::Pearl(mut pearl) => {
                horizon_client::end_gateway::place_pearl(&mut pearl, at);
                // ThrownEnderpearl.teleport: placePortalTicket where it came out.
                // That ticket makes the chunk tick, so the pearl falls; the travel's own
                // entry keeps the chunk loaded until streaming has read the ticket.
                self.place_portal_ticket(key);
                self.end.travel.tickets.retain(|(c, _)| *c != key);
                self.end.travel.tickets.push((key, PORTAL_TICKET));
                self.add_projectile(*pearl);
            }
        }
        None
    }

    /// `Entity.setPortalCooldown` at the exit. A falling block keeps its own.
    fn set_gateway_cooldown(&mut self, target: super::commands::Target, id: u32) {
        use super::commands::Target;
        match target {
            Target::Falling(_) => {
                let delay = self.dimension_changing_delay(id);
                if let Some(i) = self.falling.iter().position(|f| f.id == id) {
                    self.falling.update(i, |f| f.portal.cooldown = delay);
                }
            }
            _ => self.set_portal_cooldown(id),
        }
        // `AbstractArrow.tick` comes to `Entity.baseTick`, which counts the
        // cooldown down, after its flight took it through.
        let arrow = match target {
            Target::Trident(_) => true,
            Target::Projectile(_) => {
                (self.creatures.projectiles.iter()).any(|p| p.id == id && p.is_arrow())
            }
            _ => false,
        };
        if arrow {
            if let Some(state) = self.portals.level.entities.get_mut(&id) {
                state.cooldown = PROJECTILE_DELAY - 1;
            }
            if let Some(traveller) = self.end.travel.travellers.get_mut(&id) {
                traveller.set_cooldown(PROJECTILE_DELAY - 1);
            }
        }
    }

    /// The chunks the entities waiting to arrive need, kept loaded like the
    /// areas a server keeps around its players.
    pub(super) fn keep_gateway_destinations(&mut self) {
        let in_end = self.dim == Dim::End;
        let areas = &self.end.travel.areas;
        // The exit searches' chunks are End chunks, asked for in the End's ticks.
        let searched =
            |c: &(i32, i32)| in_end && self.end.search.iter().any(|(_, s)| s.contains(c));
        self.streaming
            .extra
            .retain(|&(c, r)| !(r == 1 && (areas.contains(&c) || searched(&c))));
        if in_end {
            // A search's chunks are released once no traveller waits for its gateway.
            let waiting: Vec<[i32; 3]> = self
                .end
                .travel
                .arrivals
                .iter()
                .map(|a| a.job)
                .chain(self.gateway_trip_jobs())
                .filter_map(|job| match job {
                    GatewayJob::Find { gateway, .. } => Some(gateway),
                    GatewayJob::Known { .. } | GatewayJob::NoDestination => None,
                })
                .collect();
            self.end.search.retain(|(g, _)| waiting.contains(g));
        }
        // The pearls' portal tickets hold their chunks, and run out there
        // (TicketType.PORTAL's timeout).
        self.end.travel.tickets.retain_mut(|(_, ticks)| {
            *ticks = ticks.saturating_sub(1);
            *ticks > 0
        });
        self.end.tick_resolved_exits();
        let mut areas = Vec::new();
        let arrivals = self.end.travel.arrivals.iter().map(|a| {
            (
                (a.target.x.floor() as i32) >> 4,
                (a.target.z.floor() as i32) >> 4,
            )
        });
        let tickets = self.end.travel.tickets.iter();
        let sources: Vec<(i32, i32)> = self
            .end
            .travel
            .arrivals
            .iter()
            .filter_map(|a| a.job.source_chunk())
            .chain(self.gateway_source_chunks())
            .filter(|&c| self.foreign_chunk_owner(self.dim, c).is_none())
            .collect();
        let search = self
            .end
            .search
            .iter()
            .filter(|_| in_end)
            .flat_map(|(_, s)| s.iter().copied());
        for c in arrivals
            .chain(tickets.map(|&(c, _)| c))
            .chain(sources)
            .chain(search)
        {
            if !areas.contains(&c) {
                areas.push(c);
                self.streaming.extra.push((c, 1));
            }
        }
        self.end.travel.areas = areas;
    }
}

#[cfg(test)]
#[path = "end/end_gateway_ticking_tests.rs"]
mod ticking_tests;

#[cfg(test)]
#[path = "end/end_gateway_entities_tests.rs"]
mod entities_tests;

#[cfg(test)]
#[path = "tests/end_gateway_exit_search_tests.rs"]
mod exit_search_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_client::containers::EndGateway;

    #[test]
    fn a_new_exit_keeps_the_gateways_exact_teleport() {
        let exact = BlockEntity::EndGateway(EndGateway {
            exact_teleport: true,
            ..Default::default()
        });
        let plain = BlockEntity::EndGateway(EndGateway::default());
        assert!(exact_teleport(Some(&exact)));
        assert!(!exact_teleport(Some(&plain)));
        assert!(!exact_teleport(None));
        assert!(!exact_teleport(Some(&BlockEntity::DaylightDetector)));
        let exit = [8, 100, 0];
        // Exact: the exit itself, nothing is searched for.
        assert_eq!(exit_target(exit, true, |_| panic!("searched")), exit);
        assert_eq!(
            exit_target(exit, false, |e| [e[0], e[1] + 11, e[2]]),
            [8, 111, 0]
        );
    }

    #[test]
    #[ignore = "daily"]
    fn a_pearl_reads_its_end_gateway_cooldown_and_refuses_the_write() {
        use super::super::native_entity_refs::tests::with_game;

        with_game(|game| {
            game.add_projectile(Projectile::new(
                ProjectileKind::EnderPearl,
                Vec3::ZERO,
                None,
            ));
            let id = game.creatures.projectiles[0].id;
            let pearl = game.entity(id).unwrap();
            assert_eq!(pearl.portal_cooldown(game), Some(0));
            // The write refuses a pearl by name: its cooldown is the End
            // gateway traveller's, not the level's portal state.
            assert!(!pearl.set_portal_cooldown(game, 40));
            assert_eq!(pearl.portal_cooldown(game), Some(0));
            let traveller = game.end.travel.travellers.entry(id).or_default();
            traveller.enter(BlockPos::new(0, 64, 0));
            assert!(traveller.travel(true).is_some());
            assert_eq!(pearl.portal_cooldown(game), Some(300));
            assert!(!pearl.set_portal_cooldown(game, 40));
            assert_eq!(pearl.portal_cooldown(game), Some(300));
        });
    }

    #[test]
    #[ignore = "daily"]
    fn an_entity_keeps_its_motion_through_a_gateway() {
        use super::super::native_entity_refs::tests::with_game;

        with_game(|game| {
            // The exit's chunk is loaded, so the arrival does not wait.
            game.world.chunks.insert(
                (0, 0),
                std::sync::Arc::new(horizon_client::chunk::Chunk::empty(0, 0)),
            );
            game.spawn_item_own(
                horizon_client::items::ItemStack::new("minecraft:stick", 1),
                [2.5, 100.0, 2.5],
                0,
            );
            let id = game.dropped.last().unwrap().id;
            let target = Vec3::new(12.5, 100.0, 12.5);
            let motion = Vec3::new(0.117, 0.25, -0.05);
            game.dropped
                .iter_mut()
                .find(|d| d.id == id)
                .unwrap()
                .velocity = motion;
            let arrival = GatewayArrival {
                traveller: Arriving::Live(id),
                job: GatewayJob::Known {
                    exit: [12, 100, 12],
                    exact: true,
                },
                target,
            };
            assert!(game.arrive_through_gateway(arrival).is_none());
            // Entity.teleportSameDimension with the gateway's Relative.DELTA: the
            // entity is at the exit and its motion is kept.
            let item = game.dropped.iter().find(|d| d.id == id).unwrap();
            let (at, to) = (item.position, target);
            for (a, t) in [(at.x, to.x), (at.y, to.y), (at.z, to.z)] {
                assert!((a - t).abs() < 1e-3, "{at:?}");
            }
            assert_eq!(item.velocity, motion);
        });
    }

    #[test]
    fn leaving_the_end_without_a_point_of_its_own_goes_to_the_world_spawn() {
        let world = Some([220, 63, -41]);
        assert_eq!(fallback_spawn(None, world), Vec3::new(220.5, 63.0, -40.5));
        assert_eq!(
            fallback_spawn(Some(Vec3::new(10.5, 70.0, 12.5)), world),
            Vec3::new(10.5, 70.0, 12.5)
        );
        assert_eq!(
            fallback_spawn(Some(Vec3::new(10.5, 70.0, 12.5)), None),
            Vec3::new(10.5, 70.0, 12.5)
        );
        assert_eq!(fallback_spawn(None, None), Vec3::new(0.5, 64.0, 0.5));
    }

    #[test]
    fn end_gateway_job_reads_the_block_entity_and_keeps_new_sources_loaded() {
        let gateway = [702, 100, 0];
        let exit = [8, 100, 0];
        for exact in [true, false] {
            let entity = BlockEntity::EndGateway(EndGateway {
                exit_portal: Some(exit),
                exact_teleport: exact,
                ..Default::default()
            });
            assert_eq!(
                GatewayJob::for_gateway(gateway, Some(&entity)),
                GatewayJob::Known { exit, exact },
            );
        }
        let empty = BlockEntity::EndGateway(EndGateway::default());
        for entity in [None, Some(&empty)] {
            // A gateway without an exit searches outward, however far out it is;
            // `getPortalPosition` runs that search only in the End
            // (`Game::gateway_job` refuses it elsewhere).
            assert_eq!(
                GatewayJob::for_gateway(gateway, entity),
                GatewayJob::Find {
                    gateway,
                    exact: false
                }
            );
            let nearby = [96, 75, 0];
            let exact = BlockEntity::EndGateway(EndGateway {
                exact_teleport: true,
                ..Default::default()
            });
            assert_eq!(
                GatewayJob::for_gateway(nearby, Some(&exact)),
                GatewayJob::Find {
                    gateway: nearby,
                    exact: true
                }
            );
            assert_eq!(
                GatewayJob::for_gateway(nearby, entity),
                GatewayJob::Find {
                    gateway: nearby,
                    exact: false
                }
            );
        }
    }

    /// `EnderEyeItem.use` gives the eye one of the thrown stack
    /// (`EyeOfEnder.setItem`), and `EyeOfEnder.tick` drops that stack back
    /// when the eye survives: a renamed eye comes back with its name.
    #[test]
    #[ignore = "daily"]
    fn a_thrown_eye_drops_back_the_stack_it_was_thrown_from() {
        use horizon_core::nbt::Tag;
        crate::game::native_entity_refs::tests::with_game(|game| {
            let root =
                std::path::PathBuf::from(std::env::var_os("HORIZON_TEST_RESOURCES").unwrap());
            let terrain = VanillaTerrain::new(
                horizon_client::vanillagen::TerrainResources {
                    dir: &root.join("worldgen"),
                    data: Some(&game.pack.data_changes),
                    registry: &game.pack.assets.registry,
                    biomes: &game.res.core.biomes,
                    item_data: &game.res.core.item_data,
                },
                1234,
            )
            .unwrap();
            game.end.set_locator(Some(Arc::new(terrain)));
            game.player = Some(
                horizon_client::motion::PlayerMotion::new(
                    game.motion,
                    Vec3::new(10.5, 64.0, -3.25),
                )
                .unwrap(),
            );
            let components =
                Tag::compound([("minecraft:custom_name", Tag::String("Seeker".into()))]);
            let (damage, extra) = horizon_client::item_data::decode_components(Some(&components));
            let thrown = ItemStack {
                stack_id: Default::default(),
                item: "minecraft:ender_eye".into(),
                count: 3,
                damage,
                extra,
            };
            *game.held_mut() = Some(thrown.clone());
            assert!(game.use_ender_eye(&thrown, false).unwrap());
            assert_eq!(game.end.eyes.len(), 1, "the eye is thrown");
            game.end.eyes[0].survive = true;
            let before = game.dropped.len();
            for _ in 0..81 {
                game.tick_eyes();
            }
            assert!(game.end.eyes.is_empty(), "the eye dies on tick 81");
            let dropped: Vec<_> = game.dropped.iter().skip(before).map(|d| &d.stack).collect();
            assert_eq!(dropped, [&ItemStack { count: 1, ..thrown }]);
        });
    }

    /// `endFlashPosition`'s direction: the flash sprite's centre, 100 blocks away.
    #[test]
    fn the_end_flash_is_where_its_sprite_is() {
        let at =
            |x: f32, y: f32| flash_pose(x, y).transform_point3(glam::Vec3::new(0.0, 100.0, 0.0));
        // Straight up whatever the turn, and level toward the north at y_angle 180.
        assert!(at(-90.0, 37.0).abs_diff_eq(glam::Vec3::new(0.0, 100.0, 0.0), 1e-3));
        assert!(at(0.0, 180.0).abs_diff_eq(glam::Vec3::new(0.0, 0.0, -100.0), 1e-3));
        for (x, y) in [(-60.0, -180.0), (10.0, 95.0), (-25.0, 3.0)] {
            assert!((at(x, y).length() - 100.0).abs() < 1e-3);
        }
    }

    #[test]
    fn gateway_footprint_loaded_requires_all_boundary_chunks() {
        use horizon_client::chunk::Chunk;
        use horizon_world::registry::BlockStateId;

        let mut world = horizon_client::world::World::new(BlockStateId(0), 0);
        world.chunks.insert((0, 0), Arc::new(Chunk::empty(0, 0)));

        let origin = [15, 75, 8];
        assert!(world.loaded(origin[0], origin[2]));
        assert!(!Game::is_gateway_footprint_loaded(&world, origin));

        world.chunks.insert((1, 0), Arc::new(Chunk::empty(1, 0)));
        assert!(Game::is_gateway_footprint_loaded(&world, origin));
    }

    #[test]
    fn end_state_lend_and_take_back_preserve_eyes_and_live_arrivals() {
        let mut src = EndState::default();
        let mut dest = EndState::default();

        // Two eyes in flight: one in chunk (0, 0) (lent) and one in chunk (5, 5) (kept).
        src.add_remote_eye(10, [4.5, 70.0, 4.5], [0.1, 0.0, 0.0]);
        src.add_remote_eye(20, [84.5, 70.0, 84.5], [0.1, 0.0, 0.0]);

        let moved = horizon_core::fast_hash::FxHashSet::default();
        src.lend_region_state(&mut dest, &moved, |c| c == (0, 0));

        let src_ids: Vec<u32> = src.eye_positions().map(|(id, _)| id).collect();
        let dest_ids: Vec<u32> = dest.eye_positions().map(|(id, _)| id).collect();
        assert_eq!(src_ids, vec![20]);
        assert_eq!(dest_ids, vec![10]);

        src.take_region_state_back(&mut dest);
        let mut back_ids: Vec<u32> = src.eye_positions().map(|(id, _)| id).collect();
        back_ids.sort_unstable();
        assert_eq!(back_ids, vec![10, 20]);
        assert_eq!(dest.eye_positions().count(), 0);

        // take_live_arrivals extracts only matching Arriving::Live entries.
        src.travel
            .arrivals
            .push(GatewayArrival::live_for_test(30, [10, 70, 10]));
        src.travel
            .arrivals
            .push(GatewayArrival::live_for_test(31, [20, 70, 20]));
        let mut ids = horizon_core::fast_hash::FxHashSet::default();
        ids.insert(30);
        let taken = src.take_live_arrivals(&ids);
        assert_eq!(
            taken
                .iter()
                .filter_map(GatewayArrival::live_id)
                .collect::<Vec<_>>(),
            vec![30]
        );
        assert_eq!(
            src.travel
                .arrivals
                .iter()
                .filter_map(GatewayArrival::live_id)
                .collect::<Vec<_>>(),
            vec![31]
        );

        // resolved_exits merges max TTL on take_region_state_back and expires after TTL ticks.
        src.resolved_exits.insert([4, 70, 0], ([1024, 70, 0], 1));
        dest.resolved_exits.insert([4, 70, 0], ([1024, 70, 0], 3));
        src.take_region_state_back(&mut dest);
        assert_eq!(src.resolved_exit_for_test([4, 70, 0]), Some([1024, 70, 0]));
        src.tick_resolved_exits();
        src.tick_resolved_exits();
        assert_eq!(src.resolved_exit_for_test([4, 70, 0]), Some([1024, 70, 0]));
        src.tick_resolved_exits();
        assert_eq!(src.resolved_exit_for_test([4, 70, 0]), None);
    }
}

#[cfg(test)]
#[path = "end/gateway_cooldown_tests.rs"]
mod cooldown_tests;

#[cfg(test)]
#[path = "end/pending_gateway_tests.rs"]
mod pending_gateway_tests;
