use super::Game;
use horizon_client::{
    first_person::Hand,
    mobs::sheep_dye::{self, Answer},
};

impl Game<'_> {
    /// `Sheep.mobInteract`'s answer to `hand`, and its dyeing: PLAYERS, fixed
    /// pitch, excluding the actor on the server because that client's item
    /// interaction plays it. A server's shearing is the caller's.
    pub(super) fn interact_sheep(
        &mut self,
        index: usize,
        hand: Hand,
        shears: bool,
        client: bool,
    ) -> Answer {
        let Some(mut stack) = self.with_hand(hand, |g| g.held().cloned()) else {
            return Answer::Passed;
        };
        let answer = sheep_dye::interact(&mut self.mobs[index], &mut stack, shears, client);
        if let Answer::Dyed(_) = answer {
            self.play_mob_bound_sound(index, "minecraft:item.dye.use", 7, 1.0, 1.0, !client);
            if !client && !self.creative {
                self.with_hand(hand, |g| *g.held_mut() = (stack.count > 0).then_some(stack));
            }
        }
        answer
    }
}
