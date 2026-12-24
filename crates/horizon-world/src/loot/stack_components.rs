//! A generated stack's components as vanilla's functions read them.
use super::{LootData, LootStack, Tag, Value, json_tag, nbt_predicate_tag};
use crate::item_predicate::{
    ItemLookup, canonical_id, double_of, int_of, nbt_bool, tag_str, unsigned_byte_of,
};
use horizon_core::nbt::Compound;

const ENCHANTMENTS: &str = "minecraft:enchantments";
const STORED_ENCHANTMENTS: &str = "minecraft:stored_enchantments";

pub(super) fn levels_tag(levels: &[(String, i32)]) -> Tag {
    Tag::Compound(
        levels
            .iter()
            .map(|(id, level)| (id.as_str().into(), Tag::Int(*level)))
            .collect(),
    )
}

/// The entries of a saved `ItemEnchantments`.
pub(super) fn levels(tag: &Tag) -> Vec<(String, i32)> {
    let Tag::Compound(entries) = tag.get("levels").unwrap_or(tag) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|(id, level)| {
            let level = int_of(level).filter(|l| *l > 0)?;
            Some((canonical_id(&id.to_string_lossy()), level.min(255) as i32))
        })
        .collect()
}

impl LootStack {
    /// `ItemStack.EMPTY`: a later count doesn't bring it back.
    pub(super) fn empty() -> Self {
        Self {
            count: 0,
            ..Self::new("minecraft:air")
        }
    }
    /// The item, or air for an empty stack, as `ItemStack.typeHolder` gives it.
    pub(super) fn item(&self) -> &str {
        if self.is_empty() {
            "minecraft:air"
        } else {
            &self.item
        }
    }
    pub(super) fn is(&self, item: &str) -> bool {
        self.item() == item
    }
    /// The component `enchantments` holds, as `EnchantmentHelper.getComponentType` picks it.
    pub(super) fn enchantments_id(&self) -> &'static str {
        if self.item == "minecraft:enchanted_book" {
            STORED_ENCHANTMENTS
        } else {
            ENCHANTMENTS
        }
    }
    /// The last patch of `id`. `Some(None)` removes the component, as a `!id` entry does.
    fn patched(&self, id: &str) -> Option<Option<&Tag>> {
        self.components
            .iter()
            .rev()
            .find_map(|(k, value)| match k.strip_prefix('!') {
                Some(removed) => (removed == id).then_some(None),
                None => (k == id).then_some(value.as_ref()),
            })
    }
    /// Drop the removal of `id` and the field that holds its value.
    pub(super) fn forget(&mut self, id: &str) {
        self.names.retain(|(k, _)| k != id);
        self.components
            .retain(|(k, _)| k.strip_prefix('!') != Some(id));
        match id {
            "minecraft:damage" => self.damage = 0,
            "minecraft:potion_contents" => self.potion = None,
            "minecraft:ominous_bottle_amplifier" => self.ominous_amplifier = None,
            "minecraft:suspicious_stew_effects" => self.stew_effects.clear(),
            "minecraft:map_id" => {
                self.map = false;
                self.exploration = None;
            }
            id if id == self.enchantments_id() => self.enchantments.clear(),
            _ => {}
        }
    }
    /// Drop every patch of `id`: its value or its removal.
    pub(super) fn unpatch(&mut self, id: &str) {
        self.forget(id);
        self.components.retain(|(k, _)| k != id);
    }
    /// `PotionContents.withPotion` over the contents the stack has.
    pub(super) fn set_potion(&mut self, potion: String) {
        const ID: &str = "minecraft:potion_contents";
        let old = self.patched(ID).flatten().cloned();
        self.unpatch(ID);
        if let Some(Tag::Compound(mut contents)) = old {
            contents.insert("potion".into(), Tag::String(potion.as_str().into()));
            let entry = (ID.to_owned(), Some(Tag::Compound(contents)));
            self.components.push(entry);
        }
        self.potion = Some(potion);
    }
    /// Take patched stew effects into `stew_effects`.
    pub(super) fn own_stew_effects(&mut self) {
        const ID: &str = "minecraft:suspicious_stew_effects";
        let Some(patch) = self.patched(ID) else {
            return;
        };
        let effects = match patch.map(|tag| decoded(ID, tag)) {
            Some(Tag::List(effects)) => effects,
            _ => Vec::new(),
        };
        let effect = |tag: &Tag| {
            let id = tag_str(tag.get("id")?)?;
            Some((id, tag.get("duration").and_then(int_of)? as i32))
        };
        self.unpatch(ID);
        self.stew_effects = effects.iter().filter_map(effect).collect();
    }
    /// Take a patched enchantment component into `enchantments`. False when the stack has
    /// none to write to (`EnchantmentHelper.updateEnchantments` returns there).
    pub(super) fn own_enchantments(&mut self) -> bool {
        let id = self.enchantments_id();
        if self.is_empty() || matches!(self.patched(id), Some(None)) {
            return false;
        }
        if let Some(Some(tag)) = self.patched(id) {
            let levels = levels(tag);
            self.unpatch(id);
            self.enchantments = levels;
        }
        true
    }
}

impl LootData {
    fn default_component(&self, item: &str, id: &str) -> Option<Tag> {
        self.defaults.get(item)?.get(id).and_then(json_tag)
    }
    pub(super) fn is_default(&self, item: &str, id: &str, value: &Tag) -> bool {
        self.default_component(item, id)
            .is_some_and(|default| self.component_equals(id, &default, value, 0))
    }
    /// `PatchedDataComponentMap.set`: a value equal to the item's default is no patch.
    pub(super) fn set_component(&self, stack: &mut LootStack, id: &str, value: Tag) {
        stack.unpatch(id);
        if !self.is_default(&stack.item, id, &value) {
            stack.components.push((id.to_owned(), Some(value)));
        }
    }
    /// `PatchedDataComponentMap.remove`: only an item with a default keeps the removal.
    pub(super) fn remove_component(&self, stack: &mut LootStack, id: &str) {
        stack.unpatch(id);
        if self.default_component(&stack.item, id).is_some() {
            let removal = (format!("!{id}"), Some(Tag::Compound(Compound::default())));
            stack.components.push(removal);
        }
    }
    /// [`Self::set_component`] for the damage or an ominous bottle's amplifier, whose
    /// fields can't tell a 0 from no value.
    pub(super) fn set_number(&self, stack: &mut LootStack, id: &str, value: i32) {
        self.set_component(stack, id, Tag::Int(value));
        if value != 0 {
            stack.unpatch(id);
            match id {
                "minecraft:damage" => stack.damage = value,
                _ => stack.ominous_amplifier = Some(value),
            }
        }
    }
    /// `ItemStack.transmuteCopy`: another item with the same patch, so a sword's enchantments
    /// don't become a book's stored ones. `PatchedDataComponentMap.fromPatch` drops what the
    /// new item's defaults make redundant.
    pub(super) fn transmute(&self, stack: &mut LootStack, item: &str) {
        if stack.is_empty() {
            *stack = LootStack::empty();
            return;
        }
        let before = stack.enchantments_id();
        stack.item = item.to_owned();
        if stack.enchantments_id() != before {
            let kept = std::mem::take(&mut stack.enchantments);
            if !kept.is_empty() && stack.patched(before).is_none() {
                let entry = (before.to_owned(), Some(levels_tag(&kept)));
                stack.components.push(entry);
            }
            stack.own_enchantments();
        }
        let patches = stack.components.iter().map(|(id, _)| id);
        let ids: Vec<String> = patches
            .chain(stack.names.iter().map(|(id, _)| id))
            .map(|id| id.trim_start_matches('!').to_owned())
            .collect();
        for id in ids {
            let redundant = match self.component(stack, &id) {
                Some(value) => self.is_default(item, &id, &value),
                None => self.default_component(item, &id).is_none(),
            };
            if redundant {
                stack.unpatch(&id);
            }
        }
    }
    /// Two saved stacks, their slots or lists of them, alike in every component.
    fn stacks_equal(&self, a: &Tag, b: &Tag) -> bool {
        match (a, b) {
            (Tag::List(a), Tag::List(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| self.stacks_equal(a, b))
            }
            (Tag::Compound(x), Tag::Compound(y)) => {
                let alike = |(key, a): (&horizon_core::nbt::JavaString, &Tag)| {
                    y.get(key).is_some_and(|b| match &*key.to_string_lossy() {
                        "item" => self.stacks_equal(a, b),
                        "components" => self.patches_equal(a, b),
                        _ => same_value(a, b, false),
                    })
                };
                x.len() == y.len() && x.iter().all(alike)
            }
            _ => a == b,
        }
    }
    fn patches_equal(&self, a: &Tag, b: &Tag) -> bool {
        let (Tag::Compound(x), Tag::Compound(y)) = (a, b) else {
            return a == b;
        };
        let alike = |(id, a): (&horizon_core::nbt::JavaString, &Tag)| {
            let b = y.get(id);
            b.is_some_and(|b| self.component_equals(&id.to_string_lossy(), a, b, 0))
        };
        x.len() == y.len() && x.iter().all(alike)
    }
    /// The compound component `id`, empty when the stack has none.
    pub(super) fn compound(&self, stack: &LootStack, id: &str) -> Compound {
        match self.component(stack, id) {
            Some(Tag::Compound(map)) => map,
            _ => Compound::default(),
        }
    }
    /// [`Self::compound`] for a list component.
    pub(super) fn list(&self, stack: &LootStack, id: &str) -> Vec<Tag> {
        match self.component(stack, id) {
            Some(Tag::List(values)) => values,
            _ => Vec::new(),
        }
    }
}

impl ItemLookup for LootData {
    type Stack = LootStack;
    fn item<'a>(&self, stack: &'a LootStack) -> &'a str {
        stack.item()
    }
    fn count(&self, stack: &LootStack) -> i64 {
        i64::from(stack.get_count())
    }
    /// `ItemStack.getComponents` is empty for an empty stack, though a write to it is kept.
    fn component(&self, stack: &LootStack, id: &str) -> Option<Tag> {
        if stack.is_empty() {
            return None;
        }
        if let Some(patch) = stack.patched(id) {
            return patch.cloned();
        }
        let text = |s: &String| Tag::String(s.as_str().into());
        let modelled = match id {
            "minecraft:damage" if stack.damage != 0 => Some(Tag::Int(stack.damage)),
            "minecraft:potion_contents" => {
                let potion = stack.potion.as_ref();
                potion.map(|p| Tag::compound([("potion", text(p))]))
            }
            "minecraft:map_id" if stack.map => Some(Tag::Int(0)),
            "minecraft:ominous_bottle_amplifier" => {
                stack.ominous_amplifier.map(|a| Tag::Int(a.clamp(0, 4)))
            }
            "minecraft:suspicious_stew_effects" if !stack.stew_effects.is_empty() => {
                let effect = |(id, duration): &(String, i32)| {
                    Tag::compound([("id", text(id)), ("duration", Tag::Int(*duration))])
                };
                Some(Tag::List(stack.stew_effects.iter().map(effect).collect()))
            }
            id if id == stack.enchantments_id() && !stack.enchantments.is_empty() => {
                Some(levels_tag(&stack.enchantments))
            }
            id => {
                let name = stack.names.iter().rev().find(|(k, _)| k == id);
                name.and_then(|(_, text)| json_tag(text))
            }
        };
        modelled.or_else(|| self.default_component(&stack.item, id))
    }
    fn stack(&self, template: &Tag) -> Option<LootStack> {
        self.stack_from_template(template)
    }
    fn in_tag(&self, registry: &str, tag: &str, id: &str) -> bool {
        self.in_tag(registry, &canonical_id(tag), id)
    }
    fn snbt(&self, text: &str) -> Option<Tag> {
        nbt_predicate_tag(&Value::String(text.to_owned()))
    }
    fn component_equals(&self, id: &str, have: &Tag, want: &Tag, _depth: usize) -> bool {
        let (saved, wanted) = (decoded(id, have), decoded(id, want));
        match (id, want) {
            ("minecraft:custom_data" | "minecraft:bucket_entity_data", Tag::String(text)) => {
                self.snbt(&text.to_string_lossy()).as_ref() == Some(have)
            }
            (
                "minecraft:custom_data"
                | "minecraft:bucket_entity_data"
                | "minecraft:entity_data"
                | "minecraft:block_entity_data",
                _,
            ) => saved == wanted,
            (
                "minecraft:container"
                | "minecraft:bundle_contents"
                | "minecraft:charged_projectiles"
                | "minecraft:use_remainder",
                _,
            ) => self.stacks_equal(&saved, &wanted),
            // Codecs with plain strings: `decoded` names the ids beside them.
            (
                "minecraft:custom_name"
                | "minecraft:item_name"
                | "minecraft:lore"
                | "minecraft:written_book_content"
                | "minecraft:writable_book_content"
                | "minecraft:custom_model_data"
                | "minecraft:block_state"
                | "minecraft:profile"
                | "minecraft:potion_contents"
                | "minecraft:bees",
                _,
            ) => same_value(&saved, &wanted, false),
            _ => same_value(&saved, &wanted, true),
        }
    }
    fn text_equals(&self, a: &Tag, b: &Tag) -> bool {
        same_value(a, b, false)
    }
}

/// A saved id with its default namespace.
fn named(tag: &Tag) -> Tag {
    match tag {
        Tag::String(id) => Tag::String(canonical_id(&id.to_string_lossy()).as_str().into()),
        _ => tag.clone(),
    }
}

/// A saved compound with the named fields that are there replaced.
fn with(tag: &Tag, fields: &[(&str, fn(&Tag) -> Tag)]) -> Tag {
    let mut tag = tag.clone();
    for (key, decode) in fields {
        if let Some(value) = tag.get_mut(key) {
            *value = decode(value);
        }
    }
    tag
}

/// A saved compound, or each of a list, with its `id` named.
fn with_ids(tag: &Tag) -> Tag {
    match tag {
        Tag::List(values) => Tag::List(values.iter().map(with_ids).collect()),
        _ => with(tag, &[("id", named)]),
    }
}

/// A saved set of ids, whose order doesn't count.
fn set(tag: &Tag) -> Tag {
    let Tag::List(ids) = tag else {
        return tag.clone();
    };
    let ids: std::collections::BTreeSet<String> = ids
        .iter()
        .map(named)
        .filter_map(|id| tag_str(&id))
        .collect();
    Tag::List(
        ids.iter()
            .map(|id| Tag::String(id.as_str().into()))
            .collect(),
    )
}

/// [`with`], and the fields that aren't there at their codec's default.
fn filled<const N: usize>(tag: &Tag, fields: [(&str, fn(&Tag) -> Tag, Tag); N]) -> Tag {
    let mut tag = tag.clone();
    if let Tag::Compound(saved) = &mut tag {
        for (key, decode, default) in fields {
            let value = saved.get(&key.into()).map_or(default, decode);
            saved.insert(key.into(), value);
        }
    }
    tag
}

/// A saved `FireworkExplosion`.
fn explosion(tag: &Tag) -> Tag {
    let colors = |tag: &Tag| match tag {
        Tag::IntArray(colors) => Tag::List(colors.iter().map(|c| Tag::Int(*c)).collect()),
        _ => tag.clone(),
    };
    let flag = |tag: &Tag| nbt_bool(tag).map_or_else(|| tag.clone(), |b| Tag::Byte(i8::from(b)));
    let fields: [(&str, fn(&Tag) -> Tag, Tag); 4] = [
        ("colors", colors, Tag::List(Vec::new())),
        ("fade_colors", colors, Tag::List(Vec::new())),
        ("has_trail", flag, Tag::Byte(0)),
        ("has_twinkle", flag, Tag::Byte(0)),
    ];
    filled(tag, fields)
}

/// A saved `Fireworks`.
fn fireworks(tag: &Tag) -> Tag {
    let flight = |tag: &Tag| {
        unsigned_byte_of(tag).map_or_else(|| tag.clone(), |flight| Tag::Int(flight.into()))
    };
    let explosions = |tag: &Tag| match tag {
        Tag::List(explosions) => Tag::List(explosions.iter().map(explosion).collect()),
        _ => tag.clone(),
    };
    let fields: [(&str, fn(&Tag) -> Tag, Tag); 2] = [
        ("flight_duration", flight, Tag::Int(0)),
        ("explosions", explosions, Tag::List(Vec::new())),
    ];
    filled(tag, fields)
}

/// A saved `ItemStackTemplate`: a count of 1 is the default.
fn template(tag: &Tag) -> Tag {
    let mut tag = with(tag, &[("id", named), ("components", patch)]);
    if tag.get("count").and_then(int_of) == Some(1)
        && let Tag::Compound(fields) = &mut tag
    {
        fields.remove(&"count".into());
    }
    tag
}

/// A saved `DataComponentPatch` with its ids named.
fn patch(tag: &Tag) -> Tag {
    let Tag::Compound(entries) = tag else {
        return tag.clone();
    };
    let entry = |(id, value): (&horizon_core::nbt::JavaString, &Tag)| {
        let id = id.to_string_lossy();
        let id = match id.strip_prefix('!') {
            Some(id) => format!("!{}", canonical_id(id)),
            None => canonical_id(&id),
        };
        (id.as_str().into(), value.clone())
    };
    Tag::Compound(entries.iter().map(entry).collect())
}

/// A saved value with the fields its codec fills in.
fn decoded(id: &str, tag: &Tag) -> Tag {
    match (id, tag) {
        (ENCHANTMENTS | STORED_ENCHANTMENTS, _) => levels_tag(&levels(tag)),
        ("minecraft:potion_contents", Tag::String(_)) => Tag::compound([("potion", named(tag))]),
        ("minecraft:potion_contents", _) => {
            with(tag, &[("potion", named), ("custom_effects", with_ids)])
        }
        ("minecraft:entity_data" | "minecraft:block_entity_data", _) => with_ids(tag),
        ("minecraft:bees", Tag::List(bees)) => {
            let bee = |bee: &Tag| with(bee, &[("entity_data", with_ids)]);
            Tag::List(bees.iter().map(bee).collect())
        }
        ("minecraft:profile", _) => with(
            tag,
            &[("texture", named), ("cape", named), ("elytra", named)],
        ),
        ("minecraft:use_remainder", _) => template(tag),
        ("minecraft:firework_explosion", _) => explosion(tag),
        ("minecraft:fireworks", _) => fireworks(tag),
        ("minecraft:tooltip_display", _) => with(tag, &[("hidden_components", set)]),
        ("minecraft:bundle_contents" | "minecraft:charged_projectiles", Tag::List(items)) => {
            Tag::List(items.iter().map(template).collect())
        }
        ("minecraft:container", Tag::List(slots)) => {
            let slot = |slot: &Tag| with(slot, &[("item", template)]);
            Tag::List(slots.iter().map(slot).collect())
        }
        ("minecraft:suspicious_stew_effects", Tag::List(effects)) => {
            let effect = |effect: &Tag| {
                Tag::compound([
                    ("id", effect.get("id").map_or(Tag::End, named)),
                    (
                        "duration",
                        effect.get("duration").cloned().unwrap_or(Tag::Int(160)),
                    ),
                ])
            };
            Tag::List(effects.iter().map(effect).collect())
        }
        _ => tag.clone(),
    }
}

/// Two saved values that decode alike: numbers by value whatever their width, a text
/// component with only a `text` as its plain string, and with `ids` a string without a
/// namespace as the `minecraft` id.
fn same_value(a: &Tag, b: &Tag, ids: bool) -> bool {
    let plain = |tag: &Tag| match tag {
        Tag::Compound(map) if map.len() == 1 + usize::from(tag.get("type").is_some()) => {
            tag.get("text").cloned()
        }
        _ => None,
    };
    match (a, b) {
        (Tag::List(a), Tag::List(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_value(a, b, ids))
        }
        (Tag::Compound(x), Tag::Compound(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, a)| y.get(key).is_some_and(|b| same_value(a, b, ids)))
        }
        (Tag::Compound(_), Tag::String(_)) => plain(a).as_ref() == Some(b),
        (Tag::String(_), Tag::Compound(_)) => plain(b).as_ref() == Some(a),
        (Tag::String(_), Tag::String(_)) if ids => named(a) == named(b),
        (Tag::Long(a), Tag::Long(b)) => a == b,
        _ => match (double_of(a), double_of(b)) {
            (Some(a), Some(b)) => a == b,
            _ => a == b,
        },
    }
}

#[cfg(test)]
#[path = "function_tests.rs"]
mod function_tests;
