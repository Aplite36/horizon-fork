//! #33110: `ServerPlayer.disconnect` gets a sleeper up before they are saved.

use crate::game::Game;
use crate::game::native_guest_turn_tests::with_guests;
use std::sync::Arc;

/// Guests 12 and 13 asleep, each in the head of a bed of their own, at x 5 and 9.
fn two_sleepers(game: &mut Game<'_>) {
    game.world
        .chunks
        .insert((0, 0), Arc::new(horizon_client::chunk::Chunk::empty(0, 0)));
    let registry = &game.pack.assets.registry;
    let mut head = registry
        .state(registry.default_state("minecraft:red_bed").unwrap())
        .unwrap()
        .clone();
    head.properties.insert("part".into(), "head".into());
    let head = registry.id(&head).unwrap();
    for (conn, x) in [(12, 5), (13, 9)] {
        game.world.set(x, 64, 5, head).unwrap();
        game.occupy_bed([x, 64, 5]);
        let hub = &mut game.lan.as_mut().unwrap().hub;
        hub.update_guest(conn, |g| {
            g.bed = Some([x, 64, 5]);
            g.sleeping = true;
            g.sleep_timer = 10;
            g.position = [f64::from(x) + 0.5, 64.6875, 5.5];
        })
        .unwrap();
    }
}

/// The bed a guest's save names, whether the bed at their x is occupied, and whether they lie in it.
fn sleep_of(game: &Game<'_>, conn: u32, x: i32) -> (Option<[i32; 3]>, bool, bool) {
    let guest = game.lan.as_ref().unwrap().hub.guest(conn).unwrap();
    let mut saved = horizon_client::save::Level::default();
    horizon_client::lan::playerdata::store(guest, &mut saved, None);
    let state = game.world.block(x, 64, 5);
    let occupied = game.pack.assets.registry.state(state).unwrap().properties["occupied"] == "true";
    let in_bed = saved.position == Some([f64::from(x) + 0.5, 64.6875, 5.5]);
    (saved.sleeping_pos, occupied, in_bed)
}

#[test]
#[ignore = "daily"]
fn a_guest_who_leaves_gets_up_and_the_others_sleep_on() {
    with_guests(|game| {
        two_sleepers(game);
        game.guest_disconnected(12);
        assert_eq!(sleep_of(game, 12, 5), (None, false, false));
        assert_eq!(sleep_of(game, 13, 9), (Some([9, 64, 5]), true, true));
    });
}

/// `PlayerList.removeAllForShutdown` disconnects every player a dedicated server holds.
/// `IntegratedServer.halt` has taken the LAN guests off without `ServerPlayer.disconnect`
/// by then, so only the owner gets up.
#[test]
#[ignore = "daily"]
fn a_server_stop_gets_up_the_players_it_disconnects() {
    for owner in [None, Some(12)] {
        with_guests(|game| {
            two_sleepers(game);
            game.lan.as_mut().unwrap().owner =
                owner.map(|uuid| crate::game::lan::Owner { uuid, saved: None });
            game.save_leaving_guests();
            assert_eq!(sleep_of(game, 12, 5), (None, false, false));
            let guest = if owner.is_some() {
                (Some([9, 64, 5]), true, true)
            } else {
                (None, false, false)
            };
            assert_eq!(sleep_of(game, 13, 9), guest);
        });
    }
}
