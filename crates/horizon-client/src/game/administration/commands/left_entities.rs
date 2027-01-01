//! What command sources still hold once a command sent their entity to another level.
//! `Entity.teleportCrossDimension` makes a new entity there, and a `CommandSourceStack` keeps the
//! old, removed one: `@s` names it, with its UUID as the score holder, and a command that changes
//! the entity itself changes only that one.
use super::{Dim, Game, Target};
use horizon_client::{advancements::EntityView, entity_nbt, scoreboard, text::Text};
use horizon_core::{
    geometry::{Aabb, Vec3},
    nbt::Tag,
};
use std::borrow::Cow;

/// The `execute on` relations that survive `Entity.setRemoved`.
const KEPT_RELATIONS: [&str; 4] = ["owner", "origin", "target", "attacker"];

/// An entity as it left `level`.
pub(in crate::game) struct LeftEntity {
    target: Target,
    pub level: Dim,
    /// `getScoreboardName`.
    pub holder: Option<String>,
    pub kind: Cow<'static, str>,
    pub name: Text,
    pub plain_name: String,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub eye_height: f64,
    pub bounds: Option<Aabb>,
    pub nbt: Tag,
    /// `TamableAnimal.getRootOwner`.
    pub root_owner: Option<[i32; 4]>,
    view: EntityView,
    related: [Vec<Target>; KEPT_RELATIONS.len()],
}

impl LeftEntity {
    pub fn is(&self, t: Target) -> bool {
        self.target == t
    }
    /// What `execute on <relation>` finds.
    pub fn related(&self, relation: &str) -> Vec<Target> {
        KEPT_RELATIONS
            .iter()
            .position(|kept| *kept == relation)
            .map_or_else(Vec::new, |i| self.related[i].clone())
    }
    fn set(&mut self, key: &str, value: Tag) {
        if let Tag::Compound(c) = &mut self.nbt {
            c.insert(key.into(), value);
        }
    }
    /// `Entity.load` of a `/data` write, which keeps the UUID.
    pub fn load(&mut self, tag: Tag) {
        let uuid = self.nbt.get("UUID").cloned();
        let named = self.nbt.get("CustomName").is_some();
        self.nbt = tag;
        if let Some(uuid) = uuid {
            self.set("UUID", uuid);
        }
        if let Some(at) = entity_nbt::position(&self.nbt) {
            self.move_to([at.x, at.y, at.z]);
        }
        self.rotation = entity_nbt::rotation(&self.nbt);
        let name = self.nbt.get("CustomName");
        if name.is_some() || named {
            self.name = match name {
                Some(name) => scoreboard::comp_text(&scoreboard::tag_to_json(name)),
                None => Text::translate(&format!("entity.{}", self.kind.replace(':', ".")), &[]),
            };
            self.plain_name = self.name.plain();
        }
    }
    fn move_to(&mut self, to: [f64; 3]) {
        let [x, y, z] = std::array::from_fn(|i| to[i] - self.position[i]);
        self.bounds = self.bounds.map(|b| b.move_by(Vec3::new(x, y, z)));
        self.position = to;
        self.view.position = to;
    }
    /// `Entity.forceSetRotation`, an axis that is not a number left alone.
    pub fn turn(&mut self, yaw: f32, pitch: Option<f32>) {
        if yaw.is_finite() {
            self.rotation[0] = yaw;
        }
        if let Some(pitch) = pitch {
            self.rotation[1] = pitch;
        }
        let rotation = self.rotation.map(|v| Tag::Float(v.to_bits()));
        self.set("Rotation", Tag::List(rotation.to_vec()));
    }
}

impl Game<'_> {
    /// The entity `t` named before a running command sent it to another level.
    pub(in crate::game) fn left_entity(&self, t: Target) -> Option<&LeftEntity> {
        self.left_entities.iter().find(|left| left.is(t))
    }
    pub(in crate::game) fn left_entity_mut(&mut self, t: Target) -> Option<&mut LeftEntity> {
        self.left_entities.iter_mut().find(|left| left.is(t))
    }
    /// The entities `ids` of the level in place, which are about to leave it, for the command
    /// sources that name them. They go to `left_entities` once they left: from then on that list
    /// answers for them.
    pub(in crate::game) fn leaving_entities(&mut self, ids: &[u32]) -> Vec<LeftEntity> {
        if self.exec.source_frames == 0 {
            return Vec::new();
        }
        ids.iter()
            .filter_map(|&id| {
                // A general entity keeps its id in the other level.
                let t = self.level_entity(id as i32)?;
                (!matches!(t, Target::General(_))).then(|| self.leaving_entity(t))?
            })
            .collect()
    }
    /// `t` once `Entity.removeAfterChangingDimensions` took its riders, and a mob's lead and items.
    fn leaving_entity(&mut self, t: Target) -> Option<LeftEntity> {
        let position = self.target_position(t)?;
        let mut nbt = self.command_target_nbt(t)?;
        let mut view = match t {
            Target::Mob(id) => self.left_mob_view(id)?,
            _ => self.entity_view_asking(t, Default::default()),
        };
        // `command_target_nbt` is the whole compound: a reader asks for it when it needs it.
        view.nbt = None;
        if let Tag::Compound(c) = &mut nbt {
            c.remove(&"Passengers".into());
            if matches!(t, Target::Mob(_)) {
                c.remove(&"equipment".into());
            }
            // `Leashable.dropLeash` keeps a holder that is not found yet.
            let tied = match t {
                Target::Mob(id) => self.mob_by_id(id).is_some_and(|m| m.extra.leash.is_some()),
                Target::Boat(id) => self.boats.iter().any(|b| b.id == id && b.leash.is_some()),
                _ => false,
            };
            if tied {
                c.remove(&"leash".into());
            }
        }
        Some(LeftEntity {
            target: t,
            level: self.dim,
            holder: self.holder_name(t),
            kind: self.target_type_cow(t),
            name: self.target_name(t),
            plain_name: self.target_plain_name(t),
            position,
            rotation: self.target_rotation(t),
            eye_height: self.target_eye_height(t),
            bounds: self.selector_target_bounds(t),
            related: KEPT_RELATIONS.map(|relation| self.related(relation, t)),
            root_owner: match t {
                Target::Mob(id) => self.mob_by_id(id).and_then(|m| self.tame_root_owner(m)),
                _ => None,
            },
            view,
            nbt,
        })
    }
    /// [`Self::entity_view_asking`] for an entity that left, with the scores and the team that the
    /// scoreboard has for it now.
    pub(in crate::game) fn left_entity_view(&self, left: &LeftEntity) -> EntityView {
        let mut view = left.view.clone();
        if let Some(holder) = &left.holder {
            self.refresh_board_view(&mut view, holder);
            view.team = self.left_team(left).map(|t| t.name.clone());
        }
        view
    }
    /// The end of `TeleportCommand.performTeleport`, which works on the entity that stayed behind.
    pub(super) fn left_entity_lands(&mut self, t: Target) {
        self.clicked_mob_lands(t);
        let Some(left) = self.left_entity_mut(t) else {
            return;
        };
        if left.view.fall_flying {
            return;
        }
        left.view.on_ground = true;
        if let Some(movement) = &mut left.view.movement {
            movement.per_tick[1] = 0.0;
        }
        left.set("OnGround", Tag::Byte(1));
        let [x, _, z] = {
            let motion = entity_nbt::motion(&left.nbt);
            [motion.x, motion.y, motion.z]
        };
        let motion = [x, 0.0, z].map(|v| Tag::Double(v.to_bits()));
        left.set("Motion", Tag::List(motion.to_vec()));
    }
    /// Starts an `execute` chain or a function, whose sources can name an entity that leaves while
    /// it runs. What it returns goes to [`Self::release_sources`].
    pub(in crate::game) fn hold_sources(&mut self) -> usize {
        self.exec.source_frames += 1;
        self.left_entities.len()
    }
    /// Ends it: after the outermost one, no source names an entity that left since.
    pub(in crate::game) fn release_sources(&mut self, held: usize) {
        self.exec.source_frames -= 1;
        if self.exec.source_frames == 0 {
            self.left_entities.truncate(held);
        }
    }
}
