//! `/data get` of a riding server player: `ServerPlayer.startRiding` and `ServerPlayer.saveParentVehicle`.
use super::*;
use horizon_client::mobs::Mob;
use horizon_core::geometry::Vec3;

fn root_vehicle(game: &mut Game<'_>, conn: u32) -> Option<Tag> {
    let tag = game.command_target_nbt(Target::Guest(conn)).unwrap();
    tag.get("RootVehicle").cloned()
}

fn kept_vehicle<'a>(game: &'a Game<'_>, conn: u32) -> Option<&'a Tag> {
    let guest = game.lan.as_ref().unwrap().hub.guest(conn).unwrap();
    guest.saved.as_ref().and_then(|tag| tag.get("RootVehicle"))
}

/// `RideCommand.mount` on the pig.
fn mount(game: &mut Game<'_>, conn: u32) {
    let done = game.for_player(Target::Guest(conn), |g| {
        g.ride_mount(Target::Player, Target::Mob(42)).is_ok()
    });
    assert_eq!(done, Some(true), "{conn}");
}

/// `RideCommand.dismount`.
fn dismount(game: &mut Game<'_>, conn: u32) {
    game.for_player(Target::Guest(conn), |g| g.stop_riding())
        .unwrap();
}

#[test]
#[ignore = "daily"]
fn a_riding_players_data_has_the_seat_and_the_vehicle_only_they_ride() {
    crate::game::native_guest_turn_tests::with_guests(|game| {
        game.world.chunks.insert(
            (0, 0),
            std::sync::Arc::new(horizon_client::chunk::Chunk::empty(0, 0)),
        );
        let pig = game.res.mob_types().get("minecraft:pig").unwrap().clone();
        game.mobs
            .push(Mob::new(42, pig, Vec3::new(8.0, 64.0, 5.0), 0.0));

        // Both read in the turn that mounts, before the guest's record has the vehicle.
        let (position, vehicle) = game
            .for_player(Target::Guest(12), |g| {
                assert!(g.ride_mount(Target::Player, Target::Mob(42)).is_ok());
                let tag = g.command_target_nbt(Target::Player).unwrap();
                (
                    entity_nbt::position(&tag).unwrap(),
                    tag.get("RootVehicle").cloned(),
                )
            })
            .unwrap();
        // That turn kept the ride out of the player's file, which a later save writes from.
        assert_eq!(kept_vehicle(game, 12), None);
        // EntityType.PIG is 0.9 high with its passengers at 0.86875, and a player's own attachment is at 0.6.
        let seat = 64.0 + (f64::from(0.86875_f32) - 0.6);
        assert_eq!(position, Vec3::new(8.0, seat, 5.0));
        let vehicle = vehicle.expect("the only player on the pig");
        let entity = vehicle.get("Entity").unwrap();
        assert_eq!(entity.get("id"), Some(&Tag::String("minecraft:pig".into())));
        assert_eq!(vehicle.get("Attach"), entity.get("UUID"));

        // `hasExactlyOnePlayerPassenger`: with a second player aboard neither has it.
        mount(game, 13);
        assert_eq!(root_vehicle(game, 12), None);
        assert_eq!(root_vehicle(game, 13), None);
        dismount(game, 13);
        assert_eq!(root_vehicle(game, 13), None);
        assert_eq!(root_vehicle(game, 12), Some(vehicle));

        // Reading it leaves nothing behind that a later save would bring back.
        dismount(game, 12);
        assert_eq!(root_vehicle(game, 12), None);
        assert_eq!(kept_vehicle(game, 12), None);
        assert_eq!(game.level.root_vehicle, None);
    });
}

/// `/execute as @a run ride @s mount <boat>` by the first player: the second one's turn runs inside theirs.
/// Vanilla 26.4.1 puts the second player at z 7.9 in a boat at z 8.5, and sends each a position packet with
/// `Relative.ROTATION` alone.
#[test]
#[ignore = "daily"]
fn players_boarding_a_boat_in_one_command_take_their_own_seats_and_keep_their_look() {
    use horizon_client::lan::{Out, PlayerSender};
    use horizon_protocol::packets::play::Clientbound as C;
    crate::game::native_guest_turn_tests::with_guests(|game| {
        game.world.chunks.insert(
            (0, 0),
            std::sync::Arc::new(horizon_client::chunk::Chunk::empty(0, 0)),
        );
        game.boats.push(crate::game::boats::Boat::new(
            42,
            "oak".into(),
            Vec3::new(8.5, 64.0, 8.5),
            0.0,
        ));
        let (tx, rx) = std::sync::mpsc::channel();
        (game.lan.as_mut().unwrap().hub)
            .update_guest(13, |g| {
                g.sender = PlayerSender::new(tx, Default::default());
                (g.yaw, g.pitch) = (50.0, -15.0);
            })
            .unwrap();
        game.for_player(Target::Guest(12), |g| {
            assert!(g.ride_mount(Target::Player, Target::Boat(42)).is_ok());
            let second = g.for_player(Target::Guest(13), |g| {
                g.ride_mount(Target::Player, Target::Boat(42)).is_ok()
            });
            assert_eq!(second, Some(true));
        })
        .unwrap();
        let z = |conn| {
            let guest = game.lan.as_ref().unwrap().hub.guest(conn).unwrap();
            guest.position[2]
        };
        // The first was alone in the boat when they sat down.
        assert_eq!(z(12), 8.5);
        assert!((z(13) - 7.9).abs() < 1e-6, "{}", z(13));
        // Off and on again in one turn is a new ride.
        game.for_player(Target::Guest(13), |g| {
            g.stop_riding();
            assert!(g.ride_mount(Target::Player, Target::Boat(42)).is_ok());
        })
        .unwrap();
        let sent: Vec<_> = (rx.try_iter())
            .flat_map(|out| match out {
                Out::Packet(body) => vec![body],
                Out::Packets(bodies) => bodies,
                Out::Disconnect(_) => panic!("disconnected"),
            })
            .filter_map(|body| {
                let mut r = horizon_protocol::buf::Reader::new(&body);
                match C::decode(r.varint().unwrap(), r.rest()).ok()? {
                    C::PlayerPosition(p) => Some((p.yaw, p.pitch, p.relatives)),
                    _ => None,
                }
            })
            .collect();
        // `Relative.ROTATION`: Y_ROT and X_ROT, and a zero delta.
        assert_eq!(sent, [(0.0, 0.0, 8 | 16); 2]);
    });
}
