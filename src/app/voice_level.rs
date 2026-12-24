//! What he sees while he records: that it hears him, or that no sound arrives, and for how long he
//! speaks. A terminal's recording has a card where the notices are, and the ones for an answer or a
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
    collections::VecDeque,
    time::{Duration, Instant},
};

/// A bar and at least the gap behind it.
const STEP: f32 = 5.;
const BAR: f32 = 3.;
/// As many bars as the widest meter has.
const BARS: usize = 160;
/// A 16-bit sample that is off by one has -90.3 dB. A microphone that is on never gets that quiet.
const SILENCE: f32 = -90.;
/// No bar for a quiet room.
const FLOOR: f32 = -55.;
/// How long nothing may arrive until he reads it.
const QUIET: Duration = Duration::from_secs(2);
/// Headphones need up to 3 s until their microphone is open, which is no reason for an alarm.
const OPENS: Duration = Duration::from_millis(3500);
/// With Reduce Motion the meter stands still for so many levels, about half a second.
const HOLD: usize = 8;

pub(super) struct Level {
    since: Instant,
    /// The last time that a sound came.
    heard: Option<Instant>,
    /// From 0 to 1, the newest last. None is digital silence.
    bars: VecDeque<Option<f32>>,
    count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hears {
    Sound,
    NothingYet,
    Nothing,
}

impl Level {
    pub fn start() -> Self {
        Self {
            since: Instant::now(),
            heard: None,
            bars: VecDeque::with_capacity(BARS),
            count: 0,
        }
    }

    pub fn length(&self) -> Duration {
        self.since.elapsed()
    }

    pub fn push(&mut self, peak: f32) {
        self.push_at(peak, Instant::now());
    }

    fn push_at(&mut self, peak: f32, now: Instant) {
        let sound = peak > SILENCE;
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
        let quiet = now.saturating_duration_since(self.heard.unwrap_or(self.since));
        match self.heard {
            _ if quiet < QUIET => Hears::Sound,
            None if quiet < OPENS => Hears::NothingYet,
            _ => Hears::Nothing,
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
    (level.hears(Instant::now()) == Hears::Sound).then(dot)
}

/// His level, or in its place that no sound arrives.
fn hearing(s: &Workspace, level: &Level, height: f32, size: f32) -> El {
    let words = match level.hears(Instant::now()) {
        Hears::Sound => return meter(s, level).h(height),
        Hears::NothingYet => "No sound yet",
        Hears::Nothing => "We can’t hear you. Check your microphone.",
    };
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
    let (wide, most, size) = if small {
        (64., 190., 13.)
    } else {
        (160., 420., 15.)
    };
    let hearing = hearing(s, level, 24., size);
    let mark = mark(level);
    let hearing = match mark {
        Some(_) => hearing.w(wide),
        None => hearing.max_w(most),
    };
    row()
        .mr(4.)
        .gap(10.)
        .center_y()
        .children(mark)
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

fn action(
    key: &'static str,
    label: &'static str,
    caps: Option<El>,
    press: impl Fn(&mut Workspace, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .h(28.)
        .grow(1.)
        .center()
        .gap(8.)
        .radius(8.)
        .continuous_corners()
        .fill(tint(0.06))
        .hover_fill(tint(0.10))
        .press_fill(tint(0.14))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press(press)
        .children(caps)
        .child(text(label).font(medium(12.5).lh(16.)).color(rgb(ink())))
}

/// How wide the card is, as a notice of more than a line.
pub(super) const WIDTH: f32 = 340.;
const CARD: f32 = 138.;

/// What he records for the terminal of an agent, with its height. It stays while he looks at other
/// tabs.
pub(super) fn card(s: &Workspace) -> Option<(El, f32)> {
    let (level, tab, here) = s.recorded_for()?;
    let silent = level.hears(Instant::now()) == Hears::Nothing;
    let title = format!("Recording for {tab}");
    let chords = s.shortcut_chords(voice_note::ACTION, &serde_json::Value::Null);
    let send = (!chords.is_empty()).then(|| keycaps::keycaps(&chords, false));
    let cancel = here.then(|| keycaps::keycap("Esc", false));
    let mut card = glass(
        rune::col()
            .key("voice-card")
            .w(WIDTH)
            .h(CARD)
            .px(14.)
            .py(14.)
            .justify_between(),
        12.,
        false,
    )
    .transition(pop_in())
    .preserve_focus_on_press(true);
    if silent {
        card = card
            .fill(rgb(mix(warning(), popover(), 0.16)))
            .border(1., rgb(warning()));
    }
    Some((
        card.child(
            row().h(20.).gap(10.).center_y().child(dot()).child(
                text(title.clone())
                    .font(medium(13.).lh(20.))
                    .color(rgb(ink()))
                    .role("status")
                    .truncate()
                    .shrink()
                    .help_when_truncated(title),
            ),
        )
        .child(
            row()
                .h(40.)
                .gap(14.)
                .center_y()
                .child(hearing(s, level, 40., 15.).grow(1.).shrink().min_w(0.))
                .child(
                    text(clock(level.length()))
                        .key("voice-time")
                        .font(TextStyle::new(24., 620.).lh(40.))
                        .font_features([look::TABULAR])
                        .color(rgb(ink())),
                ),
        )
        .child(
            row()
                .gap(8.)
                .child(action("voice-send", "Send", send, |s, _| {
                    s.finish_voice_note();
                }))
                .child(action("voice-cancel", "Cancel", cancel, |s, _| {
                    s.cancel_voice_note();
                })),
        ),
        CARD,
    ))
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
                self.notices.retain(|n| !n.text.starts_with(LOST));
                Some(recorder)
            }
            Err(error) => {
                self.notify(format!("Couldn’t start {program}. {error}"));
                None
            }
        }
    }

    /// Stays until he closes it or records again. Open project covers the notices, so it says so
    /// itself.
    pub(super) fn lost_recording(&mut self, tab: Option<&str>) {
        let tab = tab.map(|tab| format!(" for {tab}")).unwrap_or_default();
        let text = format!("{LOST}{tab}. Nothing was sent. Check your microphone.");
        let covered = self.chooses_project();
        match self.panel.as_mut().filter(|_| covered) {
            Some(panel) => panel.error = Some(text),
            None => _ = self.push_sticky_notice(&text, NoticeTone::Error),
        }
    }
}

const LOST: &str = "We couldn’t record your voice note";

#[cfg(test)]
#[path = "voice_level_tests.rs"]
mod tests;
