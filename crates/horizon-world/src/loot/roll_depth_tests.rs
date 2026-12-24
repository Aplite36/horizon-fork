//! A roll ends on a data pack whose resources nest without end.
use super::*;
use horizon_core::random::LegacyRandom;
use serde_json::json;
use std::fs;

fn loot_with(files: impl IntoIterator<Item = (String, Value)>) -> LootData {
    let root = std::env::temp_dir().join(format!("loot-roll-depth-{}", std::process::id()));
    for (path, contents) in files {
        let file = root.join("data/minecraft").join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents.to_string()).unwrap();
    }
    fs::write(root.join("items.json"), "{}").unwrap();
    let defaults = crate::item_defaults::read(&root).unwrap();
    let loot = LootData::load(&root, &PackOverlay::NONE, &defaults).unwrap();
    fs::remove_dir_all(&root).unwrap();
    loot
}

fn pool(entries: Value) -> Value {
    json!({"pools": [{"rolls": 1, "entries": [entries]}]})
}

#[test]
fn a_roll_stops_at_endless_chains_and_loops() {
    let item = json!({"type": "minecraft:item", "name": "minecraft:stone"});
    // 2000 tables, each giving a stone and naming the next from inside nested groups.
    let chain = (0..2000).map(|i| {
        let mut next =
            json!({"type": "minecraft:loot_table", "value": format!("minecraft:{}", i + 1)});
        for _ in 0..5 {
            next = json!({"type": "minecraft:group", "children": [next]});
        }
        let table = json!({"pools": [
            {"rolls": 1, "entries": [item]},
            {"rolls": 1, "entries": [next]},
        ]});
        (format!("loot_table/{i}.json"), table)
    });
    let mut conditional = item.clone();
    conditional["condition"] = json!("minecraft:itself");
    let mut modified = item.clone();
    modified["modifier"] = json!("minecraft:itself");
    let loot = loot_with(chain.chain([
        (
            "predicate/itself.json".to_owned(),
            json!({"type": "minecraft:any_of", "terms": ["minecraft:itself", "minecraft:itself"]}),
        ),
        (
            "item_modifier/itself.json".to_owned(),
            json!(["minecraft:itself", "minecraft:itself"]),
        ),
        ("loot_table/conditional.json".to_owned(), pool(conditional)),
        ("loot_table/modified.json".to_owned(), pool(modified)),
    ]));

    // The server thread has 136 MiB; a debug build needs far less.
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            let count = |table: &str| loot.roll_split(table, &mut LegacyRandom::new(1)).len();
            // Tables 1980 to 1999 give a stone each.
            assert_eq!(count("minecraft:1980"), 20);
            let cut = count("minecraft:0");
            assert!((20..2000).contains(&cut), "{cut}");
            assert_eq!(count("minecraft:conditional"), 0);
            assert_eq!(count("minecraft:modified"), 1);
        })
        .unwrap()
        .join()
        .unwrap();
}
