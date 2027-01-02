//! What the blocks a client's own copy of a bobber moves through do to it
//! (`FishingHook.tick`'s `move` and `applyEffectsFromBlocks`).
use super::*;
use horizon_gameplay::fishing::HookMotion;
use horizon_world::chunk::BlockState;

/// How a bobber flying from `from` with `velocity` moves after `ticks` ticks on a client, in a
/// level whose block 2 64 2 is `block` with these properties.
fn flown(
    block: &str,
    properties: &[(&str, &str)],
    from: Vec3,
    velocity: Vec3,
    ticks: usize,
) -> HookMotion {
    let mut motion = HookMotion {
        position: from,
        velocity,
        ..Default::default()
    };
    crate::game::native_entity_refs::tests::with_client_game(|game| {
        game.world
            .chunks
            .insert((0, 0), Arc::new(Chunk::empty(0, 0)));
        let state = BlockState {
            name: block.into(),
            properties: properties
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        };
        let state = game.pack.assets.registry.resolve(&state).unwrap();
        game.world.set(2, 64, 2, state).unwrap();
        let mut random = EntityRandom::own(LegacyRandom::new(0));
        let mut state = State::Flying;
        for _ in 0..ticks {
            state = gp::client_hook_step(game, 1, None, &mut motion, state, &mut random);
        }
    });
    motion
}

#[test]
#[ignore = "daily"]
fn a_clients_bobber_hangs_in_a_cobweb() {
    let at = flown(
        "minecraft:cobweb",
        &[],
        Vec3::new(2.3, 64.7, 2.5),
        Vec3::new(0.2, -0.2, 0.0),
        3,
    )
    .position;
    // The first move is free: 0.2 and -0.23. The second goes at a quarter of 0.184 across and a
    // twentieth of -0.2416 down, and leaves no speed but the third's gravity, -0.03.
    assert!((at.x - 2.546).abs() < 1.0e-6, "{at:?}");
    assert!((at.y - 64.456_42).abs() < 1.0e-6, "{at:?}");
}

#[test]
#[ignore = "daily"]
fn a_clients_bobber_is_pushed_by_a_bubble_column() {
    // The first tick only meets the water. The second moves and then meets the bubbles.
    let speed = |block, properties: &[(&str, &str)]| {
        let from = Vec3::new(2.5, 64.5, 2.5);
        flown(block, properties, from, Vec3::ZERO, 2).velocity.y
    };
    let still = speed("minecraft:water", &[]);
    let up = speed("minecraft:bubble_column", &[("drag", "false")]);
    let down = speed("minecraft:bubble_column", &[("drag", "true")]);
    // Below air, `Projectile.onAboveBubbleColumn` adds 0.1 or -0.03, and the tick keeps 0.92.
    assert!((up - still - 0.092).abs() < 1.0e-6, "{up} {still}");
    assert!((down - still + 0.0276).abs() < 1.0e-6, "{down} {still}");
}

/// A mod that cancels every move.
struct CancelAll;

#[mod_api::__subscriptions]
impl mod_api::Hooks for CancelAll {
    fn entity_move(
        &self,
        _: &dyn mod_api::LoopContext,
        _: &mut mod_api::EntityMoveEvent<'_>,
    ) -> mod_api::Flow {
        mod_api::Flow::Cancel
    }
}

#[test]
#[ignore = "daily"]
fn a_cancelled_move_keeps_a_held_bobbers_speed() {
    let mods = vec![mod_api::ModEntry::new("still", Box::new(CancelAll))].into();
    let held = HookMotion {
        position: Vec3::new(2.5, 64.5, 2.5),
        velocity: Vec3::new(0.1, 0.0, 0.0),
        stuck: Vec3::new(0.25, 0.05, 0.25),
        ..Default::default()
    };
    let mut motion = held;
    mod_platform::testing::with_mods(mods, || {
        crate::game::native_entity_refs::tests::with_game(|game| {
            game.native_level_opened(crate::game::Dim::Overworld);
            game.build_registries();
            let _world = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
            gp::move_hook(game, 1, false, &mut motion);
        });
    });
    assert_eq!((motion.position, motion.stuck), (held.position, held.stuck));
    assert!((motion.velocity.x - 0.092).abs() < 1.0e-9, "{motion:?}");
}
