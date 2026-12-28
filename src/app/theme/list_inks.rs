//! The colours of the list by state.
use super::*;

/// The list by state's colours, each derived from the palette: the neutrals from `INK`'s and
/// `MUTED`'s hue at a step of contrast on the sidebar, the amber of what waits from the theme's
/// own warning colour, and the fills and lines as `INK` laid over the sidebar. Every text holds
/// 4.5:1 and every icon 3:1 on each fill it meets, at rest, on screen and hovered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListInks {
    /// The sidebar as the list draws on it, a classic palette's faint tint over the ground
    /// included: what a part that stays put while the rest scrolls under it fills with.
    pub rail: u32,
    /// How much `INK` fills the row on screen, and a hovered row.
    pub on_screen: f32,
    pub hover: f32,
    /// Terminal names, section headers, machine icons and quiet rows.
    pub ink: u32,
    pub sec: u32,
    pub label: u32,
    pub muted: u32,
    pub jump: u32,
    /// Needs you header.
    pub amber: u32,
    /// Child tab guides and section dividers.
    pub guide: u32,
    pub line: u32,
    /// The scroll thumb: the sidebar mixed toward `INK` until 3:1.
    pub thumb: u32,
    /// A highlighted row's fills and inks.
    pub highlighted: HighlightInks,
}

/// A highlighted row: `ACCENT` laid over the sidebar at rest, a step stronger under the pointer
/// and on screen, and the inks of the row on screen, each moved on where it would miss its
/// floor on those fills. The other rows' inks stay as they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighlightInks {
    pub fill: u32,
    pub hover: u32,
    pub on: u32,
    pub ink: u32,
    pub grey: u32,
    pub jump: u32,
}

/// The amber's chroma in OKLab, whatever the theme's warning colour has.
const AMBER_CHROMA: f32 = 0.12;

impl ListInks {
    pub(super) fn new(spec: &PaletteSpec, rail: u32) -> Self {
        use rex_rune::color::{blend, contrast, deepen, lift, over};
        let (ink, dark) = (spec.ink, spec.dark);
        // A dark sidebar shows a fill or a line at a smaller share of `INK` than a light one,
        // and its text a step of contrast further from it.
        let [on_screen, hover, guide, line] = if dark {
            [0.09, 0.05, 0.14, 0.12]
        } else {
            [0.13, 0.07, 0.20, 0.16]
        };
        let [ink_step, grey, sec, label, muted, amber] = if dark {
            [11.15, 5.88, 5.82, 5.21, 4.77, 9.48]
        } else {
            [11.4, 6.21, 6.1, 5.73, 5.39, 5.21]
        };
        let on = over(ink, rail, on_screen);
        let hovered = over(ink, rail, hover);
        // A highlighted row's `ACCENT` fill: a step stronger under the pointer and on screen.
        let [highlight, highlight_hover, highlight_on] = if dark {
            [0.16, 0.21, 0.27]
        } else {
            [0.14, 0.19, 0.25]
        }
        .map(|a| over(spec.accent, rail, a));
        // Each step of contrast on the sidebar, then moved away from every fill it meets until
        // it holds 4.5:1 there too: the one that went furthest holds them all. Where none does,
        // on a mid-grey sidebar, black or white, as far from it as a colour goes.
        let held = |color: u32, grounds: &[u32]| {
            grounds
                .iter()
                .map(|&g| deepen(color, None, g, 4.5))
                .chain([color])
                .max_by(|&a, &b| contrast(a, rail).total_cmp(&contrast(b, rail)))
                .filter(|&c| grounds.iter().all(|&g| contrast(c, g) >= 4.5))
                .unwrap_or_else(|| rex_rune::color::on(rail))
        };
        let step = |target: f32| lift(spec.muted, None, rail, target);
        let rows = [on, hovered];
        let toward = |floor: f32| {
            (0..=1000)
                .map(|i| blend(rail, ink, i as f32 / 1000.))
                .find(|&c| contrast(c, rail) >= floor)
                .unwrap_or(ink)
        };
        let muted = step(muted);
        let fills = [highlight, highlight_hover, highlight_on];
        // A highlighted row's text only meets its fills, so where nothing holds there, black
        // or white, whichever stands furthest from all of them.
        let held_lit = |color: u32| {
            let worst = |c: u32| {
                fills
                    .map(|f| contrast(c, f))
                    .into_iter()
                    .fold(f32::MAX, f32::min)
            };
            fills
                .iter()
                .map(|&g| deepen(color, None, g, 4.5))
                .chain([color])
                .max_by(|&a, &b| contrast(a, rail).total_cmp(&contrast(b, rail)))
                .filter(|&c| worst(c) >= 4.5)
                .unwrap_or_else(|| {
                    if worst(0xffffff) >= worst(0) {
                        0xffffff
                    } else {
                        0
                    }
                })
        };
        let jump = held(spec.accent, &[rail, on, hovered]);
        let ink_lit = held(lift(ink, None, rail, ink_step), &rows);
        let grey_lit = held(step(grey), &rows);
        let amber = held(
            lift(spec.own_warning, Some(AMBER_CHROMA), rail, amber),
            &[hovered],
        );
        Self {
            rail,
            on_screen,
            hover,
            ink: ink_lit,
            sec: held(step(sec), &[hovered]),
            label: step(label),
            jump,
            muted,
            amber,
            guide: over(ink, rail, guide),
            line: over(ink, rail, line),
            thumb: toward(3.),
            highlighted: HighlightInks {
                fill: highlight,
                hover: highlight_hover,
                on: highlight_on,
                ink: held_lit(ink_lit),
                grey: held_lit(grey_lit),
                jump: held_lit(jump),
            },
        }
    }
}

pub fn list_inks() -> ListInks {
    palette().list
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_rune::color::{contrast, over};

    /// The list by state's colours hold their floors: every text 4.5:1 and every icon 3:1 on
    /// each fill it meets, at rest, on screen and hovered, what waits included; and the
    /// neutrals keep their order of contrast.
    fn list_holds_its_floors(name: &str, l: &ListInks, rail: u32, ink: u32) {
        let on = over(ink, rail, l.on_screen);
        let hover = over(ink, rail, l.hover);
        assert_eq!(l.rail, rail, "{name}: the list's sidebar");
        let every = [rail, on, hover];
        let h = l.highlighted;
        let lit = [h.fill, h.hover, h.on];
        for (what, color, floor, grounds) in [
            ("jump key", l.jump, 4.5, &every[..]),
            ("highlighted jump key", h.jump, 4.5, &lit[..]),
            ("highlighted ink", h.ink, 4.5, &lit[..]),
            ("the highlighted grey", h.grey, 4.5, &lit[..]),
            ("ink", l.ink, 4.5, &every[..]),
            ("amber", l.amber, 4.5, &[rail, hover][..]),
            ("a section's name", l.sec, 4.5, &[rail, hover][..]),
            ("a chevron", l.sec, 3., &[rail, hover][..]),
            ("a machine's name", l.label, 4.5, &[rail][..]),
            ("muted text", l.muted, 4.5, &[rail][..]),
            ("an icon", l.muted, 3., &every[..]),
            ("the thumb", l.thumb, 3., &[rail][..]),
        ] {
            // Or as far from the sidebar as it goes, black or white, where even that misses
            // the floor.
            for &ground in grounds {
                let c = contrast(color, ground);
                assert!(
                    c >= floor - 0.01 || color == rex_rune::color::on(rail),
                    "{name}: {what} at {c}:1 on {ground:06x}, under {floor}"
                );
            }
        }
        let steps = [l.muted, l.label, l.sec, l.ink].map(|c| contrast(c, rail));
        assert!(steps.is_sorted(), "{name}: the neutrals' order {steps:?}");
        let c = contrast(on, rail);
        assert!(
            (1.04..=1.45).contains(&c),
            "{name}: the row on screen at {c}:1"
        );
        // A highlight stands apart from the sidebar at rest, and a step further on screen.
        let fills = lit.map(|f| contrast(f, rail));
        assert!(
            fills.is_sorted() && fills[0] >= 1.04,
            "{name}: the highlights {fills:?}"
        );
        // The guide a step over the lines, both quieter than any text.
        let lines = [l.line, l.guide].map(|c| contrast(c, rail));
        assert!(
            lines.is_sorted() && lines[1] < 2.,
            "{name}: the lines {lines:?}"
        );
    }

    /// A custom theme's palette is derived from what it gives, and its list holds the same floors,
    /// down to a mid-grey sidebar where black or white is as far as a colour goes.
    #[test]
    fn the_list_holds_its_floors_on_custom_themes() {
        use rex_rune::chrome_theme::derive::{Appearance, ChromeOverrides, derive_from_seed};
        for (name, appearance, ground, sidebar, ink, accent) in [
            (
                "mid grey",
                Appearance::Dark,
                0x717171,
                0x707070,
                0xffffff,
                None,
            ),
            // Its highlights turn dark text to hold.
            (
                "mid grey, white accent",
                Appearance::Dark,
                0x717171,
                0x707070,
                0xffffff,
                Some(0xffffff),
            ),
            (
                "pale",
                Appearance::Light,
                0xfafafa,
                0xf0f0f0,
                0x111111,
                None,
            ),
            (
                "deep blue",
                Appearance::Dark,
                0x0b1020,
                0x141a2e,
                0xc8d0e0,
                None,
            ),
        ] {
            let spec = derive_from_seed(&ChromeOverrides {
                appearance: Some(appearance),
                ground: Some(ground),
                sidebar: Some(sidebar),
                ink: Some(ink),
                accent,
                ..ChromeOverrides::default()
            });
            let p = Palette::new(spec);
            let rail = if p.sidebar == p.ground {
                over(rail_tint(&p), p.ground, 0.025)
            } else {
                p.sidebar
            };
            list_holds_its_floors(name, &p.list, rail, p.ink);
        }
    }

    #[test]
    fn the_list_holds_its_floors_on_every_built_in_theme() {
        for chrome in ChromeTheme::all() {
            let p = palette_of(&chrome);
            let overlay = if p.dark { 0xffffff } else { p.ink };
            let rail = if p.sidebar == p.ground {
                over(overlay, p.sidebar, 0.03)
            } else {
                p.sidebar
            };
            list_holds_its_floors(chrome.name(), &p.list, rail, p.ink);
        }
    }

    /// Omarchy's dark and light themes give the list the colours of its design: the question,
    /// ink, grey, section, repository, muted, amber at rest and on screen, the guide and the
    /// line.
    #[test]
    fn the_omarchy_themes_give_the_list_the_standards_colours() {
        let temp = tempfile::tempdir().unwrap();
        for (file, text) in [
            (
                "omarchy.toml",
                r##"name = "Omarchy"
    appearance = "dark"
    ground = "#2e3440"
    ink = "#d8dee9"
    accent = "#81a1c1"
    sidebar = "#222730"

    [terminal]
    background = "#2e3440"
    foreground = "#d8dee9"
    ansi = ["#2e3440", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#88c0d0", "#d8dee9", "#4c566a", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#8fbcbb", "#d8dee9"]
    "##,
            ),
            (
                "omarchy-light.toml",
                r##"name = "Omarchy"
    appearance = "light"
    ground = "#eff1f5"
    ink = "#4c4f69"
    accent = "#1e66f5"
    sidebar = "#e3e4e8"

    [terminal]
    background = "#eff1f5"
    foreground = "#4c4f69"
    ansi = ["#eff1f5", "#d20f39", "#40a02b", "#df8e1d", "#1e66f5", "#ea76cb", "#179299", "#4c4f69", "#acb0be", "#d20f39", "#40a02b", "#df8e1d", "#1e66f5", "#ea76cb", "#179299", "#4c4f69"]
    "##,
            ),
        ] {
            std::fs::write(temp.path().join(file), text).unwrap();
        }
        let library = rex_rune::chrome_theme::ThemeLibrary::scan(
            temp.path(),
            &rex_rune::terminal_theme::ThemeDirs {
                user: None,
                system: vec![],
                desktop: vec![],
            },
        );
        let list = |id: &str| {
            let id = ChromeTheme::from_id(id);
            let (_, theme) = library.resolve(&id);
            resolved_palette(&id, theme).list
        };
        let hex = |l: ListInks| {
            [l.ink, l.sec, l.label, l.muted, l.amber, l.guide, l.line].map(|c| format!("{c:06x}"))
        };
        let dark = list("custom:omarchy");
        assert_eq!(dark.on_screen, 0.09);
        assert_eq!(
            hex(dark),
            [
                "d9dfea", "9ba2ac", "9299a3", "8b929c", "f3c86d", "3b414a", "383d46"
            ]
        );
        let light = list("custom:omarchy-light");
        assert_eq!(light.on_screen, 0.13);
        assert_eq!(
            hex(light),
            [
                "25273f", "4e516a", "52556e", "565971", "8a4e00", "c5c6cf", "cbccd4"
            ]
        );
    }
}
