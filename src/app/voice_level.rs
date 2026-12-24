//! What he sees while he records: that it hears him, or that no sound arrives, and for how long he
//! speaks. A terminal's recording has a bar at the bottom of its pane, and the ones for an answer or a
//! task show the same beside their field.
use super::{
    dialogs, keycaps,
    overlay::look,
    platform::voice,
    theme::*,
    voice_note,
    widgets::glyph,
    workspace::{NoticeTone, Workspace},
};
use rune::{Cursor, El, LineCap, Shape, TextStyle, Tx, canvas_with, el, row, text};
use std::{
    cell::Cell,
    collections::VecDeque,
    time::{Duration, Instant},
};

/// A bar and at least the gap behind it.
const STEP: f32 = 5.;
const BAR: f32 = 3.;
/// As many bars as the widest meter has.
const BARS: usize = 160;
/// A 16-bit sample that is off by one has -90.3 dB. Below that is digital silence, which also comes
/// from a microphone with a noise gate while he pauses.
const SILENCE: f32 = -90.;
/// No bar for a quiet room.
const FLOOR: f32 = -55.;
/// How long nothing may arrive from the start until he reads it.
const QUIET: Duration = Duration::from_secs(2);
/// Headphones need up to 3 s until their microphone is open, and he may only think before he speaks,
/// so the alarm waits longer.
const OPENS: Duration = Duration::from_secs(6);
/// Once he was heard, silence is a pause. After so much of it he reads that nothing arrives, without
/// an alarm.
const PAUSE: Duration = Duration::from_secs(15);
/// With Reduce Motion the meter stands still for so many levels, about half a second.
const HOLD: usize = 8;

pub(super) struct Level {
    since: Instant,
    /// The last time that the recorder said how loud it is, with or without a sound.
    told: Instant,
    /// The last time that a sound came.
    heard: Option<Instant>,
    /// From 0 to 1, the newest last. None is digital silence.
    bars: VecDeque<Option<f32>>,
    count: usize,
    /// The seconds and the words that he saw last.
    shown: Cell<Option<(u64, Hears)>>,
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
            bars: VecDeque::with_capacity(BARS),
            count: 0,
            shown: Cell::new(None),
        }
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
        if self.bars.len() == BARS {
            self.bars.pop_front();
        }
        // Squared, so that syllables stand out from what is between them.
        let bar = (1. - peak / FLOOR).clamp(0., 1.).powi(2);
        self.bars.push_back(sound.then_some(bar));
        self.count += 1;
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

    /// The loudest of the last half second that is over.
    fn held(&self) -> Option<f32> {
        let over = self.bars.iter().rev().skip(self.count % HOLD);
        over.take(HOLD).flatten().copied().reduce(f32::max)
    }
}

/// The last seconds of his voice, the newest at the right end. With Reduce Motion the bars keep
/// their places and as many are lit as he is loud.
fn meter(s: &Workspace, level: &Level) -> El {
    let still = s.cursor_blink.reduced_motion.get();
    let bars: Vec<_> = level.bars.iter().rev().copied().collect();
    let held = level.held();
    let (lit, dim) = (rgb(accent()), rgb(ink()).alpha(0.28));
    canvas_with(move |[width, height], _| {
        // The first and the last bar stand at the edges.
        let last = ((width - BAR) / STEP) as usize;
        let step = (width - BAR) / last as f32;
        let lit_to = held.map(|loud| (loud * last as f32) as usize);
        (0..=last).fold(Shape::new(), |shape, i| {
            let bar = if still {
                lit_to.is_some_and(|to| last - i <= to).then_some(0.5)
            } else {
                bars.get(i).copied().flatten()
            };
            let x = width - BAR / 2. - i as f32 * step;
            // The round ends add the width of a bar.
            let half = bar.map_or(0., |bar| bar * (height - BAR) / 2.);
            let middle = height / 2.;
            let color = if bar.is_some() { lit } else { dim };
            shape.line(
                [x, middle - half - 0.01],
                [x, middle + half + 0.01],
                BAR,
                LineCap::Round,
                color,
            )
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

/// How high the bar is, so that it covers the hint and the edge below an agent's prompt but not what
/// he types there.
const HIGH: f32 = 36.;
/// Under the bar, and beside it where a pane is narrow.
const GAP: f32 = 6.;
/// Wide enough to notice, and for a name beside the words about silence.
const WIDE: f32 = 740.;
/// The words about silence need so much. In a narrower pane the bar stands over its neighbour too.
const NARROW: f32 = 340.;
/// The least of the wave, of one that moves enough to see, and of a name that says something.
const WAVE: f32 = 80.;
const FEW: f32 = 40.;
const NAME: f32 = 48.;
/// The mark and the space around it, then between the parts.
const LEAD: f32 = 38.;
const APART: f32 = 12.;
/// A line of the wave or the words above the rest.
const LINE: f32 = 24.;

fn words() -> TextStyle {
    TextStyle::new(14., 620.).lh(20.)
}

fn wide(text: &str, style: TextStyle) -> f32 {
    rune::text::measure(text, &[], style, None).0.ceil()
}

struct Action {
    key: &'static str,
    label: &'static str,
    icon: &'static rune::Icon,
    chords: keycaps::Chords,
}

impl Action {
    /// In a narrow bar an icon says what the key does.
    fn width(&self, small: bool) -> f32 {
        let label = wide(self.label, medium(12.5));
        let caps = keycaps::width(&self.chords);
        match (self.chords.is_empty(), small) {
            (true, _) => label + 16.,
            (false, true) => caps + 14. + 6. + 16.,
            (false, false) => caps + label + 8. + 16.,
        }
    }

    fn button(self, small: bool, press: impl Fn(&mut Workspace, &mut Tx) + 'static) -> El {
        let caps = !self.chords.is_empty();
        let icon = small && caps;
        row()
            .key(self.key)
            .role("button")
            .label(self.label)
            .h(28.)
            .w(self.width(small))
            .center()
            .gap(if small { 6. } else { 8. })
            .radius(7.)
            .continuous_corners()
            .fill(rgb(mix(ink(), popover(), 0.08)))
            .hover_fill(rgb(mix(ink(), popover(), 0.14)))
            .press_fill(rgb(mix(ink(), popover(), 0.2)))
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(press)
            .children(icon.then(|| glyph(self.icon, 14., rgb(ink()))))
            .children(caps.then(|| keycaps::keycaps(&self.chords, false)))
            .children((!icon).then(|| {
                text(self.label)
                    .font(medium(12.5).lh(16.))
                    .color(rgb(ink()))
            }))
    }
}

fn frame(key: &'static str, width: f32, height: f32) -> El {
    glass(rune::col().key(key).w(width).h(height), 10., false)
        // What is behind it is text, which would show through.
        .fill(rgb(popover()))
        .transition(pop_in())
        .cursor(Cursor::Default)
        .preserve_focus_on_press(true)
        // A click that misses a button isn't for the terminal behind.
        .on_press(|_: &mut Workspace| {})
}

/// What he records for the terminal of an agent, or that it failed, in a row of at most this width.
/// It stays while he looks at other tabs.
fn bar(s: &Workspace, most: f32) -> Option<(El, [f32; 2])> {
    if let Some(text) = s.lost_voice_note() {
        return Some(lost_bar(text, most));
    }
    let (level, tab, here) = s.recorded_for()?;
    let hears = level.hears(Instant::now());
    let silent = hears == Hears::Nothing;
    let send = Action {
        key: "voice-send",
        label: "Send",
        icon: &PROJECT_SEND,
        chords: if s.microphone_has_shortcut() {
            Vec::new()
        } else {
            s.shortcut_chords(voice_note::ACTION, &serde_json::Value::Null)
        },
    };
    let cancel = Action {
        key: "voice-cancel",
        label: "Cancel",
        icon: &CLOSE,
        chords: here.then(|| vec!["Esc".into()]).into_iter().collect(),
    };
    let time = clock(level.length());
    let figures = TextStyle::new(15., 620.).lh(20.);
    let long = wide(&time, figures);
    let buttons = |small| send.width(small) + 4. + cancel.width(small) + 4.;
    let rest = |small| most - LEAD - APART - long - APART - buttons(small);
    let small = rest(false) < NAME + APART + WAVE;
    let rest = rest(small);
    let said = said(hears);
    let needs = match said {
        None => rest.clamp(FEW, WAVE),
        Some(said) if hears.is_fine() => wide(said, medium(14.)) + APART + FEW,
        Some(said) => wide(said, words()),
    };
    // The wave and the words get a line of their own before there is too little of them.
    let above = needs > rest;
    let room = if above { rest } else { rest - needs - APART };
    let on = if silent { on_warning() } else { ink() };
    let alert = if silent { on } else { chip_ink(warning()) };
    let name = (room >= NAME).then(|| {
        let title = format!("Recording for {tab}");
        text(tab)
            .key("voice-tab")
            .label(title.clone())
            .font(medium(13.).lh(20.))
            .color(rgb(on))
            .max_w(room.min(220.))
            .truncate()
            .help_when_truncated(title)
    });
    let said = said.map(|said| {
        if hears.is_fine() {
            return calm(said, 14.);
        }
        text(said)
            .key("voice-silent")
            .role("status")
            .font(words())
            .color(rgb(alert))
    });
    let wave = hears.is_fine().then(|| {
        let height = if above { 16. } else { 26. };
        let wave = meter(s, level).key("voice-wave").h(height);
        wave.grow(1.).min_w(0.)
    });
    let heard = row()
        .key("voice-heard")
        .grow(1.)
        .min_w(0.)
        .gap(APART)
        .center_y()
        .children(wave)
        .children(said);
    let mark = || {
        let mark = if hears.is_fine() {
            dot()
        } else {
            glyph(&dialogs::ALERT, 18., rgb(alert))
        };
        // Both stand in the same place, so the name does.
        row().key("voice-mark").w(18.).center().child(mark)
    };
    let line = || row().w_full().pl(12.).pr(4.).center_y();
    let time = text(time)
        .key("voice-time")
        .font(figures)
        .font_features([look::TABULAR])
        .color(rgb(on));
    let height = HIGH + if above { LINE } else { 0. };
    let mut bar = frame("voice-bar", most, height).label("Recording");
    if silent {
        bar = bar.fill(rgb(warning())).border(1., rgb(warning()));
    }
    let (over, beside) = if above {
        (Some(heard.mr(8.)), el().grow(1.))
    } else {
        (None, heard)
    };
    let bar = bar
        .children(over.map(|heard| {
            line()
                .key("voice-over")
                .h(LINE)
                .pt(4.)
                .gap(8.)
                .child(mark())
                .child(heard)
        }))
        .child(
            line()
                .key("voice-row")
                .h(HIGH)
                .child(
                    if above {
                        row().key("voice-mark").w(18.)
                    } else {
                        mark()
                    }
                    .mr(8.),
                )
                .children(name.map(|name| name.mr(APART)))
                .child(beside)
                .child(time.mx(APART))
                .child(send.button(small, |s, _| {
                    s.finish_voice_note();
                }))
                .child(cancel.button(small, |s, _| s.cancel_voice_note()).ml(4.)),
        );
    Some((bar, [most, height]))
}

/// Says until he closes it or records again that nothing was recorded.
fn lost_bar(words: &str, most: f32) -> (El, [f32; 2]) {
    let font = medium(13.).lh(18.);
    let around = LEAD + 8. + 28. + 4.;
    let (wide, high) = rune::text::measure(words, &[], font, Some(most - around));
    let size = [(wide.ceil() + around).min(most), (high + 18.).max(HIGH)];
    let bar = frame("voice-lost", size[0], size[1])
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
                        .w(18.)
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

pub(super) const NOTICE: f32 = NARROW;

pub(super) fn notice(s: &Workspace) -> Option<(El, f32)> {
    let (bar, [_, height]) = among_notices(s).then(|| bar(s, NOTICE)).flatten()?;
    Some((bar, height))
}

/// The bar at the bottom of the pane that he records for, where he looks while he speaks. While
/// that pane is out of sight, it is at the bottom of all panes. After [`super::panes::area`],
/// which knows where the pane is.
pub(super) fn over_panes(s: &Workspace, toasts: &mut Option<dialogs::Toasts>) -> Option<El> {
    let all = s.slots.area;
    let pane = s.take_voice_pane().unwrap_or(all);
    if among_notices(s) {
        return None;
    }
    let [left, _, room, _] = all;
    let most = (pane[2] - 2. * GAP)
        .clamp(NARROW, WIDE)
        .min(room - 2. * GAP);
    let (bar, [width, height]) = bar(s, most)?;
    let x = (pane[0] + (pane[2] - width) / 2.)
        .min(left + room - GAP - width)
        .max(left + GAP);
    let y = pane[1] + pane[3] - GAP - height;
    if let Some(toasts) = toasts {
        toasts.avoid([x, y, width, height]);
    }
    Some(bar.absolute(x, y))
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
                hears.update(move |s, _| {
                    if let Some(level) = heard(s) {
                        level.push(peak);
                    }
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
                self.notify(format!("Couldn’t start {program}. {error}"));
                None
            }
        }
    }

    /// Stays until he closes it or records again.
    pub(super) fn lost_recording(&mut self) {
        let text = lost(None);
        self.push_sticky_notice(&text, NoticeTone::Error);
        self.say_in_project(text);
    }

    /// One recording runs at a time, and another one neither sends nor drops it.
    pub(super) fn still_records(&mut self, tab: &str) {
        let text = format!("We’re still recording for “{tab}”. Send or cancel that note first.");
        if !self.say_in_project(text.clone()) {
            self.inform(text);
        }
    }

    /// Open project covers the notices and the bar.
    pub(super) fn say_in_project(&mut self, text: String) -> bool {
        let covered = self.chooses_project();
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
