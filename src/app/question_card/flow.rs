//! What the question card shows and what it may send, without a window, a clock or a server:
//! questions change, close and move, hosts drop, and answers come back in any order.
use crate::app::workspace::HostId;
use rex_rune::connection::questions::{Question, Refused, Sent};
use rune::TextEdit;
use std::time::{Duration, Instant};

/// Keys meant for the last question, or for the terminal, never answer the one that just came.
pub const GUARD: Duration = Duration::from_millis(300);
/// How long a question may be gone before the card believes it: a program that reports again
/// clears its record first.
pub const SETTLE: Duration = Duration::from_millis(250);
/// How long an answered question stays out of the queue while its program neither works nor
/// takes it. After that only its terminal can tell why.
pub const ANSWERED: Duration = Duration::from_secs(10);
const DRAFTS: usize = 32;

/// The pane that asked, exactly.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    pub host: HostId,
    pub session: String,
    pub window: String,
    pub block: String,
}

impl Place {
    /// The same pane, wherever its tab went.
    pub fn same_pane(&self, other: &Self) -> bool {
        self.host == other.host && self.block == other.block
    }
}

/// A pane that waits for him: with a question of its own, or on what only its terminal can
/// answer, such as a permission dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waits {
    pub place: Place,
    pub asks: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Asked {
    pub place: Place,
    pub question: Question,
}

impl Asked {
    /// The same question in the same pane, wherever its tab went. Its reason and its choices
    /// are records of their own, so a new one of those asks nothing new.
    fn is(&self, other: &Self) -> bool {
        let (a, b) = (&self.question, &other.question);
        self.same_pane(other) && (&a.record, &a.stamp, &a.text) == (&b.record, &b.stamp, &b.text)
    }

    fn same_pane(&self, other: &Self) -> bool {
        self.place.same_pane(&other.place)
    }
}

/// The questions open now, in the sidebar's order.
#[derive(Clone, Debug, Default)]
pub struct World {
    pub open: Vec<Asked>,
    /// Every pane that waits, in the same order: also one that only its terminal can answer.
    pub panes: Vec<Place>,
    /// Those of them whose program works. It takes an answer after the step it is at.
    pub working: Vec<Place>,
    /// Hosts that are not connected.
    pub offline: Vec<HostId>,
    /// Hosts that connected again and still read what their programs last reported.
    pub reading: Vec<HostId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Sending,
    /// It may have arrived: only the terminal can tell.
    Unsure,
    Offline,
    /// The pane no longer asks this. Only a typed reply keeps the card open.
    Closed,
    NotSent(Refused),
    /// Another question took this one's place under a typed reply.
    Changed,
}

/// An answer to send, once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Send {
    pub id: u64,
    pub asked: Asked,
    pub text: String,
}

#[derive(Debug)]
pub struct Card {
    pub asked: Asked,
    pub reply: TextEdit,
    /// When its keys start to count.
    ready: Instant,
    /// Since when its pane does not ask it.
    missing: Option<Instant>,
    offline: bool,
    note: Option<Status>,
}

#[derive(Debug, Default)]
pub struct Flow {
    card: Option<Card>,
    /// Answer Stack shows one question and goes on by itself, also to panes that ask none.
    alone: bool,
    /// Sent, and not heard of yet.
    flights: Vec<Send>,
    answered: Vec<(Asked, Instant)>,
    unsure: Vec<Asked>,
    drafts: Vec<(Asked, String)>,
    /// Typing meant for a field that is gone lands here.
    scratch: TextEdit,
    next: u64,
}

/// Whether a program had long enough to take this answer and hasn't.
fn ignored((asked, at): &(Asked, Instant), world: &World, now: Instant) -> bool {
    let works = world.working.iter().any(|p| p.same_pane(&asked.place));
    now.saturating_duration_since(*at) >= ANSWERED && !works
}

fn field(text: &str) -> TextEdit {
    let mut edit = TextEdit::new(text);
    edit.set_caret(text.len());
    edit
}

impl Flow {
    pub fn card(&self) -> Option<&Card> {
        self.card.as_ref()
    }

    pub fn reply_is_empty(&self) -> bool {
        self.card.as_ref().is_some_and(|c| c.reply.text.is_empty())
    }

    pub fn reply_mut(&mut self) -> &mut TextEdit {
        match &mut self.card {
            Some(card) => &mut card.reply,
            None => &mut self.scratch,
        }
    }

    pub fn status(&self) -> Option<Status> {
        let card = self.card.as_ref()?;
        if self.in_flight(&card.asked) {
            Some(Status::Sending)
        } else if self.is_unsure(&card.asked) {
            Some(Status::Unsure)
        } else if card.offline {
            Some(Status::Offline)
        } else {
            card.note.clone()
        }
    }

    fn in_flight(&self, asked: &Asked) -> bool {
        self.flights.iter().any(|f| f.asked.is(asked))
    }

    fn is_unsure(&self, asked: &Asked) -> bool {
        self.unsure.iter().any(|a| a.is(asked))
    }

    /// Its answer arrived or is on its way.
    fn is_out(&self, asked: &Asked) -> bool {
        self.answered.iter().any(|(a, _)| a.is(asked)) || self.in_flight(asked)
    }

    /// The panes that still wait for him, in order. One that asks on long after its answer is
    /// among them again.
    pub fn left(&self, world: &World, now: Instant) -> Vec<Waits> {
        let answered = self.answered.iter().filter(|a| !ignored(a, world, now));
        let waits = |place: &Place| {
            let asked = world.open.iter().find(|a| a.place.same_pane(place));
            let out = |a: &Asked| self.in_flight(a) || answered.clone().any(|(b, _)| b.is(a));
            (!asked.is_some_and(out)).then(|| Waits {
                place: place.clone(),
                asks: asked.is_some(),
            })
        };
        world.panes.iter().filter_map(waits).collect()
    }

    /// The questions still to answer, in order. One whose answer may have arrived comes last.
    fn queue(&self, world: &World) -> Vec<Asked> {
        let mut queue: Vec<_> = world
            .open
            .iter()
            .filter(|asked| !self.is_out(asked))
            .cloned()
            .collect();
        queue.sort_by_key(|asked| self.is_unsure(asked));
        queue
    }

    /// Opens the card on the first question `at` one of these places. False when there is none.
    pub fn open(&mut self, world: &World, at: impl Fn(&Place) -> bool, now: Instant) -> bool {
        self.alone = false;
        self.settle(world, now);
        let found = self.queue(world).into_iter().find(|a| at(&a.place));
        let Some(asked) = found else {
            return false;
        };
        self.show(asked, now);
        true
    }

    /// Shows what this pane asks, and nothing after it.
    pub fn open_alone(&mut self, world: &World, pane: &Place, now: Instant) -> bool {
        let shown = self.open(world, |place| place.same_pane(pane), now);
        self.alone = true;
        shown
    }

    /// The next question after this one, or the one before it.
    pub fn step(&mut self, world: &World, forward: bool, now: Instant) {
        let Some(card) = &self.card else { return };
        let queue = self.queue(world);
        let at = queue.iter().position(|a| a.is(&card.asked));
        let next = match (at, forward) {
            (Some(at), true) => (at + 1) % queue.len(),
            (Some(at), false) => (at + queue.len() - 1) % queue.len(),
            (None, _) => 0,
        };
        if let Some(asked) = queue.into_iter().nth(next).filter(|_| at != Some(next)) {
            self.show(asked, now);
        }
    }

    /// Closes the card and keeps what was typed.
    pub fn close(&mut self) -> bool {
        let Some(card) = self.card.take() else {
            return false;
        };
        self.keep(card);
        true
    }

    fn keep(&mut self, card: Card) {
        self.forget(&card.asked);
        if !card.reply.text.trim().is_empty() {
            self.drafts.push((card.asked, card.reply.text.clone()));
            let extra = self.drafts.len().saturating_sub(DRAFTS);
            self.drafts.drain(..extra);
        }
    }

    /// A draft follows the words it answers: the same question asked again keeps it.
    fn draft(&self, asked: &Asked) -> Option<usize> {
        self.drafts
            .iter()
            .position(|(a, _)| a.same_pane(asked) && a.question.text == asked.question.text)
    }

    fn forget(&mut self, asked: &Asked) {
        if let Some(at) = self.draft(asked) {
            self.drafts.remove(at);
        }
    }

    fn show(&mut self, asked: Asked, now: Instant) {
        if let Some(card) = self.card.take() {
            self.keep(card);
        }
        let draft = self.draft(&asked).map(|at| self.drafts.remove(at).1);
        self.card = Some(Card {
            reply: field(&draft.unwrap_or_default()),
            asked,
            ready: now + GUARD,
            missing: None,
            offline: false,
            note: None,
        });
    }

    fn advance(&mut self, world: &World, now: Instant) {
        let next = (!self.alone).then(|| self.queue(world).into_iter().next());
        match next.flatten() {
            Some(asked) => self.show(asked, now),
            None => {
                self.close();
            }
        }
    }

    /// An answer is remembered until its pane asks something else: a question that was hidden
    /// for a while, by a dialog or a lost connection, comes back as the same one.
    fn settle(&mut self, world: &World, now: Instant) {
        let late = self
            .answered
            .extract_if(.., |answered| ignored(answered, world, now));
        self.unsure.extend(late.map(|(asked, _)| asked));
        let last = |a: &Asked| !world.open.iter().any(|o| o.same_pane(a) && !o.is(a));
        self.answered.retain(|(a, _)| last(a));
        self.unsure.retain(last);
    }

    /// Follows the questions as they are now. Returns when to look again.
    pub fn sync(&mut self, world: &World, now: Instant) -> Option<Duration> {
        self.settle(world, now);
        let card = self.card.as_mut()?;
        if self.flights.iter().any(|f| f.asked.is(&card.asked)) {
            return None;
        }
        let host = card.asked.place.host;
        let open = world.open.iter().find(|a| a.same_pane(&card.asked));
        card.offline =
            world.offline.contains(&host) || open.is_none() && world.reading.contains(&host);
        if card.offline {
            card.missing = None;
            return None;
        }
        if let Some(open) = open {
            if open.question != card.asked.question {
                // What was typed stays in the field, under the question it would now answer.
                let same = card.asked.question.text == open.question.text;
                let typed = !card.reply.text.trim().is_empty();
                card.ready = now + GUARD;
                card.note = (typed && !same).then_some(Status::Changed);
            } else if card.note == Some(Status::Closed) {
                card.note = None;
            }
            card.asked = open.clone();
            card.missing = None;
            return None;
        }
        let since = *card.missing.get_or_insert(now);
        let gone = now.saturating_duration_since(since);
        if gone < SETTLE {
            return Some(SETTLE - gone);
        }
        if card.reply.text.trim().is_empty() {
            self.advance(world, now);
        } else {
            card.note = Some(Status::Closed);
        }
        None
    }

    /// Whether the card's question still waits in its pane, so that its row is where it belongs.
    pub fn waiting(&self) -> bool {
        self.card
            .as_ref()
            .is_some_and(|c| c.missing.is_none() && !c.offline && !self.in_flight(&c.asked))
    }

    /// Whether an answer to the card's question would go out now.
    pub fn answerable(&self) -> bool {
        self.card.as_ref().is_some_and(|c| c.missing.is_none())
            && matches!(
                self.status(),
                None | Some(Status::Changed | Status::NotSent(_))
            )
    }

    fn send(&mut self, text: String, now: Instant) -> Option<Send> {
        if !self.answerable() || self.card.as_ref()?.ready > now {
            return None;
        }
        let card = self.card.as_mut()?;
        card.note = None;
        self.next += 1;
        let send = Send {
            id: self.next,
            asked: card.asked.clone(),
            text,
        };
        self.flights.push(send.clone());
        Some(send)
    }

    /// Answers with choice `n`, counted from 1. Its number goes first, so a label can never be
    /// read as a command at the prompt.
    pub fn choose(&mut self, n: usize, now: Instant) -> Option<Send> {
        let choice = self
            .card
            .as_ref()?
            .asked
            .question
            .choices
            .get(n.checked_sub(1)?)?;
        let text = format!("{n}. {}", choice.label);
        self.send(text, now)
    }

    /// Answers with what was typed.
    pub fn submit(&mut self, now: Instant) -> Option<Send> {
        let text = self.card.as_ref()?.reply.text.trim().to_owned();
        if text.is_empty() {
            return None;
        }
        self.send(text, now)
    }

    /// How sending ended. Returns what the person must hear when the card no longer shows it.
    pub fn landed(
        &mut self,
        id: u64,
        sent: Sent,
        world: &World,
        now: Instant,
    ) -> Option<(Send, Sent)> {
        let at = self.flights.iter().position(|f| f.id == id)?;
        let send = self.flights.remove(at);
        let shown = self.card.as_ref().is_some_and(|c| c.asked.is(&send.asked));
        match &sent {
            Sent::Yes => {
                self.answered.push((send.asked.clone(), now));
                self.forget(&send.asked);
                if shown {
                    if let Some(card) = &mut self.card {
                        card.reply = field("");
                    }
                    self.advance(world, now);
                }
                return None;
            }
            Sent::No(why) => {
                // The card moves on to what the pane asks now, so it can't say it.
                if *why == Refused::Closed {
                    return Some((send, sent));
                }
                if shown && let Some(card) = &mut self.card {
                    card.note = Some(Status::NotSent(why.clone()));
                }
            }
            Sent::Unknown => self.unsure.push(send.asked.clone()),
        }
        (!shown).then_some((send, sent))
    }
}

#[cfg(test)]
#[path = "flow_tests.rs"]
mod tests;
