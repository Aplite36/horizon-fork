//! `Sheep.mobInteract` (26.4 moved dyeing off `DyeItem`): the client hears the dye, the server changes wool.
use super::{Mob, Species, render::DYE_NAMES};
use crate::items::ItemStack;
use horizon_core::nbt::Tag;

/// The effective `minecraft:dye` colour id of a stack (`ItemStack.get(DYE)`):
/// a removal patch means no colour, a value patch wins over the item's own
/// default dye colour name, and anything else falls back to that default.
pub fn dye_color(stack: &ItemStack, default: Option<&str>) -> Option<u8> {
    if stack.count == 0 {
        return None;
    }
    if let Some(data) = stack.data() {
        if data.other("!minecraft:dye").is_some() {
            return None;
        }
        if let Some(value) = data.other("minecraft:dye") {
            let Tag::String(name) = value else {
                return None;
            };
            return DYE_NAMES
                .iter()
                .position(|&d| d == name.to_string_lossy())
                .map(|i| i as u8);
        }
    }
    let default = default?;
    DYE_NAMES
        .iter()
        .position(|&d| d == default)
        .map(|i| i as u8)
}

/// The sixteen vanilla DyeItems dispatch this interaction. Their DYE component
/// can be overridden or removed without changing the underlying Item class.
fn dye_item(stack: &ItemStack) -> Option<&'static str> {
    let name = stack
        .item
        .strip_prefix("minecraft:")?
        .strip_suffix("_dye")?;
    DYE_NAMES.iter().find(|&&d| d == name).copied()
}

/// What `Sheep.mobInteract` answers for the item in a hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// `SUCCESS`: the wool takes this colour, and DYE_USE plays.
    Dyed(u8),
    /// `CONSUME`: nothing happens and the hand does not swing, but the click
    /// ends here, so the other hand gets no turn.
    Consumed,
    /// Left to the caller: `Animal.mobInteract`, or a server's shearing.
    Passed,
}

/// The answer, changing nothing. `shears`: the item shears like shears.
pub fn answer(mob: &Mob, stack: &ItemStack, shears: bool, client: bool) -> Answer {
    if mob.species() != Species::Sheep || !mob.alive() || stack.count == 0 {
        return Answer::Passed;
    }
    if shears {
        // Only a server knows `readyForShearing`: a client's answer is always CONSUME.
        let ready = !mob.extra.sheared && !mob.is_baby();
        return if ready && !client {
            Answer::Passed
        } else {
            Answer::Consumed
        };
    }
    let Some(name) = dye_item(stack).filter(|_| !mob.extra.sheared) else {
        return Answer::Passed;
    };
    match dye_color(stack, Some(name)) {
        Some(color) if color != mob.extra.color => Answer::Dyed(color),
        _ => Answer::Consumed,
    }
}

/// Client state is deliberately left untouched, so repeated client clicks keep
/// playing DYE_USE until metadata arrives.
/// Player.interactOn's creative count restoration belongs to the caller.
pub fn interact(mob: &mut Mob, stack: &mut ItemStack, shears: bool, client: bool) -> Answer {
    let answer = answer(mob, stack, shears, client);
    if let Answer::Dyed(color) = answer
        && !client
    {
        mob.extra.color = color;
        stack.count -= 1;
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::geometry::Vec3;
    use std::sync::Arc;

    fn sheep() -> Mob {
        let mut kind = crate::mobs::sensor_scan_tests::kind();
        Arc::make_mut(&mut kind).species = Species::Sheep;
        Mob::new(37, kind, Vec3::ZERO, 0.0)
    }

    #[test]
    fn client_repeats_without_consuming_or_predicting_the_color() {
        let mut mob = sheep();
        let mut stack = ItemStack::new("minecraft:red_dye", 2);
        for _ in 0..2 {
            assert_eq!(
                interact(&mut mob, &mut stack, false, true),
                Answer::Dyed(14)
            );
            assert_eq!(mob.extra.color, 0);
            assert_eq!(stack.count, 2);
        }
        assert_eq!(
            interact(&mut mob, &mut stack, false, false),
            Answer::Dyed(14)
        );
        assert_eq!(mob.extra.color, 14);
        assert_eq!(stack.count, 1);
        for client in [true, false] {
            assert_eq!(
                interact(&mut mob, &mut stack, false, client),
                Answer::Consumed
            );
        }
        assert_eq!(stack.count, 1);
    }

    /// Vanilla's oracle has no ServerLevel, so the server's half is here.
    #[test]
    fn a_server_shears_only_a_woolly_adult_and_ends_the_click_on_any_other() {
        let shears = ItemStack::new("minecraft:shears", 1);
        for (sheared, age, server) in [
            (false, 0, Answer::Passed),
            (true, 0, Answer::Consumed),
            (false, -24_000, Answer::Consumed),
        ] {
            let mut mob = sheep();
            mob.extra.sheared = sheared;
            mob.extra.age = age;
            assert_eq!(
                answer(&mob, &shears, true, false),
                server,
                "{sheared} {age}"
            );
            assert_eq!(answer(&mob, &shears, true, true), Answer::Consumed);
        }
    }

    #[test]
    fn component_patch_controls_color_but_does_not_make_a_stone_a_dye_item() {
        let mut stack = ItemStack::new("minecraft:red_dye", 1);
        stack
            .data_mut()
            .set_other("minecraft:dye", Some(Tag::String("blue".into())));
        assert_eq!(answer(&sheep(), &stack, false, true), Answer::Dyed(11));
        stack
            .data_mut()
            .set_other("!minecraft:dye", Some(Tag::Compound(Default::default())));
        assert_eq!(answer(&sheep(), &stack, false, true), Answer::Consumed);
        let mut stone = ItemStack::new("minecraft:stone", 1);
        stone
            .data_mut()
            .set_other("minecraft:dye", Some(Tag::String("red".into())));
        assert_eq!(answer(&sheep(), &stone, false, true), Answer::Passed);
    }

    #[test]
    fn effective_dye_component_patch_wins_removal_clears_and_default_fills_in() {
        // A custom item with no dye of its own: only a value patch colours it.
        let mut stone = ItemStack::new("minecraft:stone", 1);
        assert_eq!(dye_color(&stone, None), None);
        stone
            .data_mut()
            .set_other("minecraft:dye", Some(Tag::String("blue".into())));
        assert_eq!(dye_color(&stone, None), Some(11));
        // The patch wins over the item's default dye colour.
        let mut red = ItemStack::new("minecraft:red_dye", 1);
        assert_eq!(dye_color(&red, Some("red")), Some(14));
        red.data_mut()
            .set_other("minecraft:dye", Some(Tag::String("blue".into())));
        assert_eq!(dye_color(&red, Some("red")), Some(11));
        // A removed component means no colour, whatever the default.
        red.data_mut()
            .set_other("!minecraft:dye", Some(Tag::Compound(Default::default())));
        assert_eq!(dye_color(&red, Some("red")), None);
        // An unknown or malformed patch colour is no colour either.
        let mut mauve = ItemStack::new("minecraft:red_dye", 1);
        mauve
            .data_mut()
            .set_other("minecraft:dye", Some(Tag::String("mauve".into())));
        assert_eq!(dye_color(&mauve, Some("red")), None);
        mauve
            .data_mut()
            .set_other("minecraft:dye", Some(Tag::Int(3)));
        assert_eq!(dye_color(&mauve, Some("red")), None);
    }
}
