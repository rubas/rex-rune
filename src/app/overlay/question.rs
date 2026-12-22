//! Answer Stack beside the question card, which takes the questions it can answer.
use super::*;

impl Workspace {
    /// Ends drags and leaves text fields, as before any overlay.
    pub(in crate::app) fn make_way_for_question(&mut self, tx: &mut Tx) {
        self.prepare_overlay(tx);
    }

    /// From the card on to the first program that waits on something else. False when no card
    /// was open.
    pub(super) fn go_on_from_question(&mut self, tx: &mut Tx) -> bool {
        if !self.close_question(tx) {
            return false;
        }
        let cards = self.waiting_targets();
        let other = cards.iter().position(|card| {
            self.host_index(card.host)
                .is_some_and(|host| self.asked_in(host, &card.session, &card.window).1.is_some())
        });
        if let Some(cursor) = other {
            self.install_overlay(Mode::AnswerStack { cards, cursor }, tx);
        }
        true
    }
}
