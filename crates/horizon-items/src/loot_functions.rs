//! The loot functions this engine leaves to the world's loot engine
//! (`horizon_world::loot`), and the map search an `exploration_map` leaves to the game.
use super::*;
use horizon_core::nbt::{Compound, JavaString, Tag};
use horizon_world::loot::{ExplorationMap, LootData, LootStack};
use std::sync::{RwLock, Weak};

/// The `custom_data` key holding an exploration map's search until the game runs it
/// (vanilla runs `ExplorationMapFunction` during the roll; the search needs the level).
const PENDING_MAP: &str = "horizon:exploration_map";
const CUSTOM_DATA: &str = "minecraft:custom_data";

/// A search an item waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingMap {
    pub search: ExplorationMap,
    /// A later `filtered` discards the item when the search finds nothing.
    pub required: bool,
}

/// Keeps `map` in the item's `minecraft:custom_data` (which vanilla loads as is).
pub fn put_pending_map(item: &mut ItemStack, map: &PendingMap) {
    let search = &map.search;
    let mut fields = vec![
        (
            "destination",
            Tag::String(search.destination.as_str().into()),
        ),
        ("decoration", Tag::String(search.decoration.as_str().into())),
        ("zoom", Tag::Byte(search.zoom as i8)),
        ("search_radius", Tag::Int(search.search_radius)),
        (
            "skip_existing_chunks",
            Tag::Byte(i8::from(search.skip_existing_chunks)),
        ),
    ];
    if map.required {
        fields.push(("required", Tag::Byte(1)));
    }
    let data = item.data_mut();
    let mut custom = match data.other(CUSTOM_DATA) {
        Some(Tag::Compound(custom)) => custom.clone(),
        _ => Compound::new(),
    };
    custom.insert(PENDING_MAP.into(), Tag::compound(fields));
    data.set_other(CUSTOM_DATA, Some(Tag::Compound(custom)));
}

/// The exploration map search an item still waits for, removed from it.
pub fn take_pending_map(item: &mut ItemStack) -> Option<PendingMap> {
    if !has_pending_map(item) {
        return None;
    }
    let data = item.extra.as_mut().map(Arc::make_mut)?;
    let i = data.other.iter().position(|(k, _)| k == CUSTOM_DATA)?;
    let (_, mut custom) = data.other.remove(i);
    let search = match &mut custom {
        Tag::Compound(c) => c.remove(&JavaString::from(PENDING_MAP))?,
        _ => return None,
    };
    if matches!(&custom, Tag::Compound(c) if !c.is_empty()) {
        data.other.insert(i, (CUSTOM_DATA.into(), custom));
    }
    let text = |k: &str| match search.get(k) {
        Some(Tag::String(s)) => Some(s.to_string_lossy()),
        _ => None,
    };
    let int = |k: &str| match search.get(k) {
        Some(Tag::Int(v)) => Some(*v),
        Some(Tag::Byte(v)) => Some(i32::from(*v)),
        _ => None,
    };
    Some(PendingMap {
        search: ExplorationMap {
            destination: text("destination")?,
            decoration: text("decoration")?,
            zoom: int("zoom").unwrap_or(2).clamp(0, 4) as u8,
            search_radius: int("search_radius").unwrap_or(50),
            skip_existing_chunks: int("skip_existing_chunks").unwrap_or(1) != 0,
        },
        required: int("required").unwrap_or(0) != 0,
    })
}

/// Whether an item still waits for its exploration map search.
pub fn has_pending_map(item: &ItemStack) -> bool {
    item.data().is_some_and(|d| {
        d.other
            .iter()
            .any(|(k, t)| k == CUSTOM_DATA && t.get(PENDING_MAP).is_some())
    })
}

/// Whether an item or one it holds waits for its exploration map search.
pub fn holds_pending_map(item: &ItemStack) -> bool {
    let Some(data) = item.data() else {
        return false;
    };
    has_pending_map(item)
        || data.container.iter().any(|(_, s)| holds_pending_map(s))
        || data.bundle_contents.iter().any(holds_pending_map)
        || data.charged.iter().any(holds_pending_map)
}

/// The world's loot data for the functions this engine leaves to it. Every copy of an
/// [`Items`] shares it, and it ends with the world that loaded the data.
#[derive(Clone, Default)]
pub(super) struct SharedLoot(Arc<RwLock<Weak<LootData>>>);

impl Items {
    /// Use the server's loaded loot data for the functions this engine leaves to it.
    pub fn set_loot_data(&self, loot: &Arc<LootData>) {
        *self
            .shared_loot
            .0
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Arc::downgrade(loot);
    }
    fn loot_data(&self) -> Option<Arc<LootData>> {
        self.shared_loot
            .0
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .upgrade()
    }
}

/// `stack` as the world's loot engine holds it, from its saved form.
fn to_loot(data: &LootData, stack: &ItemStack, map: bool) -> Option<LootStack> {
    let mut loot = data.stack_from_template(&crate::item_data::saved_template(stack))?;
    loot.map = map;
    Some(loot)
}

impl<R: RandomSource> LootContext<'_, R> {
    /// Apply a modifier chain to `stack`. Returns true when vanilla would
    /// have thrown out of the roll mid-chain (an enchantment selection's
    /// `WeightedRandom` throw): the chain stops immediately with no
    /// further draws, the throwing stack is discarded by the caller (it
    /// was never accepted), and the roll aborts. A legitimately empty
    /// selection (`Ok(None)` from `weighted`) does not abort.
    pub(super) fn modifiers(&self, m: &Value, stack: &mut ItemStack, random: &mut R) -> bool {
        if m.is_null() {
            return false;
        }
        let mut map = take_pending_map(stack);
        let threw = self.modifiers_with_map(m, stack, &mut map, random);
        if let Some(map) = map.filter(|_| !stack.is_empty()) {
            put_pending_map(stack, &map);
        }
        threw
    }

    /// The `HolderSet` a `modifier` string names: an id, or a tag's in order.
    pub(super) fn named_modifiers(
        &self,
        name: &Value,
        stack: &mut ItemStack,
        map: &mut Option<PendingMap>,
        random: &mut R,
    ) -> bool {
        let Some(data) = self.items.loot_data() else {
            return false;
        };
        let named = data.named_modifiers(name);
        named
            .into_iter()
            .any(|f| self.modifiers_with_map(f, stack, map, random))
    }

    /// `FilteredFunction.run`. A map still to be searched counts as found; when
    /// not finding it would discard the item, the search decides.
    pub(super) fn filtered(
        &self,
        f: &Value,
        stack: &mut ItemStack,
        map: &mut Option<PendingMap>,
        random: &mut R,
    ) -> bool {
        let Some(data) = self.items.loot_data() else {
            return false;
        };
        let Some(mut loot) = to_loot(&data, stack, map.is_some()) else {
            return false;
        };
        let branch = |pass| if pass { &f["on_pass"] } else { &f["on_fail"] };
        let pass = data.item_matches(&f["item_filter"], &loot);
        if let Some(map) = map {
            loot.map = false;
            let unfound = data.item_matches(&f["item_filter"], &loot);
            map.required |=
                unfound != pass && branch(unfound)["type"].as_str() == Some("minecraft:discard");
        }
        self.modifiers_with_map(branch(pass), stack, map, random)
    }

    /// `f` run by the world's loot engine, its `condition` already tested.
    pub(super) fn shared_function(
        &self,
        f: &Value,
        stack: &mut ItemStack,
        map: &mut Option<PendingMap>,
        random: &mut R,
    ) {
        let Some(data) = self.items.loot_data() else {
            return;
        };
        let Some(before) = to_loot(&data, stack, map.is_some()) else {
            return;
        };
        let after = data.run_function(f, before.clone(), random);
        if after == before {
            return;
        }
        if !after.map {
            *map = None;
        }
        let patch = after.patch();
        let patch = (!patch.is_empty()).then_some(Tag::Compound(patch));
        (stack.damage, stack.extra) =
            crate::item_data::decode_components_for_item(&after.item, patch.as_ref());
        stack.item = Arc::from(after.item.as_str());
        stack.count = after.count.max(0) as u32;
    }
}
