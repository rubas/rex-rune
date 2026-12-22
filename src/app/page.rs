//! A web page that a program wrote, over the terminal and straight from its machine's disk. It
//! opens from the card of a question that names it, whose choices then stand below it, and from a
//! click on its path in a terminal. Nothing is copied or uploaded, and nobody prepares it.
use super::{
    input,
    platform::keys,
    question_card::{Asked, FIELD},
    workspace::{HostId, Workspace},
};
use browser::{Browser, Picked, Size, Told};
use rex_rune::{connection::questions::names_page, settings::PageComment};
use rune::{Cursor, Key, KeyEvent, Mods, TextEdit, Tx};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

mod browser;
mod comments;
mod view;
pub(super) use view::view;

/// The comment, which has the keyboard only while it is written.
const COMMENT: &str = "page-comment";
/// How long a comment may wait to be saved while more of it comes.
const SAVE: Duration = Duration::from_secs(1);

/// Which page: the pane that named it, and its file on that pane's machine.
#[derive(Clone, PartialEq, Eq)]
struct Of {
    host: HostId,
    block: String,
    path: String,
}

impl Of {
    fn new(asked: &Asked) -> Option<Self> {
        Some(Self {
            host: asked.place.host,
            block: asked.place.block.clone(),
            path: asked.question.page.clone()?,
        })
    }

    fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

struct Open {
    of: Of,
    session: String,
    /// The report of the question it opened from, or none for a page from a terminal.
    asked: Option<Option<String>>,
    /// Which opening this is: what an earlier one still says is about another page.
    run: u64,
    browser: Browser,
    shown: bool,
    cursor: Cursor,
    /// The keyboard is in a field of the page.
    typing: bool,
    picked: Option<Picked>,
}

#[derive(Default)]
pub struct Pages {
    open: Option<Open>,
    runs: u64,
    /// Why the last page didn't open.
    failed: Option<(Of, String)>,
    /// The comment that is written. The settings hold them all.
    comment: TextEdit,
    /// Since when a comment waits to be saved.
    unsaved: Option<Instant>,
    gone: comments::Gone,
}

impl Pages {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

impl Workspace {
    /// The page that the card's question names.
    fn page_asked(&self) -> Option<Of> {
        Of::new(self.question_card.asked()?)
    }

    /// Whether the page is over the terminal with its question, whose choices it then offers.
    fn page_asks(&self) -> bool {
        let open = self.page.open.as_ref();
        open.is_some_and(|open| self.page_asked().as_ref() == Some(&open.of))
    }

    /// What the card offers to do with the page of its question.
    pub(super) fn page_action(&self) -> Option<&'static str> {
        self.page_asked()?;
        Some(if self.page_failed().is_some() {
            "Try the page again"
        } else {
            "Open page"
        })
    }

    /// Why the page of the card's question can't be shown.
    pub(super) fn page_failed(&self) -> Option<&str> {
        let asked = self.page_asked()?;
        let failed = self.page.failed.as_ref();
        failed.filter(|f| f.0 == asked).map(|f| f.1.as_str())
    }

    pub(super) fn open_asked_page(&mut self) {
        let Some(asked) = self.question_card.asked().cloned() else {
            return;
        };
        if let Some(of) = Of::new(&asked) {
            let (session, stamp) = (asked.place.session, asked.question.stamp);
            self.open_page(of, session, Some(stamp));
        }
    }

    /// The page at a path that a terminal shows.
    pub(super) fn open_page_at(&mut self, host: HostId, block: &str, path: String) {
        let Some((_, session)) = self.input_session(block) else {
            return;
        };
        let block = block.to_owned();
        self.open_page(Of { host, block, path }, session, None);
    }

    fn open_page(&mut self, of: Of, session: String, asked: Option<Option<String>>) {
        self.page.runs += 1;
        let (run, handle) = (self.page.runs, self.handle.clone());
        let tell = move |told| handle.update(move |s: &mut Self, tx| s.page_told(run, told, tx));
        let browser = Browser::open(of.name(), super::theme::palette().dark, Arc::new(tell));
        self.page.failed = None;
        self.page.open = Some(Open {
            of,
            session,
            asked,
            run,
            browser,
            shown: false,
            cursor: Cursor::Default,
            typing: false,
            picked: None,
        });
    }

    /// Back to the card or the terminal it came from. The comments wait for the answer.
    fn close_page(&mut self, tx: &mut Tx) {
        self.stop_comment(tx);
        self.page.open = None;
        if self.question_card.is_open() {
            tx.focus(FIELD, false);
        } else if self.option_choice {
            tx.focus(input::TERMINAL_FOCUS, false);
        }
    }

    /// The page goes with its question. One that asks again wrote the page again.
    pub(super) fn page_follows_question(&mut self) {
        let asked = self.question_card.asked();
        let asked = asked.and_then(|a| Some((Of::new(a)?, a.question.stamp.clone())));
        let Some(open) = &mut self.page.open else {
            return;
        };
        let Some(stamp) = &mut open.asked else {
            return;
        };
        match asked {
            Some((of, now)) if of == open.of => {
                if *stamp != now {
                    *stamp = now;
                    open.browser.reload();
                }
            }
            _ => self.page.open = None,
        }
    }

    fn page_told(&mut self, run: u64, told: Told, tx: &mut Tx) {
        let Some(open) = self.page.open.as_mut().filter(|open| open.run == run) else {
            return;
        };
        match told {
            Told::Wants(request, path) => self.page_wants(run, request, path),
            Told::Shown => open.shown = true,
            Told::Under { cursor, typing } => {
                (open.cursor, open.typing) = (view::cursor(&cursor), typing);
            }
            Told::Link(address) => self.open_link(address),
            Told::Copied(text) if !text.is_empty() => tx.copy(text),
            Told::Copied(_) => {}
            Told::Picked(picked) => {
                if let Some(picked) = picked {
                    open.picked = Some(picked);
                    self.show_comment();
                    tx.focus(COMMENT, false);
                }
            }
            Told::Ended(why) => self.page_ended(why, tx),
        }
    }

    fn page_ended(&mut self, why: String, tx: &mut Tx) {
        let Some(open) = &self.page.open else { return };
        if open.asked.is_some() {
            self.page.failed = Some((open.of.clone(), why));
        } else {
            self.inform(&why);
        }
        self.close_page(tx);
    }

    /// Reads a file beside the page, on the machine that has it.
    fn page_wants(&mut self, run: u64, request: String, path: String) {
        let Some(open) = &self.page.open else { return };
        let of = open.of.clone();
        let folder = of.path.strip_suffix(of.name()).unwrap_or("/");
        let (wire, session) = (open.browser.wire(), open.session.clone());
        let (main, full) = (path == of.name(), format!("{folder}{path}"));
        let (missing, name, id) = (wire.clone(), path.clone(), request.clone());
        self.read_file(
            (of.host, session, of.block.clone()),
            full,
            move |bytes| browser::file(&wire, &request, &path, Some(&bytes)),
            move |s, read| {
                if read.is_some() {
                    return;
                }
                if !main {
                    return browser::file(&missing, &id, &name, None);
                }
                let host = s.host_index(of.host);
                let host = host.map_or("its server", |at| &s.settings.hosts[at].label);
                let why = format!("We couldn't read {name} on {host}.");
                let handle = s.handle.clone();
                handle.update(move |s: &mut Self, tx| s.page_told(run, Told::Ended(why), tx));
            },
        );
    }

    fn page_sized(&mut self, [width, height]: [f32; 2], tx: &mut Tx) {
        let scale = tx.scale() * self.ui_scale();
        if let Some(open) = &self.page.open {
            open.browser.resize(Size {
                width: width.round() as u32,
                height: height.round() as u32,
                scale,
            });
        }
        tx.live_only();
    }

    /// Keeps the keyboard in the comment while one is written, and else nowhere, so that Enter
    /// presses no button behind the page.
    pub(super) fn poll_page(&self, tx: &mut Tx) {
        let Some(open) = self.page.open.as_ref().filter(|_| self.panel.is_none()) else {
            return;
        };
        if open.picked.is_some() && !tx.focus_within(COMMENT) {
            tx.focus(COMMENT, false);
        } else if open.picked.is_none() && tx.focused().is_some() {
            tx.blur();
        }
    }
}

/// The comments: the field shows one, and the settings keep them all, so a restart loses none.
impl Workspace {
    fn comments_on(&self, of: &Of) -> impl Iterator<Item = &PageComment> {
        let host = self.host_index(of.host).map(|at| &self.settings.hosts[at]);
        let comments = self.settings.page_comments.iter();
        comments.filter(move |c| {
            let endpoint = host.is_some_and(|host| host.endpoint == c.endpoint);
            endpoint && (&c.block, &c.page) == (&of.block, &of.path)
        })
    }

    /// What the page's program reads behind the answer to its question, and the comments that it
    /// holds. One under way with an earlier answer isn't sent twice.
    pub(super) fn comments_to_send(&mut self, asked: &Asked) -> (String, Vec<PageComment>) {
        self.store_comment(Instant::now());
        let Some(of) = Of::new(asked) else {
            return Default::default();
        };
        let mut comments: Vec<_> = self.comments_on(&of).cloned().collect();
        comments::drop_all(&mut comments, self.question_card.comments_under_way());
        (comments::behind(&comments), comments)
    }

    /// They arrived with their answer. What was written since stays.
    pub(super) fn comments_sent(&mut self, sent: &[PageComment]) {
        if sent.is_empty() {
            return;
        }
        self.store_comment(Instant::now());
        comments::drop_all(&mut self.settings.page_comments, sent);
        self.show_comment();
        self.page.unsaved = None;
        self.save();
    }

    /// How many comments an answer to the card's question takes along.
    pub(super) fn comments_waiting(&self) -> usize {
        self.page_asked()
            .map_or(0, |of| self.comments_on(&of).count())
    }

    fn start_comment(&mut self) {
        if let Some(open) = self.page.open.as_ref().filter(|_| self.page_asks()) {
            open.browser.pick();
        }
    }

    fn stop_comment(&mut self, tx: &mut Tx) {
        self.save_comment();
        if let Some(open) = &mut self.page.open {
            open.picked = None;
        }
        if tx.focus_within(COMMENT) {
            tx.blur();
        }
    }

    fn show_comment(&mut self) {
        let Some(open) = &self.page.open else { return };
        let Some(picked) = &open.picked else { return };
        let stored = self.comments_on(&open.of).find(|c| c.quote == picked.quote);
        let text = stored.map_or(String::new(), |c| c.text.clone());
        let comment = &mut self.page.comment;
        if comment.text != text {
            *comment = TextEdit::new(&text);
            comment.set_caret(text.len());
        }
    }

    fn store_comment(&mut self, now: Instant) {
        let Some(open) = &self.page.open else { return };
        let Some((picked, host)) = open.picked.as_ref().zip(self.host_index(open.of.host)) else {
            return;
        };
        let comment = PageComment {
            endpoint: self.settings.hosts[host].endpoint.clone(),
            block: open.of.block.clone(),
            page: open.of.path.clone(),
            quote: picked.quote.clone(),
            text: self.page.comment.text.clone(),
        };
        if comments::keep(&mut self.settings.page_comments, comment) {
            self.page.unsaved.get_or_insert(now);
        }
    }

    /// Saves the comment as it is now, also when he quits in the middle of it.
    pub(super) fn save_comment(&mut self) {
        self.store_comment(Instant::now());
        if self.page.unsaved.take().is_some() {
            self.save();
        }
    }

    /// Saves what is written as it is written, and forgets the comments of a question that is
    /// gone, whether or not the card is open.
    pub(super) fn keep_comments(&mut self, now: Instant, tx: &mut Tx) {
        self.store_comment(now);
        if let Some(since) = self.page.unsaved {
            match (since + SAVE).checked_duration_since(now) {
                Some(later) if !later.is_zero() => tx.wake_after(later),
                _ => self.save_comment(),
            }
        }
        let asks = |c: &PageComment| {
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
                || records.is_some_and(|records| names_page(records, &c.page))
        };
        let before = self.settings.page_comments.len();
        let kept = &mut self.settings.page_comments;
        if let Some(later) = self.page.gone.sweep(kept, asks, now) {
            tx.wake_after(later);
        }
        if self.settings.page_comments.len() < before {
            self.save();
        }
    }
}

/// Every key while the page is open. The page's fields take what they can, and a page with no
/// field in use leaves the numbers, C and Esc to us.
pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let primary = keys::primary(ev.mods);
    let bare = ev.mods == Mods::default();
    s.last_keypress = Some(Instant::now());
    let asks = s.page_asks();
    let Some(open) = &s.page.open else {
        return false;
    };
    // A press in the field may come in the same frame as the key.
    if open.picked.is_some() || tx.focus_within(COMMENT) {
        // Shift+Enter breaks the line, and everything else is typing.
        if matches!(ev.key, Key::Escape | Key::Enter) && bare {
            input::consume_key(s, ev, tx);
            s.stop_comment(tx);
            return true;
        }
        return input::global_key(s, ev, tx);
    }
    let (page, repeat) = (&open.browser, tx.key_repeat());
    let choices = s
        .question_card
        .asked()
        .map_or(0, |a| a.question.choices.len());
    let digit = |text: &str| {
        let n = text.parse().ok();
        n.filter(|n| asks && (1..=choices).contains(n))
    };
    match &ev.key {
        Key::Escape if bare && open.typing => {
            page.key(ev, repeat);
            page.blur();
        }
        Key::Escape if bare => {
            if !repeat {
                s.close_page(tx);
            }
        }
        Key::Enter if primary && asks => {
            s.page.open = None;
            s.open_terminal_of_question(tx);
        }
        Key::Command('r') if primary => page.reload(),
        Key::Command('c') if primary => page.copy(),
        Key::Command('x') if primary && open.typing => {
            page.copy();
            let delete = KeyEvent {
                key: Key::Delete,
                mods: Mods::default(),
            };
            page.key(&delete, false);
        }
        Key::Command('v') if primary => {
            let run = open.run;
            tx.read_clipboard(move |s: &mut Workspace, content, _| {
                let open = s.page.open.as_ref().filter(|open| open.run == run);
                if let Some(open) = open {
                    open.browser.insert(content.text());
                }
            });
        }
        Key::Command('a' | 'z' | 'y') if primary => page.key(ev, repeat),
        Key::Command(_) | Key::Function(_) | Key::Modifier { .. } => {
            return input::global_key(s, ev, tx);
        }
        Key::Text(text) if !open.typing && digit(text).is_some() => {
            if let Some(n) = digit(text).filter(|_| !repeat) {
                s.choose_answer(n);
            }
        }
        Key::Text(text) if !open.typing && asks && matches!(text.as_str(), "c" | "C") => {
            s.start_comment();
        }
        _ => page.key(ev, repeat),
    }
    input::consume_key(s, ev, tx);
    true
}
