//! What he sees while he records: that it hears him, or that no sound arrives, and for how long he
//! speaks. A terminal's recording has a bar over its prompt, and the ones for an answer or a
//! task show the same beside their field.
use super::{
    dialogs,
    overlay::look,
    platform::voice,
    theme::*,
    voice_task,
    widgets::glyph,
    workspace::{NoticeTone, Workspace},
};
use rune::{Cursor, El, LineCap, LiveRev, Shape, TextStyle, Tx, canvas_with_live, el, row, text};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    time::{Duration, Instant},
};

/// A bar and at least the gap behind it.
const STEP: f32 = 5.;
const BAR: f32 = 3.;
/// As many bars as the widest meter has.
const BARS: usize = 160;
/// How many levels one bar holds.
const HOLDS: usize = 5;
/// How long the wave waits before it draws the newest level, because they come in bursts.
const LATE: f32 = 0.025;
/// How often the wave moves on.
const TICK: Duration = Duration::from_micros(16_600);
/// How far from the left edge the wave fades out.
const FADE: f32 = 20.;
/// A 16-bit sample that is off by one has -90.3 dB. Below that is digital silence, which also comes
/// from a microphone with a noise gate while he pauses.
const SILENCE: f32 = -90.;
/// No bar for a quiet room.
const FLOOR: f32 = -55.;
/// The highest bar for a voice that never gets louder. His loudest syllable sets it after that, so a
/// quiet microphone fills the wave too.
const SOFT: f32 = -32.;
/// How long nothing may arrive from the start until he reads it.
const QUIET: Duration = Duration::from_secs(2);
/// Headphones need up to 3 s until their microphone is open, and he may only think before he speaks,
/// so the alarm waits longer.
const OPENS: Duration = Duration::from_secs(6);
/// Once he was heard, silence is a pause. After so much of it he reads that nothing arrives, without
/// an alarm.
const PAUSE: Duration = Duration::from_secs(15);
/// He said something once it was at least so loud for so many levels, 0.4 s. His shortest notes
/// have half a second of that.
const SPEECH: f32 = -45.;
const SPOKEN: usize = voice::RATE * 2 / 5;
/// With Reduce Motion the meter stands still for so many levels, half a second.
const HOLD: usize = voice::RATE / 2;

pub(super) struct Level {
    since: Instant,
    /// The last time that the recorder said how loud it is, with or without a sound.
    told: Instant,
    /// The last time that a sound came.
    heard: Option<Instant>,
    /// How many levels were as loud as speech.
    loud: usize,
    /// The wave starts at the left edge and moves once it fills the row.
    from_left: bool,
    wave: Rc<RefCell<Wave>>,
    /// Draws the wave again without the rest of the window.
    drawn: LiveRev,
    /// The seconds and the words that he saw last.
    shown: Cell<Option<(u64, Hears)>>,
}

/// The levels, and where the wave is on its way through them.
struct Wave {
    /// From 0 to 1, the newest last. None is digital silence.
    levels: VecDeque<Option<f32>>,
    count: usize,
    /// When the first one came.
    first: Option<Instant>,
    /// How many seconds a level comes after its turn.
    late: f32,
    /// The loudest, in dB.
    top: f32,
}

impl Wave {
    fn push(&mut self, peak: Option<f32>, now: Instant) {
        let first = *self.first.get_or_insert(now);
        let turn = self.count as f32 / voice::RATE as f32;
        let late = now.saturating_duration_since(first).as_secs_f32() - turn;
        // A late one holds the wave back at once, so it never runs out of levels. Then it catches up.
        self.late = late.max(self.late + (late - self.late) * 0.02);
        if self.levels.len() == BARS * HOLDS {
            self.levels.pop_front();
        }
        let level = peak.map(|peak| {
            self.top = self.top.max(peak);
            ((peak - FLOOR) / (self.top - FLOOR))
                .clamp(0., 1.)
                .powf(1.4)
        });
        self.levels.push_back(level);
        self.count += 1;
    }

    /// How many levels the wave has passed, with the part of the next one.
    fn head(&self, now: Instant) -> f32 {
        let Some(first) = self.first else { return 0. };
        let since = now.saturating_duration_since(first).as_secs_f32();
        ((since - self.late - LATE) * voice::RATE as f32).clamp(0., self.count as f32)
    }

    /// The bar over the levels from `from`, as far as the wave has come. None is digital silence.
    fn bar(&self, from: i64, head: f32) -> Option<f32> {
        let gone = (self.count - self.levels.len()) as i64;
        (from..from + HOLDS as i64)
            .filter(|i| (*i as f32) < head)
            .filter_map(|i| {
                let level = (*self.levels.get(usize::try_from(i - gone).ok()?)?)?;
                Some(level * (head - i as f32).min(1.))
            })
            .reduce(f32::max)
    }

    /// The loudest of the last half second that is over.
    fn held(&self) -> Option<f32> {
        let over = self.levels.iter().rev().skip(self.count % HOLD);
        over.take(HOLD).flatten().copied().reduce(f32::max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hears {
    Sound,
    NothingYet,
    /// Only a long pause.
    NothingNow,
    /// Reason for an alarm.
    Nothing,
}

impl Hears {
    /// With the red mark and the level, and without a warning in their place.
    fn is_fine(self) -> bool {
        matches!(self, Self::Sound | Self::NothingNow)
    }
}

impl Level {
    pub fn start() -> Self {
        let since = Instant::now();
        Self {
            since,
            told: since,
            heard: None,
            loud: 0,
            from_left: false,
            wave: Rc::new(RefCell::new(Wave {
                levels: VecDeque::with_capacity(BARS * HOLDS),
                count: 0,
                first: None,
                late: 0.,
                top: SOFT,
            })),
            drawn: LiveRev::new(),
            shown: Cell::new(None),
        }
    }

    pub fn fills_from_left(self) -> Self {
        Self {
            from_left: true,
            ..self
        }
    }

    /// Whether he said something so far, and not only a click or a quiet room.
    pub fn spoke(&self) -> bool {
        self.loud >= SPOKEN
    }

    pub fn length(&self) -> Duration {
        self.since.elapsed()
    }

    /// Whether the time or the words changed. The levels draw themselves as they come.
    pub fn changed(&self) -> bool {
        let now = Some((self.length().as_secs(), self.hears(Instant::now())));
        self.shown.replace(now) != now
    }

    pub fn push(&mut self, peak: f32) {
        self.push_at(peak, Instant::now());
    }

    fn push_at(&mut self, peak: f32, now: Instant) {
        let sound = peak > SILENCE;
        self.told = now;
        if sound {
            self.heard = Some(now);
        }
        self.loud += usize::from(peak > SPEECH);
        self.wave.borrow_mut().push(sound.then_some(peak), now);
    }

    /// Moves the wave on and says whether the rest changed too.
    pub fn tick(&self, tx: &mut Tx) -> bool {
        tx.wake_after(TICK);
        self.drawn.bump();
        self.changed()
    }

    fn hears(&self, now: Instant) -> Hears {
        let since = |then| now.saturating_duration_since(then);
        if since(self.told) >= OPENS {
            return Hears::Nothing;
        }
        let quiet = since(self.heard.unwrap_or(self.since));
        match self.heard {
            Some(_) if quiet < PAUSE => Hears::Sound,
            Some(_) => Hears::NothingNow,
            None if quiet < QUIET => Hears::Sound,
            None if quiet < OPENS => Hears::NothingYet,
            None => Hears::Nothing,
        }
    }
}

/// The last seconds of his voice, the newest at the right end. With Reduce Motion the bars keep
/// their places and as many are lit as he is loud.
fn meter(s: &Workspace, level: &Level) -> El {
    let still = s.cursor_blink.reduced_motion.get();
    let (wave, from_left) = (level.wave.clone(), level.from_left);
    let (lit, dim) = (rgb(accent()), rgb(ink()).alpha(0.28));
    canvas_with_live(&level.drawn, move |[width, height], _, shape| {
        let wave = wave.borrow();
        let bar = |shape: Shape, x: f32, bar: Option<f32>, alpha: f32| {
            // The round ends add the width of a bar.
            let half = bar.map_or(0., |bar| bar * (height - BAR) / 2.) + 0.01;
            let color = if bar.is_some() { lit } else { dim };
            let middle = height / 2.;
            let ends = [[x, middle - half], [x, middle + half]];
            let color = color.alpha(color.a * alpha);
            shape.line(ends[0], ends[1], BAR, LineCap::Round, color)
        };
        // The first and the last bar stand at the edges.
        let last = ((width - BAR) / STEP) as usize;
        if still {
            let step = (width - BAR) / last as f32;
            let lit_to = wave.held().map(|loud| (loud * last as f32) as usize);
            return (0..=last).fold(shape, |shape, i| {
                let lit = lit_to.is_some_and(|to| i <= to).then_some(0.5);
                bar(shape, BAR / 2. + i as f32 * step, lit, 1.)
            });
        }
        let head = wave.head(Instant::now());
        let newest = (head / HOLDS as f32).floor() as i64;
        // How far the wave is past the left edge. Until then it stands still.
        let past = head / HOLDS as f32 * STEP - (width - BAR);
        let (free, out) = if from_left {
            (past.min(0.), (past / FADE).clamp(0., 1.))
        } else {
            (0., 1.)
        };
        (0..=last as i64).fold(shape, |shape, i| {
            let from = (newest - i) * HOLDS as i64;
            if from_left && from < 0 {
                return shape;
            }
            // In bars. Each comes in at the right edge and goes out at the left one.
            let age = (head - from as f32) / HOLDS as f32;
            let x = width - BAR / 2. - age * STEP + free;
            let edge = ((x - BAR / 2.) / FADE).clamp(0., 1.);
            let alpha = age.min(1.) * (1. - out * (1. - edge));
            bar(shape, x, wave.bar(from, head), alpha)
        })
    })
    .label("Microphone level")
}

/// Marks a recording.
fn dot() -> El {
    el().size(10., 10.).radius(5.).fill(rgb(danger()))
}

/// The same beside the level, where the warning stands in its place.
fn mark(level: &Level) -> Option<El> {
    level.hears(Instant::now()).is_fine().then(dot)
}

/// Says after a long pause that nothing arrives, beside the level.
fn calm(words: &str, size: f32) -> El {
    text(words)
        .key("voice-silent")
        .role("status")
        .font(medium(size).lh(20.))
        .color(rgb(muted()))
}

fn said(hears: Hears) -> Option<&'static str> {
    match hears {
        Hears::Sound => None,
        Hears::NothingYet => Some("No sound yet"),
        Hears::NothingNow => Some("No sound right now"),
        Hears::Nothing => Some("We can’t hear you. Check your microphone."),
    }
}

/// His level, or in its place that no sound arrives.
fn hearing(s: &Workspace, level: &Level, height: f32, size: f32) -> El {
    let hears = level.hears(Instant::now());
    let Some(words) = said(hears) else {
        return meter(s, level).h(height);
    };
    if hears.is_fine() {
        return row()
            .gap(10.)
            .center_y()
            .child(meter(s, level).h(height).grow(1.).min_w(0.))
            .child(calm(words, size));
    }
    let color = rgb(chip_ink(warning()));
    row()
        .key("voice-silent")
        .role("status")
        .min_h(height)
        .gap(8.)
        .center_y()
        .transition(no_presence())
        // Its ink begins where the bars do.
        .child(glyph(&dialogs::ALERT, 18., color).ml(-1.))
        .child(
            text(words)
                .font(TextStyle::new(size, 620.).lh(size + 5.))
                .color(color)
                .wrap()
                .shrink(),
        )
}

pub(super) fn clock(length: Duration) -> String {
    let seconds = length.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The fill behind a recording: another one while nothing is heard.
pub(super) fn fill(level: &Level) -> rune::Color {
    if level.hears(Instant::now()) == Hears::Nothing {
        rgb(warning()).alpha(0.22)
    } else {
        rgb(accent()).alpha(0.28)
    }
}

/// The mark and the level of a recording, before its time. The note of a comment has little room.
pub(super) fn beside(s: &Workspace, level: &Level, small: bool) -> El {
    let (wide, paused, most, size) = if small {
        (64., 170., 190., 13.)
    } else {
        (160., 300., 420., 15.)
    };
    let hearing = hearing(s, level, 24., size);
    let hearing = match level.hears(Instant::now()) {
        Hears::Sound => hearing.w(wide),
        Hears::NothingNow => hearing.w(paused),
        _ => hearing.max_w(most),
    };
    row()
        .mr(4.)
        .gap(10.)
        .center_y()
        .children(mark(level))
        .child(hearing)
}

/// A recording as wide as the field above it.
pub(super) fn strip(s: &Workspace, level: &Level, time: El) -> El {
    row()
        .key("voice-strip")
        .w_full()
        .h(44.)
        .px(14.)
        .gap(12.)
        .center_y()
        .radius(10.)
        .continuous_corners()
        .fill(fill(level))
        .children(mark(level))
        .child(hearing(s, level, 28., 15.).grow(1.).shrink().min_w(0.))
        .child(time)
}

/// The mark and the level of a recording, over all the room before its time.
pub(super) fn wide(s: &Workspace, level: &Level) -> El {
    row()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(14.)
        .center_y()
        .children(mark(level))
        .child(hearing(s, level, 40., 14.).grow(1.).shrink().min_w(0.))
}

/// How high the bar is. Over a prompt it covers the line that he types in and the rules around it.
const HIGH: f32 = 56.;
/// Under the bar, and beside it where a pane is narrow.
const GAP: f32 = 6.;
/// The mark, the wave and the time.
const SHORT: f32 = 320.;
/// For the words about a recording that failed.
const WIDE: f32 = 640.;
/// The words about silence need so much, on two lines. In a narrower pane the bar stands over its neighbour too.
const NARROW: f32 = 340.;
const MARK: f32 = 18.;
/// Between the parts, and at the round ends.
const APART: f32 = 12.;
const START: f32 = 18.;
const END: f32 = 22.;
/// Between the microphone and the edges of the corner.
const CORNER: f32 = 16.;

fn words() -> TextStyle {
    TextStyle::new(14., 620.).lh(20.)
}

fn width(text: &str, style: TextStyle) -> f32 {
    rune::text::measure(text, &[], style, None).0.ceil()
}

fn frame(key: &'static str, [width, height]: [f32; 2], radius: f32) -> El {
    glass(rune::col().key(key).w(width).h(height), radius, false)
        // What is behind it is text, which would show through.
        .fill(rgb(popover()))
        .transition(pop_in())
        .cursor(Cursor::Default)
        .preserve_focus_on_press(true)
        // A click on it isn't for the terminal behind.
        .on_press(|_: &mut Workspace| {})
}

/// What he records for the terminal of an agent, or that it failed, in a row of at most this width.
/// It stays while he looks at other tabs.
fn bar(s: &Workspace, most: f32) -> Option<(El, [f32; 2])> {
    if let Some(text) = s.lost_voice_note() {
        return Some(lost_bar(text, most));
    }
    let (level, tab) = s.recorded_for()?;
    let hears = level.hears(Instant::now());
    let silent = hears == Hears::Nothing;
    let on = if silent { on_warning() } else { ink() };
    let time = clock(level.length());
    let figures = TextStyle::new(15., 620.).lh(20.);
    // As wide with any digits.
    let long = width(&time.replace(|c: char| c.is_ascii_digit(), "0"), figures);
    let said = said(hears);
    let width = match said {
        Some(said) if !hears.is_fine() => {
            (START + MARK + APART + width(said, words()) + APART + long + END).max(SHORT)
        }
        _ => SHORT,
    };
    let size = [width.min(most), HIGH];
    let mark = if hears.is_fine() {
        dot()
    } else {
        let alert = if silent { on } else { chip_ink(warning()) };
        glyph(&dialogs::ALERT, MARK, rgb(alert))
    };
    let wave = hears.is_fine().then(|| {
        let wave = meter(s, level).key("voice-wave").h(40.);
        wave.grow(1.).min_w(0.)
    });
    let said = said.map(|said| {
        if hears.is_fine() {
            return calm(said, 14.);
        }
        text(said)
            .key("voice-silent")
            .role("status")
            .font(words())
            .color(rgb(on))
            .wrap()
            .grow(1.)
            .shrink()
    });
    let time = text(time)
        .key("voice-time")
        .font(figures)
        .font_features([look::TABULAR])
        .color(rgb(on));
    let mut bar = frame("voice-bar", size, HIGH / 2.).label(format!("Recording for {tab}"));
    if silent {
        bar = bar.fill(rgb(warning())).border(1., rgb(warning()));
    }
    let bar = bar.child(
        row()
            .w_full()
            .h(HIGH)
            .pl(START)
            .pr(END)
            .gap(APART)
            .center_y()
            .child(row().key("voice-mark").w(MARK).center().child(mark))
            .children(wave)
            .children(said)
            .child(time),
    );
    Some((bar, size))
}

/// Says until he closes it or records again that nothing was recorded.
fn lost_bar(words: &str, most: f32) -> (El, [f32; 2]) {
    let font = medium(13.).lh(18.);
    let around = 12. + MARK + 8. + 8. + 28. + 4.;
    let (wide, high) = rune::text::measure(words, &[], font, Some(most - around));
    let size = [(wide.ceil() + around).min(most), (high + 18.).max(HIGH)];
    let bar = frame("voice-lost", size, 16.)
        .role("status")
        .fill(rgb(mix(danger(), popover(), 0.16)))
        .border(1., rgb(danger()))
        .child(
            row()
                .grow(1.)
                .pl(12.)
                .pr(4.)
                .gap(8.)
                .center_y()
                .child(
                    row()
                        .w(MARK)
                        .center()
                        .child(dialogs::notice_icon(NoticeTone::Error)),
                )
                .child(
                    text(words.to_owned())
                        .font(font)
                        .color(rgb(ink()))
                        .wrap()
                        .grow(1.)
                        .shrink(),
                )
                .child(
                    row()
                        .key("voice-lost-close")
                        .role("button")
                        .label("Dismiss")
                        .size(28., 28.)
                        .center()
                        .radius(7.)
                        .hover(tint(0.08))
                        .cursor(Cursor::Pointer)
                        .preserve_focus_on_press(true)
                        .on_press(|s: &mut Workspace, _: &mut Tx| s.forget_lost_voice_note())
                        .child(glyph(&CLOSE, 13., rgb(ink()))),
                ),
        );
    (bar, size)
}

fn on_warning() -> u32 {
    let contrast = |ink| rex_rune::color::contrast(ink, warning());
    if contrast(ground()) > contrast(ink()) {
        ground()
    } else {
        ink()
    }
}

/// Answer Stack and a page have fields of their own at the bottom, so there it is with the notices.
fn among_notices(s: &Workspace) -> bool {
    s.overlay.is_some() || s.page.is_shown()
}

pub(super) fn notice(s: &Workspace) -> Option<(El, [f32; 2])> {
    among_notices(s).then(|| bar(s, NARROW)).flatten()
}

fn microphone(s: &Workspace) -> [f32; 4] {
    let [left, top, room, high] = s.slots.area;
    let [x, y] = [left + room, top + high].map(|end| end - CORNER - voice_task::SIZE);
    [x, y, voice_task::SIZE, voice_task::SIZE]
}

/// A search field is drawn at `bar`. In the corner, the microphone would cover its buttons.
pub(super) fn make_way(s: &Workspace, bar: [f32; 4]) {
    let [x, y, w, h] = microphone(s);
    if bar[0] < x + w && x < bar[0] + bar[2] && bar[1] < y + h && y < bar[1] + bar[3] {
        s.voice_task.searched.set(true);
    }
}

/// The bar at the bottom of the pane that he records for, where he looks while he speaks. While
/// that pane is out of sight, it is at the bottom of all panes. Without a recording the microphone
/// for a new task is in the corner. After [`super::panes::area`], which knows where the pane is.
pub(super) fn over_panes(s: &Workspace, toasts: &mut Option<dialogs::Toasts>) -> Option<El> {
    let all = s.slots.area;
    let (pane, prompt) = s.take_voice_pane().unwrap_or((all, None));
    let searched = s.voice_task.searched.take();
    if among_notices(s) {
        return None;
    }
    let [left, _, room, _] = all;
    let most = room - 2. * GAP;
    let (el, [x, y, width, height]) = if let Some((bar, [width, height])) =
        bar(s, (pane[2] - 2. * GAP).clamp(NARROW, WIDE).min(most))
    {
        let x = (pane[0] + (pane[2] - width) / 2.)
            .min(left + room - GAP - width)
            .max(left + GAP);
        // Over the line that he types in, as nobody types while he speaks. The words below it stay.
        let lowest = pane[1] + pane[3] - GAP - height;
        let y = prompt.map_or(lowest, |middle| {
            (middle - height / 2.).min(lowest).max(pane[1] + GAP)
        });
        (bar, [x, y, width, height])
    } else if searched {
        return None;
    } else {
        (voice_task::button(s)?, microphone(s))
    };
    if let Some(toasts) = toasts {
        toasts.avoid([x, y, width, height]);
    }
    Some(el.absolute(x, y))
}

impl Workspace {
    /// Starts the recorder. What it hears goes to `heard`.
    pub(super) fn record(
        &mut self,
        finished: impl FnOnce(&mut Self, Option<Vec<u8>>, &mut Tx) + Send + Sync + 'static,
        heard: impl Fn(&mut Self) -> Option<&mut Level> + Copy + Send + Sync + 'static,
    ) -> Option<voice::Recorder> {
        let program = self.spoken.recorder().to_owned();
        let (ends, hears) = (self.handle.clone(), self.handle.clone());
        let recorder = voice::start(
            &program,
            Box::new(move |sound| ends.update(move |s, tx| finished(s, sound, tx))),
            Box::new(move |peak| {
                hears.update_if(move |s, _| {
                    heard(s).is_some_and(|level| {
                        level.push(peak);
                        level.changed()
                    })
                })
            }),
        );
        match recorder {
            Ok(recorder) => {
                self.forget_lost_voice_note();
                self.notices.retain(|n| !n.text.starts_with(LOST));
                Some(recorder)
            }
            Err(error) => {
                let text = format!("Couldn’t start {program}. {error}");
                if !self.say_in_dialog(text.clone()) {
                    self.notify(text);
                }
                None
            }
        }
    }

    /// Stays until he closes it or records again.
    pub(super) fn lost_recording(&mut self) {
        let text = lost(None);
        self.push_sticky_notice(&text, NoticeTone::Error);
        self.say_in_dialog(text);
    }

    /// One recording runs at a time, and another one neither sends nor drops it.
    pub(super) fn still_records(&mut self, tab: &str) {
        let text = format!("We’re still recording for “{tab}”. Send or cancel that note first.");
        if !self.say_in_dialog(text.clone()) {
            self.inform(text);
        }
    }

    /// Open project and a new task cover the notices and the bar.
    pub(super) fn say_in_dialog(&mut self, text: String) -> bool {
        let covered = self.chooses_project() || self.composes_task();
        let panel = self.panel.as_mut().filter(|_| covered);
        panel.map(|panel| panel.error = Some(text)).is_some()
    }
}

const LOST: &str = "We couldn’t record your voice note";

pub(super) fn lost(tab: Option<&str>) -> String {
    let tab = tab.map(|tab| format!(" for {tab}")).unwrap_or_default();
    format!("{LOST}{tab}. Nothing was sent. Check your microphone.")
}

#[cfg(test)]
#[path = "voice_level_tests.rs"]
mod tests;
