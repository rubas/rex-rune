//! The look that Answer Stack and a page's own frame share: one surface, one grid and few type
//! sizes. Line heights are even and boxes too, so the capitals of a line stand in the middle of
//! its box at 1x and at 2x.
use crate::app::{
    theme::{self, *},
    workspace::Workspace,
};
use rune::{Color, Cursor, El, Icon, TextStyle, Tx, el, icon, row, text};

/// What the frame takes of a window, with the grid that its header and its bar share.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) struct Frame {
    pub size: [f32; 2],
    /// Beside what is wider than the grid.
    pub edge: f32,
    pub grid: f32,
    pub header: f32,
}

/// The widest grid: a page has the whole window, and the eye still finds the answers together.
const WIDEST: f32 = 1120.;
/// What shows of the window around the frame.
const MARGIN: f32 = 8.;
/// Below this grid the header shows the agent alone, and the bar's actions have their own line.
pub(in crate::app) const NARROW: f32 = 800.;
const RADIUS: f32 = 16.;

impl Frame {
    /// The same for every pane and every view, so nothing moves from one to the next.
    pub fn of([width, height]: [f32; 2]) -> Self {
        let size = [width, height].map(|side| (side - 2. * MARGIN).max(1.));
        let edge = if size[0] >= NARROW { 24. } else { 16. };
        Self {
            size,
            edge,
            grid: (size[0] - 2. * edge).clamp(1., WIDEST),
            header: match size[0] {
                w if w >= 1100. => 56.,
                w if w >= NARROW => 52.,
                _ => 48.,
            },
        }
    }

    /// How far below the top and left of the right edge of the window a notice stands in front
    /// of the frame: below its header and on its grid.
    pub fn corner(&self, [width, height]: [f32; 2]) -> [f32; 2] {
        let above = (height - self.size[1]) / 2.;
        let beside = (width - self.size[0]) / 2.;
        [above + self.header + 12., beside + self.side()]
    }

    /// Beside the grid.
    pub fn side(&self) -> f32 {
        (self.size[0] - self.grid) / 2.
    }
}

/// `content` in the middle of the window, over a scrim that closes it. He pressed a key to see it,
/// so it is all there at once, and so is what follows in it.
pub(in crate::app) fn over(
    key: &'static str,
    close: impl Fn(&mut Workspace, &mut Tx) + Copy + 'static,
    content: El,
) -> El {
    let scrim = el()
        .key(format!("{key}-scrim"))
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .fill(Color::BLACK.alpha(if palette().dark { 0.56 } else { 0.34 }))
        .preserve_focus_on_press(true)
        .on_press(close)
        .on_secondary_press(move |s: &mut Workspace, _, tx: &mut Tx| close(s, tx))
        .on_wheel(|_: &mut Workspace, _, _| true);
    el().key(format!("{key}-layer"))
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .center()
        .transition(no_presence())
        .instant_entrances()
        .instant_changes()
        .child(scrim)
        .child(content)
}

/// The frame around a header, a pane or a page, and what answers it.
pub(in crate::app) fn framed(key: &'static str, name: String, frame: &Frame, inside: El) -> El {
    let [width, height] = frame.size;
    el().key(key)
        .role("dialog")
        .label(name)
        .size(width, height)
        .fill(rgb(surface()))
        .radius(RADIUS)
        .continuous_corners()
        .box_shadow(shadow(0., 18., 60., drop_shadow(0.56)))
        .preserve_focus_on_press(true)
        .on_press(|_: &mut Workspace| {})
        .child(inside.w_full().h_full().clip_rounded(RADIUS))
}

/// The header and the bar: a little ink over the ground.
pub(in crate::app) fn surface() -> u32 {
    let p = palette();
    mix(p.ink, p.ground, if p.dark { 0.06 } else { 0.03 })
}

/// A choice, with this much more ink under the pointer.
pub(in crate::app) fn raised(more: f32) -> Color {
    let ink = if palette().dark { 0.065 } else { 0.04 };
    rgb(theme::ink()).alpha(ink + more)
}

/// Behind pictures, so that a white one has an edge in a light theme.
pub(in crate::app) fn stage() -> u32 {
    let p = palette();
    if p.dark {
        p.ground
    } else {
        mix(p.ink, p.ground, 0.11)
    }
}

/// So much ink, and never less than small text needs to be read.
pub(in crate::app) fn tone(strength: f32) -> u32 {
    tone_on(surface(), strength)
}

pub(in crate::app) fn tone_on(ground: u32, strength: f32) -> u32 {
    let ink = ink();
    rex_rune::color::readable(mix(ink, ground, strength), ground, ink, 4.5)
}

/// What is asked.
pub(in crate::app) fn headline() -> TextStyle {
    TextStyle::new(20., 620.).lh(28.)
}

/// A line of [`title`] or [`body`].
pub(in crate::app) const LINE: f32 = 22.;

/// The agent's name and the choices.
pub(in crate::app) fn title() -> TextStyle {
    TextStyle::new(15., 620.).lh(LINE)
}

pub(in crate::app) fn body() -> TextStyle {
    TextStyle::new(15., 500.).lh(LINE)
}

/// Every key: in a chip, and the number of a choice. At this size its capitals stand where those
/// of a [`LINE`] do, at 1x and at 2x.
fn key_type(weight: f32) -> TextStyle {
    TextStyle::new(12.25, weight).lh(18.)
}

/// A shortcut, on one chip.
fn chip(ground: u32, caps: &str) -> El {
    let fill = mix(ink(), ground, if palette().dark { 0.10 } else { 0.07 });
    el().h(22.)
        .min_w(22.)
        .px(6.)
        .center()
        .radius(5.)
        .continuous_corners()
        .fill(rgb(fill))
        .child(
            text(caps.to_owned())
                .font(key_type(500.))
                // Its arrows as high as its capitals.
                .font_features([(*b"case", 1)])
                .color(rgb(tone_on(fill, 0.92))),
        )
}

/// The side of a choice's number.
pub(in crate::app) const NUMBER: f32 = 24.;

/// The number that picks a choice: solid while the key counts.
pub(in crate::app) fn number(n: usize, counts: bool) -> El {
    let (fill, digit) = if counts {
        (rgb(ink()), surface())
    } else {
        (rgb(ink()).alpha(0.10), tone(0.65))
    };
    el().size(NUMBER, NUMBER)
        .center()
        .radius(6.)
        .continuous_corners()
        .fill(fill)
        .child(
            text(n.to_string())
                .font(key_type(620.))
                .font_features([TABULAR])
                .color(rgb(digit)),
        )
}

/// Figures as wide as each other, so a count that goes on moves nothing.
pub(in crate::app) const TABULAR: ([u8; 4], u16) = (*b"tnum", 1);

/// Whether these words stay on one line.
pub(in crate::app) fn fits(words: &str, style: TextStyle, room: f32) -> bool {
    rune::text::measure(words, &[], style, None).0 <= room
}

fn press(key: &'static str, label: &str, press: impl Fn(&mut Workspace, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .center_y()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .hover_group_pointer()
        .transition(no_presence())
        .on_press(press)
}

/// What a press or its key does, without a box. `strength` is how much it asks to be seen.
pub(in crate::app) fn action(
    key: &'static str,
    label: &'static str,
    caps: &str,
    strength: f32,
    on_press: impl Fn(&mut Workspace, &mut Tx) + 'static,
) -> El {
    action_on(surface(), key, label, caps, strength, on_press)
}

pub(in crate::app) fn action_on(
    ground: u32,
    key: &'static str,
    label: &'static str,
    caps: &str,
    strength: f32,
    on_press: impl Fn(&mut Workspace, &mut Tx) + 'static,
) -> El {
    press(key, label, on_press)
        .h(24.)
        .gap(8.)
        .child(
            text(label)
                .font(body())
                .color(rgb(tone_on(ground, strength)))
                .group_color(rgb(ink())),
        )
        .child(chip(ground, caps))
}

const ICON: f32 = 36.;

/// What he needs less often: an icon, whose tooltip has the name and the key.
pub(in crate::app) fn icon_action(
    key: &'static str,
    glyph: &'static Icon,
    label: &str,
    caps: &str,
    on_press: impl Fn(&mut Workspace, &mut Tx) + 'static,
) -> El {
    press(key, label, on_press)
        .h(ICON)
        .px((ICON - 20.) / 2.)
        .gap(6.)
        .radius(8.)
        .continuous_corners()
        .hover(rgb(ink()).alpha(0.05))
        .press(rgb(ink()).alpha(0.09))
        .help(format!("{label} · {caps}"))
        .child(
            icon(glyph, 20.)
                .color(rgb(tone(0.70)))
                .group_color(rgb(ink())),
        )
}

macro_rules! lucide {
    ($name:ident, $id:literal, $($el:literal),+) => {
        /// Lucide's, on its 24 point grid. See resources/lucide/LICENSE.
        pub(in crate::app) static $name: Icon = Icon::svg(
            $id,
            concat!(r#"<svg viewBox="0 0 24 24">"#, $("<", $el, r#" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#),+, "</svg>"),
        );
    };
}

lucide!(BACK, "lucide-chevron-left", r#"path d="m15 18-6-6 6-6""#);
lucide!(
    OPEN,
    "lucide-square-arrow-out-up-right",
    r#"path d="M21 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h6""#,
    r#"path d="m21 3-9 9""#,
    r#"path d="M15 3h6v6""#
);
lucide!(
    COMMENT,
    "lucide-message-circle",
    r#"path d="M2.992 16.342a2 2 0 0 1 .094 1.167l-1.065 3.29a1 1 0 0 0 1.236 1.168l3.413-.998a2 2 0 0 1 1.099.092 10 10 0 1 0-4.777-4.719""#
);

lucide!(
    MIC,
    "lucide-mic",
    r#"path d="M12 19v3""#,
    r#"path d="M19 10v2a7 7 0 0 1-14 0v-2""#,
    r#"rect x="9" y="2" width="6" height="13" rx="3""#
);

lucide!(
    WAVE,
    "lucide-audio-lines",
    r#"path d="M2 10v3""#,
    r#"path d="M6 6v11""#,
    r#"path d="M10 3v18""#,
    r#"path d="M14 8v7""#,
    r#"path d="M18 5v13""#,
    r#"path d="M22 10v3""#
);
lucide!(
    SPARKLE,
    "lucide-sparkle",
    r#"path d="M11.017 2.814a1 1 0 0 1 1.966 0l1.051 5.558a2 2 0 0 0 1.594 1.594l5.558 1.051a1 1 0 0 1 0 1.966l-5.558 1.051a2 2 0 0 0-1.594 1.594l-1.051 5.558a1 1 0 0 1-1.966 0l-1.051-5.558a2 2 0 0 0-1.594-1.594l-5.558-1.051a1 1 0 0 1 0-1.966l5.558-1.051a2 2 0 0 0 1.594-1.594z""#
);

lucide!(
    REMOVE,
    "lucide-x",
    r#"path d="M18 6 6 18""#,
    r#"path d="m6 6 12 12""#
);

/// An icon beside text of [`body`].
pub(in crate::app) fn glyph(glyph: &'static Icon) -> El {
    icon(glyph, 16.).color(rgb(tone(0.70)))
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
