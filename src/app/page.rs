//! A web page that a program wrote, straight from its machine's disk. In Answer Stack it stands
//! where the terminal does, for a question that names it, and one key shows the other. A click on
//! its path in a terminal opens it over the window. Nothing is copied or uploaded, and nobody
//! prepares it. The page he gets to next is loaded before he does.
use super::{
    input,
    overlay::look::Frame,
    platform::keys,
    question_card::{Asked, FIELD, Place, World},
    spoken::{About, On},
    workspace::{HostId, Workspace},
};
use browser::Browser;
use rex_rune::{
    connection::{activity::time::reported_elapsed, questions::names_file},
    settings::PageComment,
};
use rune::{Cursor, Key, KeyEvent, Mods, Pixels, TextEdit, Tx};
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use tab::{Page, Picked, Role, Size, Told, Wanted};

mod browser;
mod comments;
mod pictures;
mod spot;
mod tab;
mod view;
pub(super) use comments::behind;
pub(super) use spot::pins;
pub(super) use view::{comments, content, view};

/// The comment, which has the keyboard only while it is written.
const COMMENT: &str = "page-comment";
/// How long a comment may wait to be saved while more of it comes.
const SAVE: Duration = Duration::from_secs(1);
/// How long after its question a page stays ready while Answer Stack is closed. He answers most
/// questions sooner, and a browser takes a few hundred megabytes.
const READY: Duration = Duration::from_secs(15 * 60);
/// How many pages behind the one he is on stay as he left them.
const KEPT: usize = 4;
/// How high the bar below a page is with four choices, until one was there to say it.
const BAR: f32 = 214.;

/// How many files of a page are read at once, as many as a browser reads from one server. The rest
/// waits, because Rex sends no more than sixteen at once from a pane.
const READS: usize = 6;
/// How long the page may take to say where the keyboard is after a press in it.
const SAYS: Duration = Duration::from_secs(1);
/// Whether pages open here. On Windows we have no way to talk to a browser yet.
pub(super) const PAGES: bool = cfg!(unix);

/// Which page: the pane that named it, and its file on that pane's machine.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Of {
    host: HostId,
    block: String,
    path: String,
}

impl Of {
    fn new(asked: &Asked) -> Option<Self> {
        let path = asked.question.page.clone().filter(|_| PAGES)?;
        Some(Self {
            host: asked.place.host,
            block: asked.place.block.clone(),
            path,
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
    page: Page,
    /// Its picture, and the size of that.
    drawn: Option<(Pixels, [f32; 2])>,
    /// The terminal is in its place in Answer Stack.
    aside: bool,
    /// The size it is drawn at.
    place: [f32; 2],
    cursor: Cursor,
    /// The keyboard is in a field of the page.
    typing: bool,
    /// Since when he may type elsewhere than we know: he pressed in the page, or begins a comment.
    unsure: Option<Instant>,
    /// The files that it waits for, and how many are on their way.
    wants: VecDeque<Wanted>,
    reads: usize,
    picked: Option<Picked>,
    /// The next click says what a comment is on.
    picks: bool,
}

impl Open {
    /// A program that asks again wrote the page again. Its pane may be in another session now.
    fn asked_again(&mut self, session: String, asked: Option<Option<String>>) {
        self.session = session;
        if self.asked != asked {
            // He clicked the path of a page that a question named, and it stays with that.
            self.asked = asked.or(self.asked.take());
            self.page.start_over();
        }
    }

    /// Whether what he types is for a field of the page, also right after a click into one.
    fn has_keys(&self) -> bool {
        self.typing || self.unsure.is_some_and(|at| at.elapsed() < SAYS)
    }

    /// What he types is no longer for a field of the page.
    fn blur(&mut self) {
        self.page.blur();
        (self.typing, self.unsure) = (false, None);
    }

    /// Begins a comment on what is there, or else under the pointer.
    fn pick(&mut self, at: Option<[f32; 2]>) {
        (self.picks, self.unsure) = (false, Some(Instant::now()));
        self.page.pick(at);
    }

    fn mouse(&mut self, kind: &str, at: [f32; 2], mods: Mods, clicks: u32) {
        // A button may give a field the keyboard when it is let go.
        if matches!(kind, "mousePressed" | "mouseReleased") {
            self.unsure = Some(Instant::now());
        }
        self.page.mouse(kind, at, mods, clicks);
    }

    fn put_aside(&mut self, aside: bool) {
        self.page.look(!aside);
        (self.aside, self.picks) = (aside, false);
        self.picked.take_if(|_| aside);
    }
}

#[derive(Default)]
pub struct Pages {
    /// Of the pane he is on.
    open: Option<Open>,
    /// Those he was on, the last one last, and the one he gets to next.
    kept: Vec<Open>,
    browser: Option<Browser>,
    /// What was loaded ahead last, so one that failed isn't tried again and again.
    ahead: Option<(Of, String, Option<String>)>,
    /// When the one that waits for him has waited long enough.
    until: Option<Instant>,
    /// The window that they were made for, and the room that Answer Stack had for a page in it.
    window: [f32; 2],
    room: Option<[f32; 2]>,
    /// How many of the screen's pixels a point has.
    scale: f32,
    runs: u64,
    /// Why the last page didn't open.
    failed: Option<(Of, String)>,
    /// The comment that is written. The settings hold them all.
    pub(super) comment: TextEdit,
    /// The spot of a picture that the comment is on, instead of a part of the page.
    spot: Option<spot::Spot>,
    /// The next click on a picture says where a comment goes, also where it would zoom.
    points: bool,
    /// Since when a comment waits to be saved.
    unsaved: Option<Instant>,
    gone: comments::Gone,
    gone_spoken: comments::Gone,
}

impl Pages {
    /// What the comment is on that is written now: the file, the part of it and, on a picture,
    /// where that is.
    fn commented(&self) -> Option<(&Of, &str, Option<[u32; 4]>)> {
        if let Some(spot) = &self.spot {
            return Some((&spot.of, &spot.quote, Some(spot.at)));
        }
        let open = self.open.as_ref()?;
        Some((&open.of, &open.picked.as_ref()?.quote, None))
    }

    /// The room for a page, or about that much until one was shown in this window.
    fn room(&self) -> [f32; 2] {
        let frame = Frame::of(self.window);
        let height = (frame.size[1] - frame.header - BAR).max(1.);
        self.room.unwrap_or([frame.size[0], height])
    }

    /// The page of this opening, whether he is on it or not.
    fn find(&mut self, run: u64) -> Option<&mut Open> {
        let mut pages = self.open.iter_mut().chain(&mut self.kept);
        pages.find(|open| open.run == run)
    }

    pub fn is_shown(&self) -> bool {
        self.open.as_ref().is_some_and(|open| !open.aside)
    }

    /// Whether what he types now is for a field of the page or for a comment, also while a click
    /// or a key may still give one the keyboard.
    pub(super) fn takes_typing(&self, tx: &mut Tx) -> bool {
        let open = self.open.as_ref().filter(|open| !open.aside);
        let unsure = open.is_some_and(|open| !open.typing && open.has_keys());
        if unsure {
            tx.wake_after(SAYS);
        }
        unsure || self.has_keyboard()
    }

    /// The reply has the keyboard now, not a field of the page.
    pub(super) fn blur(&mut self) {
        if let Some(open) = &mut self.open {
            open.blur();
        }
    }

    /// Whether what he types goes into the page or a comment on it.
    pub(super) fn has_keyboard(&self) -> bool {
        let open = self.open.as_ref().filter(|open| !open.aside);
        self.spot.is_some() || open.is_some_and(|open| open.typing || open.picked.is_some())
    }

    /// Whether [`key`] sees a key first.
    pub(super) fn takes_keys(&self) -> bool {
        self.is_shown() || self.spot.is_some()
    }
}

impl Workspace {
    /// The page that the question names.
    fn page_asked(&self) -> Option<Of> {
        Of::new(self.question_card.asked()?)
    }

    /// Whether the page that shows belongs to the question below it, whose answer takes the
    /// comments along.
    fn page_asks(&self) -> bool {
        let open = self.page.open.as_ref().filter(|open| !open.aside);
        open.is_some_and(|open| self.page_asked().as_ref() == Some(&open.of))
    }

    /// What Ctrl+R does in Answer Stack without pictures.
    pub(super) fn page_action(&self) -> Option<&'static str> {
        if self.page.is_shown() {
            return Some("Show terminal");
        }
        if self.page.open.is_none() {
            self.page_asked()?;
        }
        Some(if self.page_failed().is_some() {
            "Try the page again"
        } else {
            "Show page"
        })
    }

    /// Why the page of the question can't be shown.
    pub(super) fn page_failed(&self) -> Option<&str> {
        let asked = self.page_asked()?;
        let failed = self.page.failed.as_ref();
        failed.filter(|f| f.0 == asked).map(|f| f.1.as_str())
    }

    /// In Answer Stack, from the page to the terminal and back. False for a pane without a page.
    pub(super) fn switch_page(&mut self, tx: &mut Tx) -> bool {
        if self.page.is_shown() {
            self.put_page_aside();
            if self.question_card.is_open() {
                self.enter_bar(tx);
            }
            return true;
        }
        if let Some(open) = &mut self.page.open {
            open.put_aside(false);
        } else if self.page_asked().is_some() {
            self.open_asked_page();
        } else {
            return false;
        }
        self.type_in_answer_stack(false);
        true
    }

    /// The pictures of the question show first, and its page loads behind them.
    pub(super) fn page_after_pictures(&mut self) {
        if self.page_asks() {
            self.put_page_aside();
        }
    }

    /// None of the pictures could be read.
    pub(super) fn page_without_pictures(&mut self) {
        let asked = self.page_asked();
        let open = self
            .page
            .open
            .as_mut()
            .filter(|open| Some(&open.of) == asked.as_ref());
        if let Some(open) = open {
            open.put_aside(false);
        }
    }

    /// The terminal takes the place of the page. One that opened from its path there ends.
    pub(super) fn put_page_aside(&mut self) {
        self.leave_spot();
        if let Some(open) = &mut self.page.open {
            open.put_aside(true);
        }
        self.page.open.take_if(|open| open.asked.is_none());
    }

    /// He leaves the page. The one of a question stays as it is until [`Workspace::look_ahead`]
    /// lets go of it. Its comments stay until their question is answered.
    pub(super) fn leave_page(&mut self) {
        self.put_page_aside();
        if let Some(mut open) = self.page.open.take() {
            // The next key there is for the question again.
            open.blur();
            self.page.kept.push(open);
        }
    }

    /// The question he gets to next, if it names a page. While Answer Stack is closed that is the
    /// one it would open with, for as long as it is new.
    fn page_ahead(&mut self, asked: &Asked, now: Instant, tx: &mut Tx) -> Option<Of> {
        let of = Of::new(asked)?;
        if !self.is_answer_stack_open() {
            let rest = stays_ready(asked.question.stamp.as_deref()?, SystemTime::now())?;
            self.page.until = Some(now + rest);
            tx.wake_after(rest);
        }
        Some(of)
    }

    /// Loads the page that he gets to next before he does, and lets go of those he doesn't come
    /// back to. Without a page there is no browser.
    pub(super) fn look_ahead(
        &mut self,
        world: &World,
        next: Option<&Place>,
        now: Instant,
        tx: &mut Tx,
    ) {
        self.fit_pages(tx);
        self.page.until = None;
        let next = world.open.iter().find(|asked| Some(&asked.place) == next);
        let next = next.and_then(|asked| Some((self.page_ahead(asked, now, tx)?, asked)));
        let stack = self.is_answer_stack_open();
        // Nothing is known of a question while its host is away or still reads.
        let asked = |of: &Of| {
            let asks = world
                .open
                .iter()
                .any(|asked| Of::new(asked).as_ref() == Some(of));
            asks || world.offline.contains(&of.host) || world.reading.contains(&of.host)
        };
        let ahead = next.as_ref().map(|(of, _)| of);
        let stays = |of: &Of| stack && asked(of);
        let_go(&mut self.page.kept, |open| &open.of, ahead, stays);
        let ahead = next.map(|(of, asked)| {
            let (session, stamp) = (&asked.place.session, &asked.question.stamp);
            (of, session.clone(), stamp.clone())
        });
        if let Some((of, session, stamp)) = ahead.clone().filter(|_| self.page.ahead != ahead) {
            let open = self.page.open.as_ref().is_some_and(|open| open.of == of);
            match self.page.kept.iter_mut().find(|open| open.of == of) {
                Some(kept) => kept.asked_again(session, Some(stamp)),
                None if open => {}
                None => {
                    let page = self.load_page(of, session, Some(stamp));
                    self.page.kept.push(page);
                }
            }
        }
        self.page.ahead = ahead;
        if self.page.open.is_none() && self.page.kept.is_empty() {
            self.page.browser = None;
        }
    }

    fn open_asked_page(&mut self) {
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
        let of = Of { host, block, path };
        // The question's own page, whose place the terminal has.
        match self.page.open.as_mut().filter(|open| open.of == of) {
            Some(open) => open.put_aside(false),
            None => self.open_page(of, session, None),
        }
        self.type_in_answer_stack(false);
    }

    fn open_page(&mut self, of: Of, session: String, asked: Option<Option<String>>) {
        self.leave_page();
        self.page.failed = None;
        let kept = self.page.kept.iter().position(|open| open.of == of);
        let mut open = match kept {
            Some(at) => self.page.kept.remove(at),
            None => self.load_page(of, session.clone(), asked.clone()),
        };
        open.asked_again(session, asked);
        open.put_aside(false);
        self.page.open = Some(open);
    }

    fn load_page(&mut self, of: Of, session: String, asked: Option<Option<String>>) -> Open {
        self.page.runs += 1;
        let (run, handle) = (self.page.runs, self.handle.clone());
        let tell = move |told| handle.update(move |s: &mut Self, tx| s.page_told(run, told, tx));
        let place = self.page.room();
        let size = Size::of(place, self.page.scale);
        self.page.browser.take_if(|browser| browser.is_over());
        let browser = self.page.browser.get_or_insert_with(|| {
            // Its pages keep moving at a pixel for each point where a point has no more.
            Browser::start(size.scale > 1.)
        });
        let dark = super::theme::palette().dark;
        let page = Page::open(browser, of.name(), dark, size, Arc::new(tell));
        Open {
            of,
            session,
            asked,
            run,
            page,
            drawn: None,
            aside: true,
            place,
            cursor: Cursor::Default,
            typing: false,
            unsure: None,
            wants: VecDeque::new(),
            reads: 0,
            picked: None,
            picks: false,
        }
    }

    /// Back to what is behind it.
    fn close_page(&mut self, tx: &mut Tx) {
        self.stop_comment(tx);
        self.leave_page();
        self.prepare_next(tx);
        self.type_behind_page(tx);
    }

    fn type_behind_page(&mut self, tx: &mut Tx) {
        if self.question_card.is_open() && !self.types_in_answer_stack() {
            self.enter_bar(tx);
        } else if self.option_choice {
            tx.focus(input::TERMINAL_FOCUS, false);
        }
    }

    /// The page comes and goes with its question in Answer Stack.
    pub(super) fn page_follows_question(&mut self) {
        let asked = self.question_card.asked();
        let asked = asked.and_then(|asked| Some((Of::new(asked)?, asked)));
        if let Some(open) = &mut self.page.open {
            match (&open.asked, &asked) {
                // It opened from its path, and he closes it.
                (None, _) => return,
                (Some(_), Some((of, asked))) if *of == open.of => {
                    let session = asked.place.session.clone();
                    return open.asked_again(session, Some(asked.question.stamp.clone()));
                }
                _ => self.leave_page(),
            }
        }
        if self.is_answer_stack_open() && !self.types_in_answer_stack() {
            self.open_asked_page();
        }
    }

    fn page_told(&mut self, run: u64, told: Told, tx: &mut Tx) {
        let front = self.page.open.as_ref().is_some_and(|open| open.run == run);
        let Some(open) = self.page.find(run) else {
            return;
        };
        match told {
            Told::Wants(wanted) => {
                if wanted.role == Role::Page {
                    // What the one before still waited for went with it.
                    open.wants.clear();
                }
                open.wants.push_back(wanted);
                self.read_for_page(run);
            }
            Told::Drawn(pixels, size) => open.drawn = Some((pixels, size)),
            Told::Under {
                cursor,
                typing,
                pressed,
            } => {
                open.cursor = view::cursor(&cursor);
                if let Some(typing) = typing {
                    open.typing = typing;
                    // One that was on its way before the press knows nothing of it.
                    open.unsure.take_if(|_| pressed);
                }
            }
            // It loads again when he gets there, and says then what is wrong.
            Told::Ended(_) if !front => self.page.kept.retain(|open| open.run != run),
            Told::Ended(why) => self.page_ended(why, tx),
            Told::Link(address) if front => self.open_link(address),
            Told::Copied(text) if front && !text.is_empty() => tx.copy(text),
            Told::Picked(Some(picked)) if front => {
                open.picked = Some(picked);
                self.show_comment();
                tx.focus(COMMENT, false);
            }
            // The page doesn't know the pointer until it moves there. The next click says where.
            Told::Picked(None) if front => open.picks = true,
            Told::Link(_) | Told::Copied(_) | Told::Picked(_) => {}
        }
    }

    fn page_ended(&mut self, why: String, tx: &mut Tx) {
        self.stop_comment(tx);
        let Some(open) = self.page.open.take() else {
            return;
        };
        if open.asked.is_some() {
            self.page.failed = Some((open.of, why));
        } else {
            self.inform(&why);
        }
        self.prepare_next(tx);
        self.type_behind_page(tx);
    }

    /// The next click in the page says what a comment is on, as the pointer does with C. A second
    /// press takes that back.
    pub(super) fn pick_in_page(&mut self) {
        if let Some(open) = &mut self.page.open {
            open.picks = !open.picks;
        }
    }

    pub(super) fn picks_in_page(&self) -> bool {
        self.page.open.as_ref().is_some_and(|open| open.picks)
    }

    /// Reads the next files that the page waits for, on the machine that has it.
    fn read_for_page(&mut self, run: u64) {
        while let Some(open) = self.page.find(run).filter(|open| open.reads < READS)
            && let Some(wanted) = open.wants.pop_front()
        {
            open.reads += 1;
            self.read_page_file(run, wanted);
        }
    }

    fn read_page_file(&mut self, run: u64, wanted: Wanted) {
        let Some(open) = self.page.find(run) else {
            return;
        };
        let of = open.of.clone();
        let folder = of.path.strip_suffix(of.name()).unwrap_or("/");
        let (tab, session) = (open.page.tab(), open.session.clone());
        let full = format!("{folder}{}", wanted.path);
        // The page itself is what he or its program named, a link or not.
        let own = (wanted.path != of.name()).then(|| folder.to_owned());
        let (missing, lost) = (tab.clone(), wanted.clone());
        self.read_file(
            (of.host, session, of.block.clone()),
            (own, full),
            move |bytes| tab.hand(&wanted, Some(&bytes)),
            move |s, read| {
                s.handle.update(move |s: &mut Self, _| {
                    if let Some(open) = s.page.find(run) {
                        open.reads -= 1;
                        s.read_for_page(run);
                    }
                });
                if read.is_some() {
                    return;
                }
                let name = &lost.path;
                if name != of.name() {
                    return missing.hand(&lost, None);
                }
                let host = s.host_index(of.host);
                let host = host.map_or("its server", |at| &s.settings.hosts[at].label);
                let why = format!("We couldn't read {name} on {host}.");
                let handle = s.handle.clone();
                handle.update(move |s: &mut Self, tx| s.page_told(run, Told::Ended(why), tx));
            },
        );
    }

    /// Draws the pages that wait for the window as it is now. True when they have to load again.
    fn fit_pages(&mut self, tx: &Tx) -> bool {
        let zoom = self.ui_scale();
        let window = self.viewport.map(|side| side / zoom);
        let scale = tx.scale() * zoom;
        if (self.page.window, self.page.scale) == (window, scale) {
            return false;
        }
        (self.page.window, self.page.scale, self.page.room) = (window, scale, None);
        // The window starts at one pixel a point and then hears how many its screen has. A page he
        // is on stays, and is sharp only while it rests.
        let coarse = |browser: &mut Browser| scale > 1. && !browser.is_fine();
        if self.page.open.is_none() && self.page.browser.take_if(coarse).is_some() {
            self.page.kept.clear();
            self.page.ahead = None;
            return true;
        }
        let size = Size::of(self.page.room(), scale);
        for kept in &self.page.kept {
            kept.page.resize(size);
        }
        false
    }

    fn page_sized(&mut self, place: [f32; 2], tx: &mut Tx) {
        let zoom = self.ui_scale();
        let place = place.map(|side| side / zoom);
        if self.is_answer_stack_open() {
            self.page.room = Some(place);
        }
        if let Some(open) = &mut self.page.open {
            open.place = place;
            open.page.resize(Size::of(place, self.page.scale));
        }
        tx.live_only();
    }

    /// Keeps the keyboard in the comment while one is written, in the reply after a click into
    /// it, and else nowhere, so that Enter presses no button behind the page. Lets a page go that
    /// was ready for long enough.
    pub(super) fn poll_page(&mut self, tx: &mut Tx) {
        if self.fit_pages(tx) {
            self.prepare_next(tx);
        }
        if let Some(until) = self.page.until {
            match until.checked_duration_since(Instant::now()) {
                Some(rest) if !rest.is_zero() => tx.wake_after(rest),
                _ => self.prepare_next(tx),
            }
        }
        let open = self.page.open.as_ref().filter(|open| !open.aside);
        let picked = self.page.spot.is_some() || open.is_some_and(|open| open.picked.is_some());
        if self.panel.is_some() || open.is_none() && !picked {
            return;
        }
        if picked {
            if !tx.focus_within(COMMENT) {
                tx.focus(COMMENT, false);
            }
        } else if tx.focused().is_some() && !tx.focus_within(FIELD) {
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

    /// What an answer takes along. One under way with an earlier answer isn't sent twice.
    pub(super) fn comments_to_send(&mut self, asked: &Asked) -> Vec<PageComment> {
        self.store_comment(Instant::now());
        let mut comments: Vec<_> = self.comments_for(asked).cloned().collect();
        comments::drop_all(&mut comments, self.question_card.comments_under_way());
        comments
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

    /// Those on the page and the pictures of this question.
    pub(super) fn comments_for(&self, asked: &Asked) -> impl Iterator<Item = &PageComment> {
        let comments = self.settings.page_comments.iter();
        comments.filter(move |c| self.is_on(asked, c))
    }

    /// Whether this is on the page or a picture of the question.
    pub(super) fn is_on(&self, asked: &Asked, comment: &PageComment) -> bool {
        let host = self.host_index(asked.place.host);
        let question = &asked.question;
        let pictures = question.choices.iter().filter_map(|c| c.picture.as_ref());
        let mut files = pictures.chain(question.page.as_ref().filter(|_| PAGES));
        host.is_some_and(|at| self.settings.hosts[at].endpoint == comment.endpoint)
            && comment.block == asked.place.block
            && files.any(|file| *file == comment.page)
    }

    /// What he commented on, each once, also where he only spoke.
    fn parts_for(&self, asked: &Asked) -> Vec<&PageComment> {
        let mut parts: Vec<_> = self.comments_for(asked).collect();
        for part in self.spoken.parts().filter(|part| self.is_on(asked, part)) {
            let same = |c: &&PageComment| (&c.page, &c.quote) == (&part.page, &part.quote);
            if !parts.iter().any(same) {
                parts.push(part);
            }
        }
        parts
    }

    /// How many comments an answer to the question takes along.
    pub(super) fn comments_waiting(&self) -> usize {
        let asked = self.question_card.asked();
        asked.map_or(0, |asked| self.parts_for(asked).len())
    }

    /// Whether a key scrolls the page or copies from it although the reply has the keyboard. The
    /// arrows and the space bar are the reply's once it has text.
    pub(super) fn moves_page(&self, ev: &KeyEvent) -> bool {
        let Some(card) = self.question_card.card() else {
            return false;
        };
        let bare = ev.mods == Mods::default();
        let empty = card.reply.text.is_empty();
        match &ev.key {
            Key::PageUp | Key::PageDown => bare,
            Key::Up | Key::Down | Key::Left | Key::Right | Key::Home | Key::End => bare && empty,
            Key::Text(space) => empty && space == " ",
            Key::Command('c') => keys::primary(ev.mods) && card.reply.selected().is_empty(),
            _ => false,
        }
    }

    fn stop_comment(&mut self, tx: &mut Tx) {
        self.leave_spot();
        if let Some(open) = &mut self.page.open {
            open.picked = None;
        }
        if tx.focus_within(COMMENT) {
            tx.blur();
        }
    }

    fn show_comment(&mut self) {
        let Some((of, quote, _)) = self.page.commented() else {
            return;
        };
        let stored = self.comments_on(of).find(|c| c.quote == quote);
        let text = stored.map_or(String::new(), |c| c.text.clone());
        let comment = &mut self.page.comment;
        if comment.text != text {
            *comment = TextEdit::new(&text);
            comment.set_caret(text.len());
        }
    }

    fn store_comment(&mut self, now: Instant) {
        if let Some((_, comment)) = self.comment_written()
            && comments::keep(&mut self.settings.page_comments, comment)
        {
            self.page.unsaved.get_or_insert(now);
        }
    }

    /// The comment as it is now, and the host of what it is on.
    pub(super) fn comment_written(&self) -> Option<(HostId, PageComment)> {
        let (of, quote, spot) = self.page.commented()?;
        let comment = PageComment {
            endpoint: self.settings.hosts[self.host_index(of.host)?]
                .endpoint
                .clone(),
            block: of.block.clone(),
            page: of.path.clone(),
            quote: quote.to_owned(),
            spot,
            text: self.page.comment.text.clone(),
        };
        Some((of.host, comment))
    }

    /// What a voice note recorded now would be about. A page from a terminal has no answer that
    /// would take one along.
    pub(super) fn about_comment(&self) -> Option<About> {
        let (host, comment) = self.comment_written()?;
        self.is_on(self.question_card.asked()?, &comment)
            .then(|| About::Answer {
                host,
                block: comment.block.clone(),
                on: On::Part(PageComment {
                    text: String::new(),
                    ..comment
                }),
            })
    }

    /// Saves the comment as it is now, also when he quits in the middle of it.
    pub(super) fn save_comment(&mut self) {
        self.store_comment(Instant::now());
        if self.page.unsaved.take().is_some() {
            self.save();
        }
    }

    /// Saves what is written as it is written, and forgets the comments of a question that is
    /// gone, whether or not it shows.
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
                || records.is_some_and(|records| names_file(records, &c.page))
        };
        let before = self.settings.page_comments.len();
        let kept = &mut self.settings.page_comments;
        let mut spoken: Vec<_> = self.spoken.parts().cloned().collect();
        let later = [
            self.page.gone.sweep(kept, asks, now),
            self.page.gone_spoken.sweep(&mut spoken, asks, now),
        ];
        for later in later.into_iter().flatten() {
            tx.wake_after(later);
        }
        self.spoken.keep_parts(&spoken);
        if self.settings.page_comments.len() < before {
            self.save();
        }
    }
}

/// How much longer the page of a question that was asked then waits ready.
fn stays_ready(asked: &str, now: SystemTime) -> Option<Duration> {
    let rest = READY.checked_sub(reported_elapsed(asked, now)?)?;
    (!rest.is_zero()).then_some(rest)
}

/// Lets go of the pages that he doesn't come back to, and of the oldest ones when there are too
/// many. The one he gets to next stays.
fn let_go<T>(
    kept: &mut Vec<T>,
    of: impl Fn(&T) -> &Of,
    next: Option<&Of>,
    stays: impl Fn(&Of) -> bool,
) {
    let is_next = |page: &T| Some(of(page)) == next;
    kept.retain(|page| is_next(page) || stays(of(page)));
    while kept.len() > KEPT
        && let Some(oldest) = kept.iter().position(|page| !is_next(page))
    {
        kept.remove(oldest);
    }
}

/// Every key while the page shows. Its fields take what they can. With none in use, C comments,
/// the keys of the bar and the header stay theirs, and the rest scrolls the page. False leaves
/// the key to the question.
pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let primary = keys::primary(ev.mods);
    let bare = ev.mods == Mods::default();
    s.last_keypress = Some(Instant::now());
    let edits = primary && matches!(ev.key, Key::Command('a' | 'c' | 'v' | 'x' | 'y' | 'z'));
    if crate::app::spoken::key(s, ev, tx) {
        return true;
    }
    // A press in the field may come in the same frame as the key.
    if s.page.commented().is_some() || tx.focus_within(COMMENT) {
        // Shift+Enter breaks the line, and everything else is typing.
        if matches!(ev.key, Key::Escape | Key::Enter) && bare {
            input::consume_key(s, ev, tx);
            s.stop_comment(tx);
            return true;
        }
        // As in a terminal. The field takes both without Shift itself.
        if ev.mods.ctrl && ev.mods.shift && tx.focus_within(COMMENT) {
            match ev.key {
                Key::Command('c') => {
                    let selected = s.page.comment.selected();
                    if !selected.is_empty() {
                        tx.copy(selected);
                    }
                    input::consume_key(s, ev, tx);
                    return true;
                }
                Key::Command('v') => {
                    input::consume_key(s, ev, tx);
                    tx.read_clipboard(|s: &mut Workspace, content, _| {
                        s.page.comment.paste(content.text());
                    });
                    return true;
                }
                _ => {}
            }
        }
        // Copy and paste are the field's, and never the pane's behind it. Until the field has
        // the keyboard, no digit may answer.
        return !edits && shortcut(s, ev, tx) || !tx.focus_within(COMMENT);
    }
    let Some(open) = &s.page.open else {
        return false;
    };
    if open.picks && ev.key == Key::Escape && bare {
        input::consume_key(s, ev, tx);
        s.pick_in_page();
        return true;
    }
    let typing = open.has_keys();
    if ev.key == Key::Command('k') && primary && !ev.mods.shift && s.page_asks() {
        input::consume_key(s, ev, tx);
        if let Some(open) = &mut s.page.open {
            open.pick(None);
        }
        return true;
    }
    // Everything else is the question's, whose reply has the keyboard.
    if s.question_card.is_open() && !typing && !s.moves_page(ev) {
        return false;
    }
    let chord = match ev.key {
        Key::Command(_) => !edits,
        Key::Enter => primary,
        Key::Escape => !bare,
        _ => matches!(ev.key, Key::Function(_) | Key::Modifier { .. }),
    };
    if chord {
        if !shortcut(s, ev, tx) && ev.key == Key::Command('r') && primary {
            input::consume_key(s, ev, tx);
            if let Some(open) = &s.page.open {
                open.page.reload();
            }
        }
        return true;
    }
    input::consume_key(s, ev, tx);
    let repeat = tx.key_repeat();
    if ev.key == Key::Escape && !typing {
        if !repeat {
            s.close_page(tx);
        }
        return true;
    }
    // What he pressed for the page before this one goes nowhere.
    if !s.answer_stack_takes_keys(tx) {
        return true;
    }
    let Some(open) = &mut s.page.open else {
        return true;
    };
    let page = &open.page;
    match &ev.key {
        Key::Escape => {
            page.key(ev, repeat);
            page.blur();
        }
        Key::Command('c') => page.copy(),
        Key::Command('x') if typing => page.cut(),
        Key::Command('v') if typing => {
            let run = open.run;
            tx.read_clipboard(move |s: &mut Workspace, content, _| {
                let open = s.page.open.as_ref().filter(|open| open.run == run);
                if let Some(open) = open {
                    open.page.insert(content.text());
                }
            });
        }
        _ => page.key(ev, repeat),
    }
    true
}

/// A shortcut of the app that works over what shows.
fn shortcut(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.is_answer_stack_open() {
        input::overlay_key(s, ev, tx, None)
    } else {
        input::global_key(s, ev, tx)
    }
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
