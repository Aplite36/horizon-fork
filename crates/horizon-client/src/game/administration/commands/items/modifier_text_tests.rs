use super::*;
use crate::game::game_tests::tests::server_game;
use horizon_core::position::BlockPos;
use horizon_world::loot::{LootData, PackOverlay};

/// What vanilla 26.4.1 gives (the harness group `item modify resolves text`).
#[test]
#[ignore = "daily"]
fn item_modify_fills_in_the_text_of_names_and_lore() {
    let mut resources = None;
    let mut game = server_game(&mut resources);
    game.build_registries();
    game.load_server_loot();
    game.set_allow_commands(true);
    game.block_ticks
        .add_empty_chunk(BlockPos::new(0, 0, 0).chunk())
        .unwrap();
    for command in [
        "forceload add 0 0 15 15",
        "setblock 4 200 4 chest",
        "summon pig 8 200 8 {NoAI:1b,NoGravity:1b,CustomName:\"Hamlet\"}",
        "scoreboard objectives add points dummy",
        "scoreboard players set @e[type=pig] points 7",
    ] {
        assert!(game.run_command(command), "{command}");
    }
    let name = "{selector:\"@e[type=pig,distance=..1]\"}";
    let files = [
        (
            "item_modifier/test:named".into(),
            serde_json::json!({"type": "set_name", "entity": "this", "name": {"selector": "@s"}}),
        ),
        (
            "tags/test:item_modifier/all".into(),
            serde_json::json!({"values": ["test:named"]}),
        ),
    ]
    .map(|(id, json)| (id, vec![json.to_string().into_bytes()]));
    let loot = std::sync::Arc::new(
        LootData::load(
            &game.options.resources,
            &PackOverlay::new(&files),
            game.res.item_defaults(),
        )
        .unwrap(),
    );
    game.items().set_loot_data(&loot);
    let mut modified = |item: &str, function: &str, component: &str| {
        for command in [
            format!("item replace block 4 200 4 container.0 with {item}"),
            format!(
                "execute as @e[type=pig] positioned 0 0 0 run \
                 item modify block 4 200 4 container.0 {function}"
            ),
        ] {
            assert!(game.run_command(&command), "{command}");
        }
        let stack = game.slot_get(&Slot::Block([4, 200, 4], 0)).unwrap();
        let held = stack.data().unwrap();
        let text = |tag: &Tag| {
            let json = horizon_client::scoreboard::tag_to_json(tag);
            Text::from(json).plain()
        };
        let held = match component {
            "bundle" => held.bundle_contents[0].data().unwrap(),
            _ => held,
        };
        match held.other("minecraft:lore") {
            Some(Tag::List(lines)) => lines.iter().map(text).collect::<Vec<_>>(),
            _ => vec![text(held.other("minecraft:custom_name").unwrap())],
        }
    };
    let score = "{score:{name:\"*\",objective:\"points\"}}";
    let set_name = format!("{{type:\"set_name\",entity:\"this\",name:{name}}}");
    let set_lore =
        format!("{{type:\"set_lore\",entity:\"this\",mode:\"append\",lore:[{score},\"b\"]}}");
    let inside = |function: &str| {
        format!("{{type:\"modify_contents\",component:\"bundle_contents\",modifier:{function}}}")
    };
    let bundle = "bundle[bundle_contents=[{id:\"stone\"}]]";
    assert_eq!(modified("stick", &set_name, ""), ["Hamlet"]);
    assert_eq!(
        modified("stick[lore=[\"a\"]]", &set_lore, ""),
        ["a", "7", "b"]
    );
    assert_eq!(modified(bundle, &inside(&set_name), "bundle"), ["Hamlet"]);
    assert_eq!(modified(bundle, &inside(&set_lore), "bundle"), ["7", "b"]);
    for named in ["\"test:named\"", "\"#test:all\""] {
        assert_eq!(modified(bundle, &inside(named), "bundle"), ["Hamlet"]);
    }
    // Without an `entity`, the text is stored as it is.
    let kept = format!("{{type:\"set_name\",name:{name}}}");
    assert_ne!(modified("stick", &kept, ""), ["Hamlet"]);
}
