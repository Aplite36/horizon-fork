//! What the blocks a client's own copy of a bobber moves through do to it
//! (`FishingHook.tick`'s `move` and `applyEffectsFromBlocks`).
use super::*;
use horizon_gameplay::fishing::HookMotion;

/// Where a bobber flying from `from` with `velocity` is after `ticks` ticks on a client, in a
/// level whose block 2 64 2 is `block`.
fn flown(block: &str, from: Vec3, velocity: Vec3, ticks: usize) -> Vec3 {
    let mut motion = HookMotion {
        position: from,
        velocity,
        ..Default::default()
    };
    crate::game::native_entity_refs::tests::with_client_game(|game| {
        game.world
            .chunks
            .insert((0, 0), Arc::new(Chunk::empty(0, 0)));
        let state = game.pack.assets.registry.default_state(block).unwrap();
        game.world.set(2, 64, 2, state).unwrap();
        let mut random = EntityRandom::own(LegacyRandom::new(0));
        for _ in 0..ticks {
            gp::client_hook_step(game, 1, None, &mut motion, State::Flying, &mut random);
        }
    });
    motion.position
}

#[test]
#[ignore = "daily"]
fn a_clients_bobber_hangs_in_a_cobweb() {
    let at = flown(
        "minecraft:cobweb",
        Vec3::new(2.3, 64.7, 2.5),
        Vec3::new(0.2, -0.2, 0.0),
        3,
    );
    // The first move is free: 0.2 and -0.23. The second goes at a quarter of 0.184 across and a
    // twentieth of -0.2416 down, and leaves no speed but the third's gravity, -0.03.
    assert!((at.x - 2.546).abs() < 1.0e-6, "{at:?}");
    assert!((at.y - 64.456_42).abs() < 1.0e-6, "{at:?}");
}
