//! Answer Stack's round: every pane under Needs you on every host, one after the other, over
//! whatever is on screen.
//!
//! An answer or a skip shows the next pane at once. A pane keeps its number for the whole round,
//! so a skipped one comes back after the last. A key meant for one pane never reaches the next:
//! after each change the pane takes no key until none was pressed for a moment ([`GUARD`], and
//! [`SLID`] when the pane before it left by itself).
use super::*;
use crate::app::question_card::{GUARD, SETTLE, Waits};
use rex_rune::usage_log::millis;
use std::time::Duration;

/// A pane that came without a key of his: he may still be about to press one for the last.
const SLID: Duration = Duration::from_millis(700);

#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    /// Every pane this round has met, in the order it shows them.
    panes: Vec<Place>,
    at: usize,
    /// The bar shows a question of the front pane. Otherwise only its terminal can answer.
    asks: bool,
    /// The keyboard is in the terminal, not in the bar.
    typing: bool,
    /// When the front pane's keys start to count, and whether the view still says they don't.
    ready: Instant,
    pub(super) quiet: bool,
    /// Since when the front pane no longer waits.
    gone: Option<Instant>,
    /// How high the terminal area is.
    pub(super) room: f32,
    log: Log,
}

/// What the usage log says about the front pane once he leaves it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Log {
    since: Option<Instant>,
    choices: usize,
    pictures: usize,
    page: bool,
    /// How often he changed between the pictures, the page and the terminal.
    views: usize,
    /// How many comments and voice notes his answer took along.
    comments: usize,
    voice_notes: usize,
    /// What he did last, when that takes him on.
    left: Option<&'static str>,
}

impl Round {
    fn new(left: &[Waits], now: Instant) -> Option<Self> {
        left.first()?;
        Some(Self {
            panes: left.iter().map(|w| w.place.clone()).collect(),
            at: 0,
            asks: false,
            typing: true,
            ready: now,
            quiet: true,
            gone: None,
            room: 0.,
            log: Log::default(),
        })
    }

    pub(super) fn front(&self) -> &Place {
        &self.panes[self.at]
    }

    /// The tab of the front pane.
    pub(super) fn target(&self) -> Target {
        self.front().tab()
    }

    /// Where the round is, from 1, and how many panes it has.
    pub(super) fn position(&self) -> (usize, usize) {
        (self.at + 1, self.panes.len())
    }

    /// New panes join at the end, and one whose tab moved is found where it is now.
    fn meet(&mut self, left: &[Waits]) {
        for Waits { place, .. } in left {
            match self.panes.iter_mut().find(|p| p.same_pane(place)) {
                Some(known) => known.clone_from(place),
                None => self.panes.push(place.clone()),
            }
        }
    }

    /// The next pane that still waits, or the one before.
    fn next(&self, left: &[Waits], forward: bool) -> Option<usize> {
        let all = self.panes.len();
        (1..all)
            .map(|by| (self.at + if forward { by } else { all - by }) % all)
            .find(|at| waits(left, &self.panes[*at]).is_some())
    }

    /// Whether a key pressed now is meant for the front pane. One that comes too early puts it
    /// off again, so a burst of keys never runs on into it.
    fn takes_keys(&mut self, now: Instant) -> bool {
        let takes = now >= self.ready;
        if !takes {
            self.ready = self.ready.max(now + GUARD);
        }
        takes
    }
}

fn waits<'a>(left: &'a [Waits], pane: &Place) -> Option<&'a Waits> {
    left.iter().find(|w| w.place.same_pane(pane))
}

impl Place {
    pub(super) fn tab(&self) -> Target {
        Target {
            host: self.host,
            session: self.session.clone(),
            window: self.window.clone(),
        }
    }
}

impl Workspace {
    /// The pane Answer Stack goes to next. While it is closed, the one it would open with.
    pub(super) fn next_waiting_place(&self, world: &World, now: Instant) -> Option<Place> {
        let left = self.waiting_in(world, now);
        if let Some(round) = self.round() {
            return Some(round.panes[round.next(&left, true)?].clone());
        }
        let first = left.get(self.in_front(&left))?;
        Some(first.place.clone())
    }

    /// Where among these the pane is that has the keyboard, or else the tab on screen, or else
    /// the first.
    fn in_front(&self, left: &[Waits]) -> usize {
        let front = self.overlay_focused_block().or_else(|| self.focused_key());
        let focused = |Waits { place, .. }: &Waits| {
            let front = front.as_ref();
            front.is_some_and(|(host, block)| *host == place.host && *block == place.block)
        };
        let shown = |Waits { place, .. }: &Waits| {
            let host = self.host_index(place.host);
            host.is_some_and(|host| self.tab_in_front(host, &place.session, &place.window))
        };
        let at = left.iter().position(focused);
        at.or_else(|| left.iter().position(shown)).unwrap_or(0)
    }

    pub(super) fn round(&self) -> Option<&Round> {
        match &self.overlay.as_ref()?.mode {
            Mode::AnswerStack(round) => Some(round),
            Mode::QuickPreview { .. } => None,
        }
    }

    pub(super) fn round_mut(&mut self) -> Option<&mut Round> {
        match &mut self.overlay.as_mut()?.mode {
            Mode::AnswerStack(round) => Some(round),
            Mode::QuickPreview { .. } => None,
        }
    }

    /// Whether the keyboard is in Answer Stack's terminal, not in its bar.
    pub(in crate::app) fn types_in_answer_stack(&self) -> bool {
        self.round().is_some_and(|round| round.typing)
    }

    /// Whether what he types now is for the terminal in front or the field that has the keyboard,
    /// as it always is without Answer Stack.
    pub(in crate::app) fn answer_stack_lets_type(&self, text_focused: bool) -> bool {
        let round = self.round();
        round.is_none_or(|round| (text_focused || round.typing) && Instant::now() >= round.ready)
    }

    /// The front pane just came, and takes no keys yet.
    pub(in crate::app) fn answer_stack_is_new(&self) -> bool {
        self.round().is_some_and(|round| round.quiet)
    }

    /// Whether a key or a click now is meant for what is on screen.
    pub(in crate::app) fn answer_stack_takes_keys(&mut self, tx: &mut Tx) -> bool {
        let Some(round) = self.round_mut() else {
            return true;
        };
        let takes = round.takes_keys(Instant::now());
        if !takes {
            tx.wake_after(GUARD);
        }
        takes
    }

    /// Goes through every pane under Needs you, first the one of the tab on screen. Does nothing
    /// while a `rex.ui` prompt or the shortcut recorder has the window.
    pub fn open_answer_stack(&mut self, tx: &mut Tx) {
        let left = self.waiting_panes(Instant::now());
        self.open_round(&left, self.in_front(&left), tx);
    }

    /// Goes through these panes, first the one `at` this place.
    pub(in crate::app) fn open_round(&mut self, left: &[Waits], at: usize, tx: &mut Tx) {
        if self.overlay_blocked_by_modal() {
            return;
        }
        let Some(round) = Round::new(left, Instant::now()) else {
            self.inform("Nothing needs you right now.");
            return;
        };
        self.install_overlay(Mode::AnswerStack(round), tx);
        self.show_pane(at, GUARD, tx);
    }

    /// The shortcut opens the round, and then goes on in it.
    pub fn toggle_answer_stack(&mut self, tx: &mut Tx) {
        if self.is_answer_stack_open() {
            self.answer_stack_step(1, tx);
        } else {
            self.open_answer_stack(tx);
        }
    }

    pub fn answer_stack_step(&mut self, delta: isize, tx: &mut Tx) {
        self.leaves_by(if delta > 0 { "skip" } else { "back" });
        self.go_on(delta > 0, GUARD, tx);
    }

    pub fn answer_stack_jump(&mut self, number: usize, tx: &mut Tx) {
        let left = self.waiting_panes(Instant::now());
        let at = number.saturating_sub(1);
        let pane = self.round().and_then(|round| round.panes.get(at));
        if pane.is_some_and(|pane| waits(&left, pane).is_some()) {
            self.leaves_by("skip");
            self.show_pane(at, GUARD, tx);
        }
    }

    /// On to the next pane, or back to the one before. After the last one he is where he was.
    pub(in crate::app) fn go_on(&mut self, forward: bool, guard: Duration, tx: &mut Tx) {
        let left = self.waiting_panes(Instant::now());
        let Some(round) = self.round_mut() else {
            return;
        };
        round.meet(&left);
        match round.next(&left, forward) {
            Some(at) => self.show_pane(at, guard, tx),
            None if waits(&left, round.front()).is_some() => round.log.left = None,
            None => self.close_overlay(tx),
        }
    }

    /// Says how he leaves the front pane, for the usage log.
    pub(in crate::app) fn leaves_by(&mut self, left: &'static str) {
        if let Some(round) = self.round_mut() {
            round.log.left = Some(left);
        }
    }

    pub(in crate::app) fn answers_with(&mut self, comments: usize, voice_notes: usize) {
        if let Some(round) = self.round_mut() {
            (round.log.comments, round.log.voice_notes) = (comments, voice_notes);
        }
    }

    pub(in crate::app) fn changed_view(&mut self) {
        if let Some(round) = self.round_mut() {
            round.log.views += 1;
        }
    }

    /// The front pane goes off the screen.
    pub(super) fn log_question(&mut self) {
        let Some(round) = self.round_mut() else {
            return;
        };
        let log = std::mem::take(&mut round.log);
        let (at, of) = round.position();
        if let Some(since) = log.since {
            self.usage_log.note(
                "rex_rune.question",
                [
                    ("left", log.left.unwrap_or("close").into()),
                    ("choices", log.choices.into()),
                    ("pictures", log.pictures.into()),
                    ("page", log.page.into()),
                    ("views", log.views.into()),
                    ("comments", log.comments.into()),
                    ("voice_notes", log.voice_notes.into()),
                    ("at", at.into()),
                    ("of", of.into()),
                    ("duration_ms", millis(since)),
                ],
            );
        }
    }

    fn show_pane(&mut self, at: usize, guard: Duration, tx: &mut Tx) {
        self.log_question();
        self.put_question_away(tx);
        self.leave_page();
        self.restore_pane_rects();
        let Some(round) = self.round_mut() else {
            return;
        };
        round.at = at;
        round.typing = false;
        round.gone = None;
        round.ready = Instant::now() + guard;
        round.quiet = true;
        let place = round.front().clone();
        let asks = self.ask_in_bar(&place, tx);
        let question = self.question_card.asked().map(|asked| &asked.question);
        let log = Log {
            since: Some(Instant::now()),
            choices: question.map_or(0, |q| q.choices.len()),
            pictures: question.map_or(0, |q| q.choices.iter().flat_map(|c| &c.picture).count()),
            page: question.is_some_and(|q| q.page.is_some()),
            ..Log::default()
        };
        if let Some(round) = self.round_mut() {
            round.log = log;
            round.asks = asks;
            round.typing = !asks;
        }
        tx.wake_after(guard);
        self.prepare_next(tx);
    }

    /// The keyboard goes from the bar or the page to the terminal, and back to the bar. A pane
    /// without a question has no bar.
    pub(in crate::app) fn switch_answer_stack_typing(&mut self, tx: &mut Tx) {
        let Some(round) = self.round_mut().filter(|round| round.asks) else {
            return;
        };
        round.typing = !round.typing;
        if round.typing {
            self.put_page_aside();
            self.put_pictures_aside();
            self.leave_bar(tx);
        } else {
            self.enter_bar(tx);
        }
    }

    /// A click brings the keyboard along.
    pub(in crate::app) fn type_in_answer_stack(&mut self, typing: bool) {
        if let Some(round) = self.round_mut().filter(|round| round.asks) {
            round.typing = typing;
        }
    }

    /// Follows the front pane: goes on once it waits no more, and shows what it asks now.
    pub(in crate::app) fn sync_round(&mut self, tx: &mut Tx) -> bool {
        if self.round().is_none() {
            return false;
        }
        let now = Instant::now();
        let world = self.questions(now);
        let left = self.waiting_in(&world, now);
        let card = self.question_card.place().cloned();
        let Some(round) = self.round_mut() else {
            return false;
        };
        let met = round.panes.len();
        round.meet(&left);
        // A wake can come a moment too early, and then nothing else says when the keys count.
        let rest = round.ready.saturating_duration_since(now);
        let wakes = round.quiet && rest.is_zero();
        if round.quiet && !wakes {
            tx.wake_after(rest);
        }
        round.quiet &= !wakes;
        let changed = wakes || met != round.panes.len();
        let front = waits(&left, round.front());
        if card.is_some_and(|card| card.same_pane(round.front())) {
            // The bar follows its own question, and keeps one that closed under a typed reply.
        } else if let Some(front) = front {
            round.gone = None;
            if round.asks || front.asks {
                let at = round.at;
                round.log.left = Some("gone");
                self.show_pane(at, SLID, tx);
                return true;
            }
        } else {
            // A program that reports again clears its record first. The bar has waited already.
            let since = *round.gone.get_or_insert(now);
            let gone = now.saturating_duration_since(since);
            if !round.asks && gone < SETTLE {
                tx.wake_after(SETTLE - gone);
            } else {
                self.leaves_by("gone");
                self.go_on(true, SLID, tx);
                return true;
            }
        }
        self.prepare_next_of(&world, now, tx);
        changed
    }
}

#[cfg(test)]
#[path = "round_tests.rs"]
mod tests;
