//! The question card: a program's question ([`questions`]) in Answer Stack, answered with one key or
//! a typed reply below the pane that asks.
//!
//! A question never opens on its own. The shortcut of Answer Stack, the chip and the button on its
//! row do, and only then does the reply take the keyboard. A press on the row goes to the terminal. A waiting program with no such
//! question, such as a permission dialog, shows its live terminal alone.
mod flow;
mod gallery;
pub(super) mod picture;
mod view;

use super::{
    activity::{blocks, waiting_block},
    spoken::Press,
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
pub(super) use view::{bar, page_caps};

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

/// An answer on its way, with the comments and the voice notes that it took along.
struct Reply {
    id: u64,
    comments: Vec<PageComment>,
    recordings: Vec<u64>,
    receiver: flume::Receiver<Sent>,
}

#[derive(Default)]
pub struct QuestionCard {
    flow: Flow,
    /// The answers on their way.
    replies: Vec<Reply>,
    pictures: HashMap<PictureKey, Shot>,
    gallery: Gallery,
}

impl QuestionCard {
    pub(super) fn card(&self) -> Option<&flow::Card> {
        self.flow.card()
    }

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
        self.replies.iter().flat_map(|reply| &reply.comments)
    }

    pub(super) fn reply_text(&self) -> &str {
        self.flow.card().map_or("", |card| &card.reply.text)
    }

    pub(super) fn recordings_under_way(&self) -> impl Iterator<Item = u64> {
        let replies = self.replies.iter();
        replies.flat_map(|reply| reply.recordings.iter().copied())
    }
}

impl Workspace {
    pub(super) fn questions(&self, now: Instant) -> World {
        let mut world = World::default();
        for host in &self.hosts {
            if !host.model.connected {
                world.offline.push(host.id);
            } else if host.model.activity_reading || host.model.names_reading {
                world.reading.push(host.id);
            }
        }
        for (_, rows) in self.sidebar_sections(now) {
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
            if let Some(question) = question(&host.model, block) {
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
        let asks = self.question_card.flow.open(&world, pane, now);
        if asks {
            self.question_shown(tx);
        }
        asks
    }

    /// Opens Answer Stack on a waiting tab, as the button on its row does. Just after an answer
    /// the row still waits but nothing is left to answer, and then this goes to the terminal.
    pub(super) fn answer_tab(&mut self, host: usize, session: &str, window: &str, tx: &mut Tx) {
        self.usage_log.action("row.answer", "pointer");
        let id = self.hosts[host].id;
        let left = self.waiting_panes(Instant::now());
        let tab = |p: &Place| p.host == id && p.session == session && p.window == window;
        if let Some(at) = left.iter().position(|w| tab(&w.place)) {
            self.open_round(&left, at, tx);
        } else {
            self.select_window(host, session.into(), window.into(), tx);
        }
    }

    /// Takes the question off the screen, and keeps what was typed.
    pub(super) fn put_question_away(&mut self, tx: &mut Tx) {
        if self.question_card.flow.close() {
            self.question_closed(tx);
        }
    }

    fn question_closed(&mut self, tx: &mut Tx) {
        self.leave_spot();
        self.end_recording();
        self.forget_press();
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

    fn question_shown(&mut self, tx: &mut Tx) {
        self.leave_spot();
        self.end_recording();
        self.forget_press();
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
        if self.has_pictures() {
            self.page_after_pictures();
        }
        self.enter_bar(tx);
    }

    fn choose_answer(&mut self, n: usize, tx: &mut Tx) {
        if self.answer_stack_takes_keys(tx) {
            self.press_answer(Press::Choice(n), tx);
        }
    }

    /// Answers now, or once his voice notes are ready to go along.
    pub(super) fn press_answer(&mut self, press: Press, tx: &mut Tx) {
        let now = Instant::now();
        if !self.question_card.flow.takes(now) || self.waits_for_voice(press) {
            return;
        }
        let (send, by) = match press {
            Press::Choice(n) => (self.question_card.flow.choose(n, now), "choice"),
            Press::Reply => {
                let along = self.comments_waiting() > 0 || self.reply_is_spoken();
                (self.question_card.flow.submit(along, now), "reply")
            }
        };
        self.send_answer(send, by, tx);
    }

    fn submit_reply(&mut self, tx: &mut Tx) {
        self.press_answer(Press::Reply, tx);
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

    /// Sends it and goes on to the next pane without waiting for the program.
    fn send_answer(&mut self, send: Option<Send>, by: &'static str, tx: &mut Tx) {
        if let Some(send) = send {
            self.leaves_by(by);
            self.hand_over(send);
            self.go_on(true, GUARD, tx);
        }
    }

    fn hand_over(&mut self, send: Send) {
        let along = self.along(&send.asked, &send.text);
        self.answers_with(along.comments.len(), along.recordings.len());
        // Before anything can fail, so an answer that goes nowhere still ends.
        let (reply, receiver) = flume::bounded(1);
        self.question_card.replies.push(Reply {
            id: send.id,
            comments: along.comments,
            recordings: along.recordings,
            receiver,
        });
        let place = send.asked.place;
        let Some(host) = self.host_index(place.host) else {
            return;
        };
        let request = Request::Answer(Answer {
            session: place.session.clone(),
            block: place.block.clone(),
            question: send.asked.question,
            text: along.text,
            reply,
        });
        let answer = HostCommand::Question(Box::new(request));
        if along.files.is_empty() {
            return self.send(host, answer);
        }
        // Rex types their paths into the prompt, and the answer goes behind them.
        let handle = self.handle.clone();
        let then = move |s: &mut Self, _: &mut Tx| {
            if let Some(host) = s.host_index(place.host) {
                s.send(host, answer);
            }
        };
        let upload = HostCommand::Upload {
            session: place.session,
            block: place.block,
            files: along.files,
            on_paste: Some(Box::new(move || handle.update(then))),
        };
        self.send(host, upload);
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
                            // One read ahead belongs to the next question.
                            let card = &s.question_card;
                            let its = card.asked().is_some_and(|asked| names(asked, &key));
                            if its && card.gallery != Gallery::Aside && !s.has_pictures() {
                                s.page_without_pictures();
                            }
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
        let mut waiting = Vec::new();
        for reply in std::mem::take(&mut self.question_card.replies) {
            match reply.receiver.try_recv() {
                Ok(sent) => landed.push((reply, sent)),
                Err(flume::TryRecvError::Empty) => waiting.push(reply),
                // The worker ended with it under way.
                Err(flume::TryRecvError::Disconnected) => landed.push((reply, Sent::Unknown)),
            }
        }
        self.question_card.replies = waiting;
        for (reply, sent) in landed {
            if !matches!(sent, Sent::No(_)) {
                self.typed_into_terminal();
            }
            if sent == Sent::Yes {
                self.comments_sent(&reply.comments);
                self.spoken.drop_sent(&reply.recordings);
            }
            if let Some((send, sent)) = self.question_card.flow.landed(reply.id, sent, now) {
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
        let mut changed = self.sync_question(tx) | self.tick_recording(tx);
        changed |= self.sync_round(tx);
        if !self.question_card.is_open() {
            return changed;
        }
        // A dialog over it has the keyboard until it closes, and so has a field of the page.
        let away = self.panel.is_some() || self.page.takes_typing(tx);
        if !away && !tx.focus_within(FIELD) && !self.types_in_answer_stack() {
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

/// Every key while the reply has the keyboard. The page takes its own before the reply is edited.
fn reply_key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    s.page.takes_keys() && super::page::key(s, ev, tx) || key(s, ev, tx)
}

/// Every key while a question shows. What it has no use for goes to the reply field, and nothing
/// to a terminal.
pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let bare = ev.mods == Mods::default();
    // Shift types the digits of some layouts.
    let typed = Mods {
        shift: false,
        ..ev.mods
    } == Mods::default();
    let card = s.question_card.flow.card();
    let empty = s.question_card.flow.reply_is_empty();
    let choices = card.map_or(0, |c| c.asked.question.choices.len());
    s.last_keypress = Some(Instant::now());
    // What is selected in the reply, before the terminal's own copy takes the key.
    let selected = card.map_or(String::new(), |c| c.reply.selected().into());
    let copies = super::platform::keys::primary(ev.mods) || ev.mods.ctrl && ev.mods.shift;
    if ev.key == Key::Command('c') && copies && !selected.is_empty() {
        super::input::consume_key(s, ev, tx);
        tx.copy(selected);
        return true;
    }
    if super::spoken::key(s, ev, tx) {
        return true;
    }
    let comments = ev.key == Key::Command('k') && super::platform::keys::primary(ev.mods);
    if comments && !ev.mods.shift && s.shows_pictures() {
        super::input::consume_key(s, ev, tx);
        s.point_at_pictures();
        return true;
    }
    if super::input::overlay_key(s, ev, tx, None) {
        return true;
    }
    let goes = matches!(ev.key, Key::Tab | Key::Escape);
    if !goes && !s.answer_stack_takes_keys(tx) {
        super::input::consume_key(s, ev, tx);
        return true;
    }
    if tx.key_repeat() && matches!(ev.key, Key::Enter | Key::Escape) {
        return true;
    }
    if gallery::key(s, ev, empty, tx) {
        return true;
    }
    match &ev.key {
        Key::Escape if bare => {
            super::input::consume_key(s, ev, tx);
            s.close_overlay(tx);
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
            s.answer_stack_step(if ev.mods.shift { -1 } else { 1 }, tx);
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
