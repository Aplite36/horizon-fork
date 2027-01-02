//! `/data get` of a riding server player: `ServerPlayer.startRiding` and `ServerPlayer.saveParentVehicle`.
use super::*;
use horizon_client::mobs::Mob;
use horizon_core::geometry::Vec3;

fn root_vehicle(game: &mut Game<'_>, conn: u32) -> Option<Tag> {
    let tag = game.command_target_nbt(Target::Guest(conn)).unwrap();
    tag.get("RootVehicle").cloned()
}

fn ride(game: &mut Game<'_>, conn: u32, command: &str) {
    let done = game.for_player(Target::Guest(conn), |g| {
        g.run_command(&format!("ride @s {command}"))
    });
    assert_eq!(done, Some(true), "{conn} {command}");
}

#[test]
#[ignore = "daily"]
fn a_riding_players_data_has_the_seat_and_the_vehicle_only_they_ride() {
    crate::game::native_guest_turn_tests::with_guests(|game| {
        let pig = game.res.mob_types().get("minecraft:pig").unwrap().clone();
        game.mobs
            .push(Mob::new(42, pig, Vec3::new(8.0, 64.0, 5.0), 0.0));
        let mount = "mount @e[type=pig,limit=1]";

        // Both read in the turn that mounts, before the guest's record has the vehicle.
        let (position, vehicle) = game
            .for_player(Target::Guest(12), |g| {
                assert!(g.run_command(&format!("ride @s {mount}")));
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
        ride(game, 13, mount);
        assert_eq!(root_vehicle(game, 12), None);
        assert_eq!(root_vehicle(game, 13), None);
        ride(game, 13, "dismount");
        assert_eq!(root_vehicle(game, 13), None);
        assert_eq!(root_vehicle(game, 12), Some(vehicle));

        // Reading it leaves nothing behind that a later save would bring back.
        ride(game, 12, "dismount");
        assert_eq!(root_vehicle(game, 12), None);
        let guest = game.lan.as_ref().unwrap().hub.guest(12).unwrap();
        let kept = guest.saved.as_ref().and_then(|tag| tag.get("RootVehicle"));
        assert_eq!(kept, None);
        assert_eq!(game.level.root_vehicle, None);
    });
}
