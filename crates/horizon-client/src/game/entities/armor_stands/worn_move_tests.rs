//! What an armor stand wears counts for its move of the same tick, on soul sand.
use super::*;
use crate::game::native_entity_refs::tests::with_game;
use horizon_client::{chunk::Chunk, items::ItemStack};
use mod_api::{
    EntityTickListenedEvent, EntityTickPreEvent, EquipmentSlot, Flow, Hooks, ModEntry, ServerHost,
};

const FEET: usize = horizon_items::equipment::FEET;
const HEAD: usize = horizon_items::equipment::HEAD;

fn on_soul_sand(game: &mut Game<'_>) {
    game.build_registries();
    let empty = Arc::new(Chunk::empty(0, 0));
    game.world.chunks.insert((0, 0), empty);
    let sand = game
        .pack
        .assets
        .registry
        .default_state("minecraft:soul_sand");
    for x in 0..16 {
        game.world.set(x, 63, 8, sand.unwrap()).unwrap();
    }
    let mut stand = ArmorStand::new(42, Vec3::new(4.5, 63.875, 8.5), 0.0);
    stand.on_ground = true;
    game.armor_stands.push(stand);
}

/// The speed that the stand keeps of 0.4 in one tick.
fn kept(game: &mut Game<'_>) -> f64 {
    // Gravity keeps it on the ground, as in a tick that follows another.
    game.armor_stands[0].velocity = Vec3::new(0.4, -0.0784, 0.0);
    game.tick_armor_stands().unwrap();
    assert!(game.armor_stands[0].on_ground);
    game.armor_stands[0].velocity.x
}

/// `LivingEntity.tick` runs `detectEquipmentUpdates` before `aiStep`: boots that a mod puts on
/// before the tick already undo the slowing of soul sand (0.4) in it.
#[test]
#[ignore = "daily"]
fn boots_from_a_pre_hook_count_for_the_move_of_that_tick() {
    struct Boots;
    #[mod_api::__subscriptions]
    impl Hooks for Boots {
        fn entity_tick_listened(
            &self,
            _: &mut dyn ServerHost,
            event: &mut EntityTickListenedEvent,
        ) {
            event.listened = true;
        }
        fn entity_tick_pre(
            &self,
            host: &mut dyn ServerHost,
            event: &mut EntityTickPreEvent<'_>,
        ) -> Flow {
            let mut boots = ItemStack::new("minecraft:diamond_boots", 1);
            let modifiers = horizon_core::nbt::parse_snbt_fully(
                r#"[{type:"minecraft:movement_efficiency",id:"horizon:boots",amount:1.0d,operation:"add_value",slot:"feet"}]"#,
            );
            let data = boots.data_mut();
            data.set_other("minecraft:attribute_modifiers", Some(modifiers.unwrap()));
            let boots = crate::game::api_values::test_snapshot(&boots);
            let stand = host.entity(event.entity).unwrap();
            let living = host.living(stand).unwrap();
            let set = living.set_equipment(host, EquipmentSlot::Feet, Some(boots));
            assert!(matches!(set, Ok(true)));
            Flow::Continue
        }
    }
    let mut bare = 0.0;
    with_game(|game| {
        on_soul_sand(game);
        bare = kept(game);
    });
    let mods: mod_api::Mods = vec![ModEntry::new("boots", Box::new(Boots))].into();
    mod_platform::testing::with_mods(mods, || {
        with_game(|game| {
            game.options.dedicated = Some(Vec::new());
            on_soul_sand(game);
            let with_boots = kept(game);
            assert!(
                (bare / with_boots - 0.4).abs() < 1.0e-6,
                "{bare} {with_boots}"
            );
        });
    });
}

/// `LivingEntity.activeLocationDependentEnchantments` is kept for each slot: a data pack's Soul
/// Speed on the head stops when the helmet comes off, and not when the boots do.
#[test]
#[ignore = "daily"]
fn soul_speed_is_active_for_each_slot_alone() {
    with_game(|game| {
        let features = game.level.enabled_features.clone();
        let packs = game.open_world_datapacks(&features).unwrap();
        let resources = game.options.resources.clone();
        let tables = game.stage_world_tables(&packs, false, &resources);
        game.world_tables = tables.unwrap().0;
        let tables = game.world_tables.as_mut().and_then(Arc::get_mut).unwrap();
        let mut enchantments = (*tables.stations.enchantments).clone();
        let soul_speed = (enchantments.list.iter_mut())
            .find(|e| &*e.id == "minecraft:soul_speed")
            .unwrap();
        soul_speed.slots = vec!["armor".into()];
        Arc::make_mut(&mut tables.stations).enchantments = Arc::new(enchantments);
        on_soul_sand(game);
        let bare = kept(game);
        let worn = |item: &str| {
            let mut stack = ItemStack::new(item, 1);
            stack.enchant("minecraft:soul_speed", 1);
            Some(stack)
        };
        let mut wear = |feet: bool, head: bool| {
            let stand = &mut game.armor_stands[0];
            stand.equipment[FEET] = feet.then(|| worn("minecraft:diamond_boots")).flatten();
            stand.equipment[HEAD] = head.then(|| worn("minecraft:diamond_helmet")).flatten();
            stand.position.x = 4.5;
            bare / kept(game)
        };
        for (feet, head, slowed) in [
            (true, true, 0.4),
            (false, true, 0.4),
            (false, false, 1.0),
            (false, true, 0.4),
            (true, false, 0.4),
            (false, false, 1.0),
        ] {
            let ratio = wear(feet, head);
            assert!((ratio - slowed).abs() < 1.0e-6, "{feet} {head}: {ratio}");
        }
    });
}
