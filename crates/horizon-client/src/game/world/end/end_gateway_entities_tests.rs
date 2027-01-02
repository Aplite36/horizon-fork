//! End gateways for the kinds beside items, mobs, boats and minecarts. How each
//! kind goes through is compared with vanilla in `tools/test_portal_entities_parity.py`;
//! these tests cover what its loaded, still scene cannot.

use crate::game::game_tests::tests::server_game;
use crate::game::{Dim, Game};
use horizon_client::chunk::Chunk;
use horizon_client::containers::{BlockEntity, EndGateway};
use horizon_client::join_seq::JoinSeq;
use horizon_client::projectiles::{Projectile, ProjectileKind};
use horizon_core::geometry::Vec3;
use horizon_core::position::BlockPos;
use std::sync::Arc;

const GATEWAY: [i32; 3] = [40, 64, 8];
const EXIT: [i32; 3] = [80, 64, 8];
const AT_EXIT: Vec3 = Vec3::new(80.5, 64.0, 8.5);

/// The End with a gateway at [`GATEWAY`] that leads to [`EXIT`].
fn end_with_gateway(resources: &mut Option<Arc<crate::game::Resources>>) -> Game<'_> {
    let mut game = server_game(resources);
    game.dim = Dim::End;
    game.reset_entity_residency();
    game.settings.simulation_distance = 4;
    game.settings.render_distance = 12;
    game.player = Some(
        horizon_client::motion::PlayerMotion::new(game.motion, Vec3::new(8.5, 65.0, 8.5)).unwrap(),
    );
    for x in [2, 5] {
        game.world
            .chunks
            .insert((x, 0), Arc::new(Chunk::empty(x, 0)));
        game.load_ticking_neighbourhood(x, 0);
    }
    let [x, y, z] = GATEWAY;
    let registry = &game.pack.assets.registry;
    let gateway = registry.default_state("minecraft:end_gateway").unwrap();
    game.world.set(x, y, z, gateway).unwrap();
    game.world.block_entities.insert(
        (x, y, z),
        BlockEntity::EndGateway(EndGateway {
            age: 300,
            exit_portal: Some(EXIT),
            exact_teleport: true,
        }),
    );
    game.update_chunk_tickets();
    game
}

/// Vanilla loads the exit's chunk on the spot. Here the TNT waits for it, and
/// must not burn its fuse down at the gateway meanwhile.
#[test]
#[ignore = "daily"]
fn primed_tnt_keeps_its_fuse_while_its_exit_loads() {
    let mut resources = None;
    let mut game = end_with_gateway(&mut resources);
    let exit_chunk = (EXIT[0] >> 4, EXIT[2] >> 4);
    let loaded = game.world.chunks.remove(&exit_chunk).unwrap();
    let [x, y, z] = GATEWAY;
    game.add_primed_tnt(BlockPos::new(x, y, z), 0.0, 3, None, None);
    let id = game.next_entity;
    game.find_end_gateway_portals();
    game.handle_vehicle_portals();
    let tick = |game: &mut Game<'_>| {
        game.begin_ordered_ticks();
        game.ordered.announced = JoinSeq::MAX;
        game.finish_ordered_ticks().unwrap();
    };
    for _ in 0..5 {
        tick(&mut game);
    }
    let tnt = game.tnts.iter().find(|t| t.id == id).expect("it blew up");
    assert_eq!(tnt.fuse, 3);

    game.world.chunks.insert(exit_chunk, loaded);
    game.resolve_end_gateway_arrivals().unwrap();
    let tnt = game.tnts.iter().find(|t| t.id == id).unwrap();
    assert_eq!((tnt.position, tnt.fuse), (AT_EXIT, 3));
    game.update_chunk_tickets();
    tick(&mut game);
    assert_eq!(game.tnts.iter().find(|t| t.id == id).unwrap().fuse, 2);
}

/// `Entity.canUsePortal`: a passenger goes only with its vehicle.
/// `ThrowableProjectile.canUsePortal` is always true.
#[test]
#[ignore = "daily"]
fn a_riding_arrow_stays_out_of_the_gateway_and_a_riding_snowball_goes_in() {
    let arrow = ProjectileKind::Arrow {
        base_damage: 2.0,
        critical: false,
        effect: None,
    };
    for (kind, travels) in [(arrow, false), (ProjectileKind::Snowball, true)] {
        let mut resources = None;
        let mut game = end_with_gateway(&mut resources);
        game.add_orb([44.5, 64.0, 8.5], 1);
        let vehicle = game.orbs.last().unwrap().id;
        let at = Vec3::new(40.5, 64.3, 8.5);
        let rider = game.add_projectile(Projectile::new(kind, at, None));
        game.link_loaded_passenger(rider, vehicle);
        assert_eq!(game.passenger_vehicle(rider), Some(vehicle));
        game.find_end_gateway_portals();
        let shot = game.creatures.projectiles.iter().find(|p| p.id == rider);
        let expected = if travels { AT_EXIT } else { at };
        assert_eq!(shot.unwrap().position, expected);
        assert_eq!(game.passenger_vehicle(rider).is_none(), travels);
    }
}

/// `ThrowableProjectile.tick` goes through the gateway before it hits what lies
/// behind it, so a potion still breaks there, but from the gateway's exit.
#[test]
#[ignore = "daily"]
fn a_shot_that_hits_behind_the_gateway_uses_up_the_gateway() {
    let mut resources = None;
    let mut game = end_with_gateway(&mut resources);
    let registry = &game.pack.assets.registry;
    let stone = registry.default_state("minecraft:end_stone").unwrap();
    game.world.set(41, 64, 8, stone).unwrap();
    let mut shot = Projectile::new(ProjectileKind::Snowball, Vec3::new(39.5, 64.4, 8.5), None);
    shot.velocity = Vec3::new(3.0, 0.0, 0.0);
    game.add_projectile(shot);
    game.tick_projectiles_now().unwrap();
    assert!(game.creatures.projectiles.is_empty(), "it broke");
    assert!(!game.gateway_available(GATEWAY), "it went through first");
}
