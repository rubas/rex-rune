//! The review behind a question, over the terminal in place of a web page: its changes one at a
//! time with a large picture before and after, a comment on each, and the question's choices.
//! It answers through the card, and the comments go along as part of that one answer.
//!
//! Its file is read with the question, so the review opens at once. When that fails the card
//! says so and stays as it is: the review only ever adds to the question.
use super::{FIELD, Shot, flow::Asked, picture};
use crate::app::workspace::{HostId, Workspace};
use anyhow::{Result, anyhow};
use rex_rune::{
    connection::questions::{
        names_review,
        review::{self as file, Side},
    },
    settings::ReviewComment,
};
use rune::{Key, KeyEvent, Pixels, TextEdit, Tx};
use rune_kit::{ZoomPan, zoom_pan::ZoomPanView};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

mod comments;
mod view;
pub(in crate::app) use view::view;

/// The comment on the change that shows, which has the keyboard only while it is written.
const COMMENT: &str = "review-comment";
/// A whole screen or a phone's, pixel for pixel.
const KEEP: [u32; 2] = [4096, 4096];
/// How long a comment may wait to be saved while more of it comes.
const SAVE: Duration = Duration::from_secs(1);

/// Which review: the pane that asked, and the file it named.
#[derive(Clone, PartialEq, Eq)]
struct Of {
    host: HostId,
    block: String,
    path: String,
}

enum File {
    Loading,
    Ready(file::Review),
    /// Not there, or not a review, in words for the card.
    Missing(String),
}

pub(super) struct Review {
    of: Of,
    /// The report that named it: the same file in a later one is read again.
    stamp: Option<String>,
    file: File,
    /// The file is the one that this report named. Until it is read, the one before it stays, as
    /// he may be writing on it, but takes no answer.
    current: bool,
    pictures: HashMap<String, Shot>,
    at: usize,
    before: bool,
}

#[derive(Default)]
pub(super) struct Reviews {
    /// The review of the question that was last on the card.
    last: Option<Review>,
    pub(super) open: bool,
    writing: bool,
    /// The comment on the change that shows. The settings hold them all.
    comment: TextEdit,
    /// The picture alone, over the whole window.
    full: bool,
    zoom: ZoomPan,
    /// Since when a comment waits to be saved.
    unsaved: Option<Instant>,
    gone: comments::Gone,
}

impl Of {
    fn new(asked: &Asked) -> Option<Self> {
        Some(Self {
            host: asked.place.host,
            block: asked.place.block.clone(),
            path: asked.question.review.clone()?,
        })
    }
}

impl Review {
    fn changes(&self) -> &[file::Change] {
        match &self.file {
            File::Ready(review) => &review.changes,
            _ => &[],
        }
    }

    fn change(&self) -> Option<&file::Change> {
        self.changes().get(self.at)
    }

    /// The side that shows. A change without a before has only its after.
    fn side(&self) -> Option<&Side> {
        let change = self.change()?;
        let before = change.before.as_ref().filter(|_| self.before);
        Some(before.unwrap_or(&change.after))
    }

    /// The pictures of the change that shows, and of the ones beside it, so a step shows the
    /// next at once.
    fn near(&self) -> Vec<String> {
        let near = [Some(self.at), Some(self.at + 1), self.at.checked_sub(1)];
        let changes = near.into_iter().flatten();
        let changes = changes.filter_map(|at| self.changes().get(at));
        let sides = changes.flat_map(|change| [Some(&change.after), change.before.as_ref()]);
        sides.flatten().map(|side| side.picture.clone()).collect()
    }

    fn picture(&self) -> Option<&Pixels> {
        match self.pictures.get(&self.side()?.picture)? {
            Shot::Ready(pixels) => Some(pixels),
            _ => None,
        }
    }
}

impl Reviews {
    /// Once the question is no longer on the card, only its place in the review stays.
    pub(super) fn rest(&mut self) {
        if let Some(review) = &mut self.last {
            review.pictures.clear();
        }
    }

    fn read(&mut self, of: &Of, stamp: &Option<String>) -> Option<&mut Review> {
        let review = self.last.as_mut()?;
        (review.of == *of && review.stamp == *stamp).then_some(review)
    }
}

impl Workspace {
    /// The review of the card's question.
    pub(super) fn review(&self) -> Option<&Review> {
        let of = Of::new(&self.question_card.flow.card()?.asked)?;
        let last = self.question_card.reviews.last.as_ref();
        last.filter(|review| review.of == of)
    }

    fn review_mut(&mut self) -> Option<&mut Review> {
        self.review()?;
        self.question_card.reviews.last.as_mut()
    }

    /// Whether it is over the terminal, in place of the card.
    pub(super) fn reviewing(&self) -> bool {
        self.question_card.reviews.open
            && self
                .review()
                .is_some_and(|r| matches!(r.file, File::Ready(_)))
    }

    /// Whether the review shows what the question names now.
    pub(super) fn review_current(&self) -> bool {
        self.review().is_some_and(|review| review.current)
    }

    /// What the card offers to do with the review of its question.
    pub(super) fn review_action(&self) -> Option<&'static str> {
        Some(match self.review()?.file {
            File::Loading if self.question_card.reviews.open => "Opening review",
            File::Missing(_) => "Try the review again",
            _ => "Open review",
        })
    }

    /// Why the review of the card's question can't be shown.
    pub(super) fn review_missing(&self) -> Option<&str> {
        match &self.review()?.file {
            File::Missing(why) => Some(why),
            _ => None,
        }
    }

    /// Reads the review of the card's question, unless that is done.
    pub(super) fn read_review(&mut self) {
        let Some(asked) = self.question_card.flow.card().map(|c| c.asked.clone()) else {
            return;
        };
        let Some(of) = Of::new(&asked) else {
            return;
        };
        let stamp = asked.question.stamp;
        let reviews = &mut self.question_card.reviews;
        if let Some(review) = reviews.last.as_mut().filter(|r| r.of == of) {
            if review.stamp == stamp && !matches!(review.file, File::Missing(_)) {
                // A picture that wasn't there may be by now.
                review
                    .pictures
                    .retain(|_, shot| !matches!(shot, Shot::Missing));
                return self.read_review_pictures();
            }
            review.stamp.clone_from(&stamp);
            review.current = false;
            review.pictures.clear();
            if matches!(review.file, File::Missing(_)) {
                review.file = File::Loading;
            }
        } else {
            reviews.last = Some(Review {
                of: of.clone(),
                stamp: stamp.clone(),
                file: File::Loading,
                current: false,
                pictures: HashMap::new(),
                at: 0,
                before: false,
            });
        }
        let path = of.path.clone();
        self.read_file(
            &asked.place,
            of.path.clone(),
            move |bytes| file::parse(&bytes, &path),
            move |s, read| s.review_read(&of, &stamp, read),
        );
    }

    fn review_read(&mut self, of: &Of, stamp: &Option<String>, read: Option<Result<file::Review>>) {
        // The file may have changed under what he writes.
        let now = Instant::now();
        self.store_comment(now);
        let host = self.host_index(of.host);
        let host = host.map_or("its server", |host| &self.settings.hosts[host].label);
        let unread = || anyhow!("We couldn't read {} on {host}.", file::name(&of.path));
        let shown = self.reviewing();
        let reviews = &mut self.question_card.reviews;
        let Some(review) = reviews.read(of, stamp) else {
            return;
        };
        review.current = true;
        match read.unwrap_or_else(|| Err(unread())) {
            Ok(file) => {
                // A file written again stays at the change that shows, if it still has it.
                let title = review.change().map(|c| c.title.clone());
                let same = |c: &file::Change| Some(&c.title) == title.as_ref();
                let last = file.changes.len() - 1;
                let at = file.changes.iter().position(same);
                review.at = at.unwrap_or(review.at.min(last));
                review.file = File::Ready(file);
            }
            Err(why) => {
                review.file = File::Missing(why.to_string());
                (reviews.open, reviews.writing, reviews.full) = (false, false, false);
            }
        }
        if shown {
            self.question_card.flow.hold(now);
        }
        self.show_comment();
        self.read_review_pictures();
    }

    /// Reads the pictures near the change that shows, and lets go of the others: a review can
    /// hold more than fit in memory at their full size.
    fn read_review_pictures(&mut self) {
        let Some(asked) = self.question_card.flow.card().map(|c| c.asked.clone()) else {
            return;
        };
        let Some(review) = self.review_mut() else {
            return;
        };
        let near = review.near();
        // One on its way stays, so stepping back and forth reads it once.
        let keep =
            |path: &String, shot: &mut Shot| near.contains(path) || matches!(shot, Shot::Loading);
        review.pictures.retain(keep);
        let (of, stamp) = (review.of.clone(), review.stamp.clone());
        for path in near {
            let Some(review) = self.review_mut() else {
                return;
            };
            if review.pictures.contains_key(&path) {
                continue;
            }
            review.pictures.insert(path.clone(), Shot::Loading);
            let (of, stamp, key) = (of.clone(), stamp.clone(), path.clone());
            self.read_file(
                &asked.place,
                path,
                |bytes| picture::decode(&bytes, KEEP),
                move |s, shot| {
                    let Some(review) = s.question_card.reviews.read(&of, &stamp) else {
                        return;
                    };
                    if !review.near().contains(&key) {
                        review.pictures.remove(&key);
                    } else if let Some(slot) = review.pictures.get_mut(&key) {
                        *slot = shot.flatten().into();
                    }
                },
            );
        }
    }

    pub(super) fn open_review(&mut self, tx: &mut Tx) {
        // Once more, if it couldn't be read.
        self.read_review();
        if self.review().is_none() {
            return;
        }
        let reviews = &mut self.question_card.reviews;
        (reviews.open, reviews.writing, reviews.full) = (true, false, false);
        self.show_comment();
        tx.instant();
    }

    /// Back to the card, which keeps the comments.
    pub(super) fn close_review(&mut self, tx: &mut Tx) {
        self.stop_comment(tx);
        let reviews = &mut self.question_card.reviews;
        (reviews.open, reviews.full) = (false, false);
        tx.focus(FIELD, false);
    }

    fn go_to_change(&mut self, at: usize, tx: &mut Tx) {
        self.stop_comment(tx);
        let Some(review) = self.review_mut().filter(|r| at < r.changes().len()) else {
            return;
        };
        // Each change starts with what we have now.
        (review.at, review.before) = (at, false);
        self.look_at([0.5; 2], tx);
        self.show_comment();
        self.read_review_pictures();
    }

    fn step_change(&mut self, forward: bool, tx: &mut Tx) {
        let Some(review) = self.review() else { return };
        let at = if forward {
            Some(review.at + 1)
        } else {
            review.at.checked_sub(1)
        };
        if let Some(at) = at {
            self.go_to_change(at, tx);
        }
    }

    fn show_before(&mut self, before: bool) {
        if let Some(review) = self.review_mut() {
            review.before = before && review.change().is_some_and(|c| c.before.is_some());
        }
    }

    /// The picture that shows, alone and at its full size, with the point `at` of it, from 0
    /// to 1 each way, in the middle.
    fn open_full(&mut self, at: [f32; 2], tx: &mut Tx) {
        if self.review().and_then(Review::picture).is_none() {
            return;
        }
        self.stop_comment(tx);
        self.question_card.reviews.full = true;
        self.look_at(at, tx);
    }

    fn look_at(&mut self, at: [f32; 2], tx: &mut Tx) {
        let picture = self.review().and_then(Review::picture);
        let [w, h] = picture.map_or([0.; 2], view::size);
        let pan = [(0.5 - at[0]) * w, (0.5 - at[1]) * h];
        let zoom = &mut self.question_card.reviews.zoom;
        zoom.set_view(ZoomPanView::Held { scale: 1., pan }, tx);
    }

    fn start_comment(&mut self, tx: &mut Tx) {
        let reviews = &mut self.question_card.reviews;
        (reviews.writing, reviews.full) = (true, false);
        tx.focus(COMMENT, false);
        // In a low window it may be below the edge.
        tx.scroll_into_view(COMMENT);
    }

    fn stop_comment(&mut self, tx: &mut Tx) {
        self.save_comment();
        self.question_card.reviews.writing = false;
        if tx.focus_within(COMMENT) {
            tx.blur();
        }
    }

    /// Keeps the keyboard where the review has it: in the comment while one is written, and
    /// else nowhere, so that Enter presses no button behind it.
    pub(super) fn poll_review(&self, tx: &mut Tx) {
        let writing = self.question_card.reviews.writing;
        if writing && !tx.focus_within(COMMENT) {
            tx.focus(COMMENT, false);
        } else if !writing && tx.focused().is_some() {
            tx.blur();
        }
    }
}

/// The comments: the field shows one, and the settings keep them all, so a restart loses none.
impl Workspace {
    fn comments_on(&self, of: &Of) -> impl Iterator<Item = &ReviewComment> {
        let host = self.host_index(of.host).map(|at| &self.settings.hosts[at]);
        let comments = self.settings.review_comments.iter();
        comments.filter(move |c| {
            let endpoint = host.is_some_and(|host| host.endpoint == c.endpoint);
            endpoint && (&c.block, &c.review) == (&of.block, &of.path)
        })
    }

    /// What the review's program reads behind the answer to its question, and the comments that
    /// it holds. One under way with an earlier answer isn't sent twice.
    pub(super) fn comments_to_send(&mut self, asked: &Asked) -> (String, Vec<ReviewComment>) {
        self.store_comment(Instant::now());
        let Some(of) = Of::new(asked) else {
            return Default::default();
        };
        let mut comments: Vec<_> = self.comments_on(&of).cloned().collect();
        let under_way = self.question_card.replies.iter().flat_map(|reply| &reply.1);
        comments::drop_all(&mut comments, under_way);
        let last = self.question_card.reviews.last.as_ref();
        let changes = last.filter(|r| r.of == of).map_or(&[][..], Review::changes);
        (comments::behind(&mut comments, changes), comments)
    }

    /// They arrived with their answer. What was written since stays.
    pub(super) fn comments_sent(&mut self, sent: &[ReviewComment]) {
        if sent.is_empty() {
            return;
        }
        self.store_comment(Instant::now());
        comments::drop_all(&mut self.settings.review_comments, sent);
        self.show_comment();
        self.question_card.reviews.unsaved = None;
        self.save();
    }

    /// Whether an answer to the card's question takes comments along.
    pub(super) fn has_comments(&self) -> bool {
        let card = self.question_card.flow.card();
        let of = card.and_then(|card| Of::new(&card.asked));
        of.is_some_and(|of| self.comments_on(&of).next().is_some())
    }

    fn show_comment(&mut self) {
        let Some(review) = &self.question_card.reviews.last else {
            return;
        };
        let title = review.change().map(|c| &c.title);
        let stored = self
            .comments_on(&review.of)
            .find(|c| Some(&c.change) == title);
        let text = stored.map_or(String::new(), |c| c.text.clone());
        let comment = &mut self.question_card.reviews.comment;
        if comment.text != text {
            *comment = TextEdit::new(&text);
            comment.set_caret(text.len());
        }
    }

    fn store_comment(&mut self, now: Instant) {
        let reviews = &self.question_card.reviews;
        let Some(review) = reviews.last.as_ref().filter(|_| reviews.open) else {
            return;
        };
        let Some((change, host)) = review.change().zip(self.host_index(review.of.host)) else {
            return;
        };
        let comment = ReviewComment {
            endpoint: self.settings.hosts[host].endpoint.clone(),
            block: review.of.block.clone(),
            review: review.of.path.clone(),
            change: change.title.clone(),
            text: reviews.comment.text.clone(),
        };
        if comments::keep(&mut self.settings.review_comments, comment) {
            self.question_card.reviews.unsaved.get_or_insert(now);
        }
    }

    /// Saves the comment as it is now, also when he quits in the middle of it.
    pub(in crate::app) fn save_comment(&mut self) {
        self.store_comment(Instant::now());
        if self.question_card.reviews.unsaved.take().is_some() {
            self.save();
        }
    }

    /// Saves what is written as it is written, and forgets the comments of a question that is
    /// gone, whether or not the card is open.
    pub(in crate::app) fn keep_comments(&mut self, now: Instant, tx: &mut Tx) {
        self.store_comment(now);
        if let Some(since) = self.question_card.reviews.unsaved {
            match (since + SAVE).checked_duration_since(now) {
                Some(later) if !later.is_zero() => tx.wake_after(later),
                _ => self.save_comment(),
            }
        }
        let asks = |c: &ReviewComment| {
            let mut hosts = self.settings.hosts.iter().zip(&self.hosts);
            let Some((_, host)) = hosts.find(|(host, _)| host.endpoint == c.endpoint) else {
                return false;
            };
            let model = &host.model;
            let records = model.activity.get(&c.block);
            // Nothing is known of its question while its host is away or its pane isn't read.
            !model.connected
                || model.activity_reading
                || model.activity_incomplete && !model.status_read.contains(&c.block)
                || records.is_some_and(|records| names_review(records, &c.review))
        };
        let before = self.settings.review_comments.len();
        let kept = &mut self.settings.review_comments;
        if let Some(later) = self.question_card.reviews.gone.sweep(kept, asks, now) {
            tx.wake_after(later);
        }
        if self.settings.review_comments.len() < before {
            self.save();
        }
    }
}

/// Every key while the review is open.
pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let primary = crate::app::platform::keys::primary(ev.mods);
    let bare = ev.mods == rune::Mods::default();
    // A press in the field may come in the same frame as the key.
    if s.question_card.reviews.writing || tx.focus_within(COMMENT) {
        // Shift+Enter breaks the line, and everything else is typing.
        if matches!(ev.key, Key::Escape | Key::Enter) && bare {
            crate::app::input::consume_key(s, ev, tx);
            s.stop_comment(tx);
            return true;
        }
        return crate::app::input::global_key(s, ev, tx);
    }
    let choices = s
        .question_card
        .flow
        .card()
        .map_or(0, |c| c.asked.question.choices.len());
    let full = s.question_card.reviews.full;
    let done = match &ev.key {
        Key::Escape | Key::Enter if bare && full => {
            s.question_card.reviews.full = false;
            true
        }
        Key::Escape if bare => {
            s.close_review(tx);
            true
        }
        Key::Enter if bare => {
            s.open_full([0.5; 2], tx);
            true
        }
        Key::Enter if primary => {
            s.open_terminal_of_question(tx);
            true
        }
        Key::Left | Key::Up if bare => {
            s.step_change(false, tx);
            true
        }
        Key::Right | Key::Down if bare => {
            s.step_change(true, tx);
            true
        }
        Key::Text(key) if !ev.mods.ctrl && !ev.mods.alt && !ev.mods.cmd => match key.as_str() {
            " " => {
                if !tx.key_repeat() {
                    let before = s.review().is_some_and(|r| r.before);
                    s.show_before(!before);
                }
                true
            }
            "c" | "C" => {
                s.start_comment(tx);
                true
            }
            // The choices are out of sight, so their numbers pick nothing.
            _ if full => {
                s.question_card.reviews.zoom.handle_key(ev, tx);
                true
            }
            digit => {
                let n = digit.parse().ok().filter(|n| (1..=choices).contains(n));
                if let Some(n) = n.filter(|_| !tx.key_repeat()) {
                    s.choose_answer(n);
                }
                n.is_some()
            }
        },
        _ => false,
    };
    if done {
        crate::app::input::consume_key(s, ev, tx);
        return true;
    }
    crate::app::input::global_key(s, ev, tx)
}
