//! Rocket impacts dispatch only after the vanilla deflection decision.
use super::super::creatures::ProjectileHitter;
use super::*;
use horizon_client::arrows::{BlockReaction, burning_reaction};
use horizon_client::command::args::GameMode;

/// What a block's reaction reads of the rocket that struck it.
pub(super) struct RocketShot {
    hitter: ProjectileHitter,
    can_break: Option<horizon_core::nbt::Tag>,
    burning: bool,
}
impl RocketShot {
    pub(super) fn of(r: &Rocket) -> Self {
        Self {
            hitter: ProjectileHitter {
                id: r.id,
                owner: r.owner,
                guest: r.guest,
                owner_uuid: r.owner_uuid,
                arrow: false,
                kind: "minecraft:firework_rocket",
                position: r.position,
            },
            can_break: r.can_break.clone(),
            burning: r.fire_ticks > 0,
        }
    }
}

impl Game<'_> {
    /// Let listeners inspect and remove the live rocket, preserving its identity
    /// across the temporary tick extraction. Refuse a stale hit after writes.
    pub(super) fn rocket_impact(
        &mut self,
        index: usize,
        r: Rocket,
        hit: ProjectileHit,
        hears: bool,
    ) -> Option<(Rocket, bool)> {
        if !hears || matches!(hit, ProjectileHit::None) {
            return Some((r, false));
        }
        let (id, position, velocity) = (r.id, r.position, r.velocity);
        let owner = self.rocket_owner(&r);
        let target = self.native_impact_target(hit);
        let mut canceled = false;
        let r = self.with_rocket_listed(index, r, |g| {
            canceled =
                g.native_separate_projectile_impact(id, "minecraft:firework_rocket", owner, hit);
        })?;
        let changed = r.position != position
            || r.velocity != velocity
            || target != self.native_impact_target(hit);
        Some((r, canceled || changed))
    }
    /// Run `f` with the ticking rocket back in its list, for whoever looks it
    /// up; none when `f` removed it.
    pub(super) fn with_rocket_listed(
        &mut self,
        index: usize,
        r: Rocket,
        f: impl FnOnce(&mut Self),
    ) -> Option<Rocket> {
        let (id, join) = (r.id, r.join);
        self.rockets.put_back(index, r);
        f(self);
        let r = self.rockets.extract(join)?;
        if self
            .persist
            .removals
            .contains(&super::super::commands::Target::Rocket(id))
        {
            self.rockets.retire_extracted(id, join);
            return None;
        }
        Some(r)
    }
    /// `Projectile.onHitBlock`: `BlockState.onProjectileHit` of the block a
    /// rocket flew into, as its shooter; then `Projectile.onHit`'s landing.
    /// `nbt` saves the rocket.
    pub(super) fn rocket_block_reaction(
        &mut self,
        shot: &RocketShot,
        nbt: &dyn Fn(&mut Self) -> Option<horizon_core::nbt::Tag>,
        pos: [i32; 3],
        at: Vec3,
        face: [i32; 3],
    ) {
        let (owner, guest) = (shot.hitter.owner, shot.hitter.guest);
        let mut hitter = shot.hitter;
        hitter.guest = guest.filter(|_| owner == Some(Who::Player));
        let react = |g: &mut Self, hitter: &ProjectileHitter| {
            if let Err(error) = g.projectile_block_impact(hitter, pos, at, face) {
                log::error!("rocket block impact: {error}");
            }
            g.impact_breaks_block(hitter, shot.can_break.as_ref(), None, pos);
            // `TntBlock.prime` with no item: a player in adventure mode lights none.
            let state = g.world.block(pos[0], pos[1], pos[2]);
            let refused = g.shooter_mode(hitter) == GameMode::Adventure
                && matches!(
                    burning_reaction(g.pack.assets.registry, state),
                    Some(BlockReaction::PrimeTnt)
                );
            if shot.burning && !refused {
                g.burning_projectile_hit(hitter, pos);
            }
            g.target_block_hit(hitter, |g| nbt(g), pos, at, face);
        };
        let as_guest =
            (hitter.guest).and_then(|conn| self.as_guest_here(conn, |g| react(g, &hitter)));
        if as_guest.is_none() {
            if hitter.guest.is_some() {
                // They have left: it hits without a live owner (`guest_projectile_hit`).
                (hitter.owner, hitter.guest) = (None, None);
            }
            react(self, &hitter);
        }
        let center = pos.map(|v| f64::from(v) + 0.5);
        self.projectile_landed_by(shot.hitter.id, owner, guest, center);
    }
}

#[cfg(test)]
#[path = "impact_tests.rs"]
mod tests;
