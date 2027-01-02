//! Saddles and body armour that builds before #33115 saved without their drop chance.

use super::{Mob, Tag, flag, for_each_rider, text};
use crate::mobs::drops::body_slot_species;
use crate::mobs::finalize::guarantee_equipped_drop;
use horizon_items::equipment::{BODY, SADDLE};

/// On a mob's tag: an earlier build saved it, with a saddle or body armour and no drop chances.
/// That build always dropped both, also those a player put on before it stored the chance.
pub const GEAR_WITHOUT_DROP_CHANCES: &str = "horizon:gear_without_drop_chances";
/// On a player file's `RootVehicle`: the build that wrote it stores the chances.
pub const GEAR_DROPS_SAVED: &str = "horizon:gear_drops_saved";

/// Marks the mobs in `tag` and riding it, read from a save of an earlier build. Vanilla's saves
/// look the same: a command's saddle in one keeps the guaranteed drop it always had here.
pub fn mark_gear_without_drop_chances(tag: &mut Tag) {
    let worn = tag
        .get("equipment")
        .is_some_and(|worn| worn.get("saddle").is_some() || worn.get("body").is_some());
    // Neither has drop chances.
    let other = matches!(
        text(tag.get("id")).as_deref(),
        Some("minecraft:armor_stand" | "minecraft:mannequin")
    );
    if !other
        && (worn || flag(tag, "Saddle"))
        && tag.get("drop_chances").is_none()
        && let Tag::Compound(map) = tag
    {
        map.insert(GEAR_WITHOUT_DROP_CHANCES.into(), Tag::Byte(1));
    }
    for_each_rider(tag, mark_gear_without_drop_chances);
}

/// Stores the guaranteed drop of what a marked mob wears.
pub(super) fn restore_gear_drops(m: &mut Mob, tag: &Tag) {
    if tag.get(GEAR_WITHOUT_DROP_CHANCES).is_none() {
        return;
    }
    for slot in [BODY, SADDLE] {
        if m.extra.slot_stack(slot).is_some() && (slot == SADDLE || body_slot_species(m.species()))
        {
            guarantee_equipped_drop(m, slot);
        }
    }
}
