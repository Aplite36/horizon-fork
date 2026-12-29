//! An armor stand's `LivingEntity` answers to the block under it: its attributes, the bounce and
//! the block speed factor.
use super::{
    ArmorStand,
    body_blocks::{BodyOnBlocks, BounceRules},
};
use crate::{blocks::BlockFacts, entity_rules::EntityRules, world::World};
use horizon_world::{
    movement_properties::BoundMovementProperties, native_load_context::LoopContext,
};

impl ArmorStand {
    /// `LivingEntity.getAttributeValue`, `default` while no map holds the attribute.
    pub(super) fn attribute_or(&self, name: &str, default: f64) -> f64 {
        self.live
            .built()
            .and_then(|map| {
                map.value_of(name, horizon_world::attribute_map::ValueKind::Computed)
                    .ok()
            })
            .unwrap_or(default)
    }

    pub(super) fn on_blocks<'a>(
        &self,
        world: &'a World,
        facts: &'a BlockFacts,
        blocks: &'a BoundMovementProperties,
    ) -> BodyOnBlocks<'a> {
        BodyOnBlocks {
            world,
            facts,
            blocks,
            position: self.position,
            support: self.support.supporting_block,
        }
    }

    /// `LivingEntity`'s `getEffectiveGravity`, `getAirDrag` and `getEntityBounciness`.
    pub(super) fn bounce_rules(&self) -> BounceRules {
        let slow = self.velocity.y <= 0.0
            && self
                .effects
                .iter()
                .any(|e| e.id == "minecraft:slow_falling");
        let gravity = self.get_gravity();
        let modifier = self.attribute_or("minecraft:air_drag_modifier", 1.0) as f32;
        BounceRules {
            gravity: if slow { gravity.min(0.01) } else { gravity },
            air_drag: (1.0 - (1.0 - 0.98_f32) * modifier).clamp(0.0, 1.0),
            bounciness: self.attribute_or("minecraft:bounciness", 0.0),
            living: true,
        }
    }

    /// `LivingEntity.getBlockSpeedFactor`: the block's, moved toward 1 by `movement_efficiency`.
    pub(super) fn block_speed_factor(
        &self,
        world: &World,
        blocks: &BoundMovementProperties,
        context: &LoopContext,
    ) -> f32 {
        // Its `movement_efficiency` of 1.0, which no attribute map of a stand holds yet.
        if self.soul_speed {
            return 1.0;
        }
        let factor = crate::motion::block_speed_factor_at(
            world,
            blocks,
            context,
            self.position,
            self.support.supporting_block,
        );
        let efficiency = self.attribute_or("minecraft:movement_efficiency", 0.0) as f32;
        factor + efficiency * (1.0 - factor)
    }

    /// `SlimeBlock.stepOn` from the stand's `Entity.applyEffectsFromBlocks`, after its travel.
    pub fn slime_step_on(
        &mut self,
        world: &World,
        facts: &BlockFacts,
        blocks: &BoundMovementProperties,
    ) {
        self.velocity = self
            .on_blocks(world, facts, blocks)
            .slime_step(self.on_ground, self.velocity);
    }
}
