//! The question card: a program's question ([`questions`]) beside its sidebar row, answered with
//! one key or a typed reply while the terminal stays where it is.
//!
//! A question never opens the card on its own. The Answer waiting shortcut, the chip and a
//! press on the row do, and only then does the card take the keyboard. A waiting program with
//! no such question, such as a permission dialog, keeps the Answer Stack and its live terminal.
mod flow;
mod gallery;
pub(super) mod picture;
mod view;

use super::{
    activity::{blocks, waiting_block},
    navigation::Visit,
    notify::NoteTarget,
    terminal_search::PendingFind,
    workspace::{HostId, Workspace},
};
pub(super) use flow::{Asked, GUARD, Place, SETTLE, Waits, World};
use flow::{Flow, Send};
use gallery::Gallery;
use picture::Picture as Decoded;
use rex_rune::{
    connection::{
        HostCommand,
        activity::{ProgramState, statuses},
        questions::{Answer, Picture, Refused, Request, Sent, question},
    },
    settings::PageComment,
};
use rune::{Key, KeyEvent, Mods, Tx};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError, Weak},
    time::Instant,
};

pub(super) use gallery::content as pictures;
pub(super) use view::{bar, page_caps, pane_fill, row_fill, session_fill, view};

/// The card's reply field, which has the keyboard while the card is open.
pub(super) const FIELD: &str = "question-reply";

/// One picture of one report: the same path in a later question is read again.
type PictureKey = (HostId, String, Option<String>, String);
/// How many bytes all pictures may take before only those of this question and the next one stay.
const PICTURES: usize = 128 << 20;

enum Shot {
    /// The read of it counts for as long as this one is here.
    Loading(Arc<()>),
    Ready(Decoded),
    /// Not there, not a picture, or too large: its choice shows its words alone.
    Missing,
}

impl Shot {
    fn bytes(&self) -> usize {
        match self {
            Self::Ready(picture) => picture.bytes(),
            Self::Loading(_) | Self::Missing => 0,
        }
    }

    fn waits_for(&self, read: &Weak<()>) -> bool {
        matches!(self, Self::Loading(wanted) if Arc::downgrade(wanted).ptr_eq(read))
    }
}

impl From<Option<Decoded>> for Shot {
    fn from(read: Option<Decoded>) -> Self {
        read.map_or(Self::Missing, Self::Ready)
    }
}

#[derive(Default)]
pub struct QuestionCard {
    flow: Flow,
    /// The answers on their way, each with the comments on its page.
    replies: Vec<(u64, Vec<PageComment>, flume::Receiver<Sent>)>,
    pictures: HashMap<PictureKey, Shot>,
    /// How they show in Answer Stack.
    gallery: Gallery,
    /// Bring the row of the question on the card into view.
    reveal: bool,
    seat: Option<view::Seat>,
}

impl QuestionCard {
    pub fn is_open(&self) -> bool {
        self.flow.card().is_some()
    }

    pub(super) fn asked(&self) -> Option<&Asked> {
        self.flow.card().map(|card| &card.asked)
    }

    /// The pane whose question it shows.
    pub(super) fn place(&self) -> Option<&Place> {
        self.asked().map(|asked| &asked.place)
    }

    pub(super) fn comments_under_way(&self) -> impl Iterator<Item = &PageComment> {
        self.replies.iter().flat_map(|reply| &reply.1)
    }
}

/// While the sidebar is closed the card hangs under the chip, so a toolbar that shows on hover
/// stays out with it.
pub(super) fn holds_toolbar(s: &Workspace) -> bool {
    s.question_card.is_open() && !s.effective_sidebar_open() && !s.is_answer_stack_open()
}

impl Workspace {
    pub(super) fn questions(&self, now: Instant) -> World {
        let mut world = World::default();
        for host in &self.hosts {
            if !host.model.connected {
                world.offline.push(host.id);
            } else if host.model.activity_reading {
                world.reading.push(host.id);
            }
        }
        for (_, rows) in self.terminals_by_state(now) {
            for row in rows.iter().filter(|row| row.terminal.waiting()) {
                let tab = &row.terminal;
                let (asked, mut others) = self.asked_in(row.host, &tab.session, &tab.window);
                if asked.is_empty() && others.is_empty() {
                    // Its reports are still being read, and its terminal can answer meanwhile.
                    let model = &self.hosts[row.host].model;
                    let shown = model.window_in(&tab.session, Some(&tab.window));
                    others.extend(shown.and_then(|shown| waiting_block(model, shown)));
                }
                world.panes.extend(asked.iter().map(|a| a.place.clone()));
                world.panes.extend(others.into_iter().map(|block| Place {
                    host: self.hosts[row.host].id,
                    session: tab.session.clone(),
                    window: tab.window.clone(),
                    block,
                }));
                let working = asked
                    .iter()
                    .filter(|a| self.works(row.host, &a.place.block));
                world.working.extend(working.map(|a| a.place.clone()));
                world.open.extend(asked);
            }
        }
        world
    }

    /// Whether a program in this pane works, beside what it asks.
    pub(super) fn works(&self, host: usize, block: &str) -> bool {
        let records = self.hosts[host].model.activity.get(block);
        records.is_some_and(|r| statuses(r).any(|r| r.state == ProgramState::Working))
    }

    /// What the panes of a tab ask that the card can answer, the question its row shows first,
    /// and those that wait on something only their terminal can answer.
    fn asked_in(
        &self,
        host: usize,
        session: &str,
        window: &str,
    ) -> (Vec<flow::Asked>, Vec<String>) {
        let host = &self.hosts[host];
        let (mut asked, mut others) = (Vec::new(), Vec::new());
        let Some(tab) = host.model.window_in(session, Some(window)) else {
            return (asked, others);
        };
        let first = waiting_block(&host.model, tab);
        let mut panes: Vec<&str> = blocks(tab).collect();
        panes.sort_by_key(|block| first.as_deref() != Some(block));
        for block in panes {
            let Some(records) = host.model.activity.get(block) else {
                continue;
            };
            // After a reconnect a report can come before the ones the pane made earlier, such
            // as a dialog that would take the answer.
            if host.model.activity_reading && !host.model.status_read.contains(block) {
                continue;
            }
            if let Some(question) = question(records) {
                let place = Place {
                    host: host.id,
                    session: session.into(),
                    window: window.into(),
                    block: block.into(),
                };
                asked.push(flow::Asked { place, question });
            } else if statuses(records).any(|r| r.state == ProgramState::Blocked) {
                others.push(block.into());
            }
        }
        (asked, others)
    }

    /// The panes under Needs you that still wait for him, in the sidebar's order.
    pub(super) fn waiting_panes(&self, now: Instant) -> Vec<Waits> {
        self.waiting_in(&self.questions(now), now)
    }

    pub(super) fn waiting_in(&self, world: &World, now: Instant) -> Vec<Waits> {
        self.question_card.flow.left(world, now)
    }

    /// Shows what this pane asks in Answer Stack's bar. False when only its terminal can answer.
    pub(super) fn ask_in_bar(&mut self, pane: &Place, tx: &mut Tx) -> bool {
        let now = Instant::now();
        let world = self.questions(now);
        let asks = self.question_card.flow.open_alone(&world, pane, now);
        if asks {
            self.question_shown(tx);
        }
        asks
    }

    /// A press on a tab's row: its question on the card, or false when the press means the tab,
    /// as it does while the card already shows this question.
    pub(super) fn open_question_at(
        &mut self,
        host: usize,
        session: &str,
        window: &str,
        tx: &mut Tx,
    ) -> bool {
        let id = self.hosts[host].id;
        let tab = |p: &Place| p.host == id && p.session == session && p.window == window;
        self.press_question(tab, tx)
    }

    /// The same for a pane's row in Activity, where a tab has a row for each of its panes.
    pub(super) fn open_question_in(&mut self, host: HostId, block: &str, tx: &mut Tx) -> bool {
        self.press_question(|p| p.host == host && p.block == block, tx)
    }

    /// The same for a session's row, which says that a tab waits only while the toolbar has the
    /// tabs and another session is on screen.
    pub(super) fn open_question_of(&mut self, host: usize, session: &str, tx: &mut Tx) -> bool {
        let id = self.hosts[host].id;
        let on_screen = !self.slots.in_workspace()
            && host == self.active
            && self.model().selected.as_deref() == Some(session);
        let says = !self.settings.vertical_tabs && !on_screen;
        self.press_question(|p| says && p.host == id && p.session == session, tx)
    }

    fn press_question(&mut self, at: impl Fn(&Place) -> bool, tx: &mut Tx) -> bool {
        !self.question_at(&at) && self.open_question_where(at, tx) || {
            self.close_question(tx);
            false
        }
    }

    fn open_question_where(&mut self, at: impl Fn(&Place) -> bool, tx: &mut Tx) -> bool {
        if self.is_prompt_open() || self.recording().is_some() {
            return false;
        }
        if self.is_answer_stack_open() {
            self.close_overlay(tx);
        }
        let now = Instant::now();
        let world = self.questions(now);
        if !self.question_card.flow.open(&world, at, now) {
            return false;
        }
        if self.panel.is_some() {
            self.close_panel(tx);
        }
        self.close_overlay(tx);
        self.prepare_overlay(tx);
        self.question_shown(tx);
        true
    }

    /// The keyboard goes back to the terminal that had it.
    pub(super) fn close_question(&mut self, tx: &mut Tx) -> bool {
        if self.is_answer_stack_open() {
            self.close_overlay(tx);
            return true;
        }
        self.put_question_away(tx)
    }

    /// Takes the question off the screen, and keeps what was typed.
    pub(super) fn put_question_away(&mut self, tx: &mut Tx) -> bool {
        let closed = self.question_card.flow.close();
        if closed {
            self.question_closed(tx);
        }
        closed
    }

    fn question_closed(&mut self, tx: &mut Tx) {
        self.question_card.seat = None;
        self.page_follows_question();
        self.leave_bar(tx);
    }

    pub(super) fn enter_bar(&self, tx: &mut Tx) {
        tx.focus(FIELD, false);
    }

    /// Gives the keyboard back to the terminal.
    pub(super) fn leave_bar(&self, tx: &mut Tx) {
        if tx.focus_within(FIELD) {
            tx.blur();
        }
        if self.option_choice && self.panel.is_none() {
            tx.focus(super::input::TERMINAL_FOCUS, false);
        }
    }

    pub(super) fn step_question(&mut self, forward: bool, tx: &mut Tx) -> bool {
        if self.is_answer_stack_open() {
            self.go_on(forward, GUARD, tx);
            return true;
        }
        if !self.question_card.is_open() {
            return false;
        }
        let now = Instant::now();
        let world = self.questions(now);
        self.question_card.flow.step(&world, forward, now);
        self.question_shown(tx);
        true
    }

    /// Whether the card shows a question from here.
    fn question_at(&self, at: impl Fn(&Place) -> bool) -> bool {
        let card = self.question_card.flow.card();
        card.is_some_and(|c| at(&c.asked.place))
    }

    fn question_shown(&mut self, tx: &mut Tx) {
        self.question_card.reveal = !self.is_answer_stack_open();
        // What couldn't be read when it loaded ahead may be there by now.
        let pictures = &mut self.question_card.pictures;
        pictures.retain(|_, shot| !matches!(shot, Shot::Missing));
        self.read_pictures(self.question_card.asked().cloned());
        self.page_follows_question();
        // A program that changes its question doesn't take the terminal he types in from him.
        if self.types_in_answer_stack() {
            return self.put_pictures_aside();
        }
        self.question_card.gallery = Gallery::All;
        if !self.page.is_shown() {
            self.enter_bar(tx);
        }
    }

    fn open_terminal_of_question(&mut self, tx: &mut Tx) {
        let Some(card) = self.question_card.flow.card() else {
            return;
        };
        let place = card.asked.place.clone();
        self.close_question(tx);
        let visit = Visit {
            host: place.host,
            session: place.session.clone(),
            window: Some(place.window.clone()),
        };
        if self.slots.in_workspace() {
            self.choose_slot(self.slots.focused, visit, tx);
        } else {
            self.observe_navigation();
            self.navigate_to(visit, tx);
        }
        let tab = NoteTarget {
            host: place.host,
            session: place.session,
            window: Some(place.window),
        };
        self.pending_find = Some(PendingFind::new(tab, place.block, None));
    }

    fn choose_answer(&mut self, n: usize, tx: &mut Tx) {
        if self.answer_stack_takes_keys(tx) {
            let send = self.question_card.flow.choose(n, Instant::now());
            self.send_answer(send, tx);
        }
    }

    fn submit_reply(&mut self, tx: &mut Tx) {
        let send = self.question_card.flow.submit(Instant::now());
        self.send_answer(send, tx);
    }

    fn paste_into_reply(&mut self, tx: &mut Tx) {
        let place = self.question_card.place().cloned();
        tx.read_clipboard(move |s: &mut Self, content, _| {
            let flow = &mut s.question_card.flow;
            let here = flow.card().map(|card| &card.asked.place) == place.as_ref();
            if here && flow.status() != Some(flow::Status::Sending) {
                flow.reply_mut().paste(content.text());
            }
        });
    }

    /// Sends it, and in Answer Stack goes on to the next pane without waiting for the program.
    fn send_answer(&mut self, send: Option<Send>, tx: &mut Tx) {
        if let Some(send) = send {
            self.hand_over(send);
            self.go_on(true, GUARD, tx);
        }
    }

    fn hand_over(&mut self, mut send: Send) {
        let (behind, comments) = self.comments_to_send(&send.asked);
        send.text += &behind;
        // Before anything can fail, so an answer that goes nowhere still ends.
        let (reply, receiver) = flume::bounded(1);
        self.question_card
            .replies
            .push((send.id, comments, receiver));
        let Some(host) = self.host_index(send.asked.place.host) else {
            return;
        };
        let request = Request::Answer(Answer {
            session: send.asked.place.session,
            block: send.asked.place.block,
            question: send.asked.question,
            text: send.text,
            reply,
        });
        self.send(host, HostCommand::Question(Box::new(request)));
    }

    /// Reads the pictures of the question that he gets to next before he does, as its page is, and
    /// lets go of those he doesn't come back to.
    pub(super) fn keep_pictures(&mut self, world: &World, next: Option<&Place>) {
        let next = world.open.iter().find(|asked| Some(&asked.place) == next);
        let next = next.filter(|asked| pictures_of(asked).next().is_some());
        if self.question_card.pictures.is_empty() && next.is_none() {
            return;
        }
        let near: Vec<Asked> = self
            .question_card
            .asked()
            .into_iter()
            .chain(next)
            .cloned()
            .collect();
        let pictures = &self.question_card.pictures;
        let bytes: usize = pictures.values().map(Shot::bytes).sum();
        let others = self.is_answer_stack_open() && bytes <= PICTURES;
        self.question_card.pictures.retain(|key, _| {
            near.iter().any(|asked| names(asked, key))
                || others && world.open.iter().any(|asked| names(asked, key))
        });
        self.read_pictures(near);
    }

    fn read_pictures(&mut self, of: impl IntoIterator<Item = Asked>) {
        for asked in of {
            for key in pictures_of(&asked) {
                if self.question_card.pictures.contains_key(&key) {
                    continue;
                }
                let wanted = Arc::new(());
                let read = Arc::downgrade(&wanted);
                let this = read.clone();
                self.question_card
                    .pictures
                    .insert(key.clone(), Shot::Loading(wanted));
                self.read_file(
                    (key.0, asked.place.session.clone(), key.1.clone()),
                    (None, key.3.clone()),
                    move |bytes| {
                        // One at a time, so large ones don't all take their memory at once.
                        static TURN: Mutex<()> = Mutex::new(());
                        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
                        let wanted = read.strong_count() > 0;
                        wanted.then(|| picture::decode(&bytes)).flatten()
                    },
                    move |s, shot| {
                        // One that he didn't come back to is gone, or is read again.
                        let slot = s.question_card.pictures.get_mut(&key);
                        if let Some(slot) = slot.filter(|slot| slot.waits_for(&this)) {
                            *slot = shot.flatten().into();
                        }
                    },
                );
            }
        }
    }

    #[cfg(test)]
    pub(super) fn pictures_loaded(&self) -> usize {
        let shots = self.question_card.pictures.values();
        shots.filter(|shot| matches!(shot, Shot::Ready(_))).count()
    }

    /// Reads a file that a pane names on its host, in its [`Picture::folder`], and hands `then`
    /// what `decode` makes of it, or none when it can't be read. Reading waits on the host and
    /// decoding on the file: neither holds up a frame.
    pub(super) fn read_file<T: std::marker::Send + 'static>(
        &mut self,
        (host, session, block): (HostId, String, String),
        (folder, path): (Option<String>, String),
        decode: impl FnOnce(Vec<u8>) -> T + std::marker::Send + 'static,
        then: impl FnOnce(&mut Self, Option<T>) + std::marker::Send + 'static,
    ) {
        let Some(host) = self.host_index(host) else {
            return then(self, None);
        };
        let (reply, receiver) = flume::bounded(1);
        let request = Request::Picture(Picture {
            session,
            block,
            folder,
            path,
            reply,
        });
        self.send(host, HostCommand::Question(Box::new(request)));
        let handle = self.handle.clone();
        // A thread that can't start leaves the file loading, which shows no more than its place.
        let _ = std::thread::Builder::new()
            .name("question-file".into())
            .spawn(move || {
                let bytes = receiver.recv().ok().and_then(Result::ok);
                let made = bytes.map(decode);
                handle.update(move |s: &mut Self, _| then(s, made));
            });
    }

    fn shot(&self, place: &Place, stamp: &Option<String>, path: &str) -> Option<&Shot> {
        let key = (
            place.host,
            place.block.clone(),
            stamp.clone(),
            path.to_owned(),
        );
        self.question_card.pictures.get(&key)
    }

    /// Follows the questions and the answers on their way: on a host's wake, and each frame
    /// that may be due.
    pub(super) fn sync_question(&mut self, tx: &mut Tx) -> bool {
        let now = Instant::now();
        self.keep_comments(now, tx);
        if self.question_card.replies.is_empty() && !self.question_card.is_open() {
            return false;
        }
        let world = self.questions(now);
        let before = (self.shown_question(), self.question_card.flow.status());
        let mut landed = Vec::new();
        self.question_card
            .replies
            .retain_mut(|(id, comments, receiver)| {
                let sent = match receiver.try_recv() {
                    Ok(sent) => sent,
                    Err(flume::TryRecvError::Empty) => return true,
                    // The worker ended with it under way.
                    Err(flume::TryRecvError::Disconnected) => Sent::Unknown,
                };
                landed.push((*id, std::mem::take(comments), sent));
                false
            });
        for (id, comments, sent) in landed {
            if !matches!(sent, Sent::No(_)) {
                self.typed_into_terminal();
            }
            if sent == Sent::Yes {
                self.comments_sent(&comments);
            }
            if let Some((send, sent)) = self.question_card.flow.landed(id, sent, &world, now) {
                self.warn(unsent(&send, &sent));
            }
        }
        if let Some(later) = self.question_card.flow.sync(&world, now) {
            tx.wake_after(later);
        }
        let after = (self.shown_question(), self.question_card.flow.status());
        if after.0.is_some() && before.0 != after.0 {
            self.question_shown(tx);
        } else if after.0.is_none() && before.0.is_some() {
            self.question_closed(tx);
        }
        before != after
    }

    fn shown_question(&self) -> Option<flow::Asked> {
        self.question_card.flow.card().map(|c| c.asked.clone())
    }

    pub(super) fn poll_question(&mut self, tx: &mut Tx) -> bool {
        let mut changed = self.sync_question(tx);
        changed |= self.sync_round(tx);
        if !self.question_card.is_open() {
            return changed;
        }
        if std::mem::take(&mut self.question_card.reveal) {
            for row in view::row_keys(self) {
                tx.scroll_into_view(row);
            }
        }
        // Over a page the bar has the keyboard only after a click into its reply.
        if self.page.is_shown() {
            return changed;
        }
        // A dialog over the card has the keyboard until it closes.
        if self.panel.is_none() && !tx.focus_within(FIELD) && !self.types_in_answer_stack() {
            self.enter_bar(tx);
        }
        changed
    }
}

/// The pictures that its choices name.
fn pictures_of(asked: &Asked) -> impl Iterator<Item = PictureKey> {
    let (place, question) = (&asked.place, &asked.question);
    let paths = question.choices.iter().filter_map(|c| c.picture.clone());
    paths.map(|path| {
        (
            place.host,
            place.block.clone(),
            question.stamp.clone(),
            path,
        )
    })
}

fn names(asked: &Asked, (host, block, stamp, path): &PictureKey) -> bool {
    let (place, question) = (&asked.place, &asked.question);
    (place.host, &place.block, &question.stamp) == (*host, block, stamp)
        && question
            .choices
            .iter()
            .any(|c| c.picture.as_ref() == Some(path))
}

fn unsent(send: &Send, sent: &Sent) -> String {
    let question = &send.asked.question.text;
    match sent {
        Sent::No(Refused::Closed) => {
            format!("Your answer wasn't sent because the question had closed: {question}")
        }
        Sent::No(_) => format!("Your answer wasn't sent. Try again: {question}"),
        _ => format!("Your answer may not have arrived. Check the terminal: {question}"),
    }
}

/// Every key while the card is open. What the card has no use for goes to the reply field, and
/// nothing to a terminal.
pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let primary = super::platform::keys::primary(ev.mods);
    let bare = ev.mods == Mods::default();
    // Shift types the digits of some layouts.
    let typed = Mods {
        shift: false,
        ..ev.mods
    } == Mods::default();
    let card = s.question_card.flow.card();
    // A page keeps the keyboard out of the reply, whatever that has already.
    let empty =
        s.question_card.flow.reply_is_empty() || s.page.is_shown() && !tx.focus_within(FIELD);
    let choices = card.map_or(0, |c| c.asked.question.choices.len());
    s.last_keypress = Some(Instant::now());
    if s.is_answer_stack_open() {
        if super::input::overlay_key(s, ev, tx, None) {
            return true;
        }
        let goes = matches!(ev.key, Key::Tab | Key::Escape);
        if !goes && !s.answer_stack_takes_keys(tx) {
            super::input::consume_key(s, ev, tx);
            return true;
        }
    }
    if tx.key_repeat() && matches!(ev.key, Key::Enter | Key::Escape) {
        return true;
    }
    if gallery::key(s, ev, empty, tx) {
        return true;
    }
    match &ev.key {
        // In Answer Stack it is [`Workspace::switch_view`].
        Key::Command('r') if primary && !s.is_answer_stack_open() && s.view_action().is_some() => {
            super::input::consume_key(s, ev, tx);
            s.open_answer_stack(tx);
            return true;
        }
        Key::Escape if bare => {
            super::input::consume_key(s, ev, tx);
            s.close_question(tx);
            return true;
        }
        Key::Enter if primary => {
            super::input::consume_key(s, ev, tx);
            s.open_terminal_of_question(tx);
            return true;
        }
        Key::Enter if bare => {
            super::input::consume_key(s, ev, tx);
            s.submit_reply(tx);
            return true;
        }
        Key::Text(digit) if typed && empty => {
            let n = digit.parse().ok();
            if let Some(n) = n.filter(|n| (1..=choices).contains(n)) {
                super::input::consume_key(s, ev, tx);
                if !tx.key_repeat() {
                    s.choose_answer(n, tx);
                }
                return true;
            }
        }
        // As in a terminal. The field takes Ctrl V itself.
        Key::Command('v') if ev.mods.ctrl && ev.mods.shift && tx.focus_within(FIELD) => {
            super::input::consume_key(s, ev, tx);
            s.paste_into_reply(tx);
            return true;
        }
        Key::Tab => {
            super::input::consume_key(s, ev, tx);
            s.step_question(!ev.mods.shift, tx);
            return true;
        }
        // What is asked scrolls in a low window. The arrows are the reply's once it has text.
        Key::PageUp | Key::PageDown | Key::Up | Key::Down
            if bare && (empty || matches!(ev.key, Key::PageUp | Key::PageDown)) =>
        {
            super::input::consume_key(s, ev, tx);
            let down = matches!(ev.key, Key::Down | Key::PageDown);
            tx.scroll_page(view::ASKED, if down { 1 } else { -1 });
            return true;
        }
        _ => {}
    }
    super::input::global_key(s, ev, tx)
}
