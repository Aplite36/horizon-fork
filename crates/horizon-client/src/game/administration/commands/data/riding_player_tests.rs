//! `/data get` of a riding server player: `ServerPlayer.startRiding` and `ServerPlayer.saveParentVehicle`.
use super::*;
use horizon_client::mobs::Mob;
use horizon_core::geometry::Vec3;

fn root_vehicle(game: &mut Game<'_>, conn: u32) -> Option<Tag> {
    let tag = game.command_target_nbt(Target::Guest(conn)).unwrap();
    tag.get("RootVehicle").cloned()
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
        let guest = game.lan.as_ref().unwrap().hub.guest(12).unwrap();
        let kept = guest.saved.as_ref().and_then(|tag| tag.get("RootVehicle"));
        assert_eq!(kept, None);
        assert_eq!(game.level.root_vehicle, None);
    });
}
