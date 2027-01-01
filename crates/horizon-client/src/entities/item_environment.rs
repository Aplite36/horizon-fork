use super::*;

/// What one step of `InsideBlockEffectApplier.StepBasedCollector` holds for an item, applied in
/// `InsideBlockEffectType` order: fire, lava, then water.
#[derive(Default)]
struct StepEffects {
    /// The `fireDamage` of each fire block.
    flames: Vec<f32>,
    lava: usize,
    water: bool,
}

impl ItemEntity {
    /// `Entity.applyEffectsFromBlocks` after the move: lava, fire, cactus and water
    /// reach the item along the whole way from `previous` to `position`, then rain
    /// (`in_rain`, `Entity.isInRain`) puts it out. Each hit posts `entity_damage` at the
    /// item's position, and the hit that destroys it ends the pass. The burning of
    /// `Entity.baseTick` is [`ItemEntity::burning_tick`]'s.
    pub fn environment_tick(
        &mut self,
        mut world: &World,
        facts: &BlockFacts,
        can_be_hurt_by: &dyn Fn(&ItemStack, &str) -> bool,
        in_rain: bool,
    ) -> ItemEnvironmentTick {
        self.environment_tick_inner(&mut world, facts, can_be_hurt_by, in_rain, None, |_, _| {
            false
        })
    }
    /// As `environment_tick`, allowing the caller to decide each actual damage attempt.
    /// `original`: the move the item asked for, whose axis order the walk follows.
    pub fn environment_tick_with_hook(
        &mut self,
        mut world: &mut World,
        facts: &BlockFacts,
        can_be_hurt_by: &dyn Fn(&ItemStack, &str) -> bool,
        in_rain: bool,
        original: Option<Vec3>,
        mut invulnerable: impl FnMut(&mut World, &str) -> bool,
    ) -> ItemEnvironmentTick {
        self.environment_tick_inner(
            &mut world,
            facts,
            can_be_hurt_by,
            in_rain,
            original,
            |world, damage| invulnerable(world, damage),
        )
    }
    fn environment_tick_inner<W: std::ops::Deref<Target = World>>(
        &mut self,
        world: &mut W,
        facts: &BlockFacts,
        can_be_hurt_by: &dyn Fn(&ItemStack, &str) -> bool,
        in_rain: bool,
        original: Option<Vec3>,
        mut invulnerable: impl FnMut(&mut W, &str) -> bool,
    ) -> ItemEnvironmentTick {
        use horizon_items::blocks::contact::{AIR, CACTUS, FIRE, LAVA, LAVA_CAULDRON, SOUL_FIRE};
        let fire_immune = !can_be_hurt_by(&self.stack, "minecraft:in_fire");
        let mut hits = ItemHits::default();
        if fire_immune {
            self.fire_ticks = 0;
        }
        // `Entity.applyEffectsFromBlocks` snapshots `isOnFire` before the block
        // contacts, which may ignite the item this tick, then puts it out in
        // water or rain; the hiss compares the two.
        let was_on_fire = self.fire_ticks > 0;
        let mut lava_hurt = false;
        let (from, to, target) = (self.previous, self.position, self.bounds());
        let bounds_at = move |p: Vec3| target.move_by(p.subtract(to));
        // Water only matters to an item that burns already or catches fire on the way.
        let near = crate::block_contact::contacts_moving(world, facts, bounds_at(from), target);
        let harmful = near & (FIRE | SOUL_FIRE | CACTUS | LAVA | LAVA_CAULDRON) != 0;
        let mut steps: Vec<StepEffects> = Vec::new();
        if harmful || was_on_fire {
            let (mut last_step, mut advanced) = (-1, true);
            crate::falling_block::inside_blocks_by_step(
                bounds_at,
                from,
                to,
                original,
                |at, _, start, end, step| {
                    let state = world.block(at.x, at.y, at.z);
                    let contact = facts.contact(state);
                    if self.destroyed || contact & AIR != 0 {
                        return false;
                    }
                    let travel = end.subtract(start);
                    if contact & LAVA_CAULDRON != 0
                        && !touches_lava_cauldron(at, bounds_at(start), travel)
                    {
                        return false;
                    }
                    if step != last_step {
                        (last_step, advanced) = (step, true);
                    }
                    // CactusBlock.entityInside: `entity.hurt(cactus, 1.0)` at once, before the
                    // queued effects, unless `canBeHurtBy` skips it.
                    if contact & CACTUS != 0
                        && can_be_hurt_by(&self.stack, "minecraft:cactus")
                        && !invulnerable(world, "minecraft:cactus")
                    {
                        hits.hit(self, 1);
                    }
                    let flame = match contact & (FIRE | SOUL_FIRE) {
                        0 => None,
                        SOUL_FIRE => Some(2.0),
                        _ => Some(1.0),
                    };
                    let fluid = facts.get(state).fluid;
                    let in_fluid = matches!(fluid, Fluid::Water | Fluid::Lava)
                        && crate::block_contact::fluid_box_at(world, facts, at)
                            .is_some_and(|b| bounds_at(start).collided_along_vector(travel, &[b]));
                    let lava = contact & LAVA_CAULDRON != 0 || in_fluid && fluid == Fluid::Lava;
                    let water = in_fluid && fluid == Fluid::Water;
                    if fire_immune || flame.is_none() && !lava && !water {
                        return true;
                    }
                    if std::mem::take(&mut advanced) {
                        steps.push(StepEffects::default());
                    }
                    if let Some(effects) = steps.last_mut() {
                        effects.flames.extend(flame);
                        effects.lava += usize::from(lava);
                        effects.water |= water;
                    }
                    true
                },
            );
        }
        // `StepBasedCollector.applyAndClear`: the first lethal hit ends the pass.
        for step in steps {
            if !step.flames.is_empty() && !self.destroyed {
                self.fire_ticks = self.fire_ticks.max(160);
            }
            for damage in step.flames {
                if !self.destroyed
                    && can_be_hurt_by(&self.stack, "minecraft:in_fire")
                    && !invulnerable(world, "minecraft:in_fire")
                {
                    hits.hit(self, damage as i32);
                }
            }
            if step.lava > 0 && !self.destroyed {
                self.fire_ticks = self.fire_ticks.max(300);
            }
            // The ignition is queued once a step, each block's lavaHurt on its own.
            for _ in 0..step.lava {
                if !self.destroyed
                    && can_be_hurt_by(&self.stack, "minecraft:lava")
                    && !invulnerable(world, "minecraft:lava")
                {
                    hits.hit(self, 4);
                    lava_hurt = true;
                }
            }
            if step.water && !self.destroyed {
                // Entity.clearFire.
                self.fire_ticks = self.fire_ticks.min(0);
            }
        }
        let extinguished = self.extinguish_if_wet(in_rain, was_on_fire);
        ItemEnvironmentTick {
            alive: !self.destroyed,
            lava_hurt,
            extinguished,
            spilled: hits.spilled,
            damage_events: hits.events,
        }
    }
}
