//! Project symbols and local logo overrides shared by the sidebar and project chooser.
mod editor;
pub use editor::{Editor, dialog, editable_mark};

use super::{theme::*, widgets::glyph, workspace::Workspace};
use rex_rune::{
    color::{contrast, deepen},
    settings::ProjectArt,
};
use rune::{El, Icon, el};

macro_rules! icon {
    ($name:ident, $id:literal, $($el:literal),+) => {
        static $name: Icon = Icon {
            name: $id,
            view: 20.0,
            body: concat!($("<", $el, r#" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#),+),
        };
    };
}

icon!(
    FOLDER,
    "rex-proj-folder",
    r#"path d="M3.5 6.25a1.5 1.5 0 0 1 1.5-1.5h3.2l1.4 1.75H15a1.5 1.5 0 0 1 1.5 1.5v6.25a1.5 1.5 0 0 1-1.5 1.5H5a1.5 1.5 0 0 1-1.5-1.5z""#
);
icon!(
    CODE,
    "rex-proj-code",
    r#"path d="m6.5 6.5-3.5 3.5 3.5 3.5""#,
    r#"path d="m13.5 6.5 3.5 3.5-3.5 3.5""#,
    r#"path d="m11.25 4.25-2.5 11.5""#
);
icon!(
    CUBE,
    "rex-proj-cube",
    r#"path d="M10 3.25 16 6.75v6.5L10 16.75 4 13.25v-6.5z""#,
    r#"path d="M4 6.75 10 10.25l6-3.5""#,
    r#"path d="M10 10.25v6.5""#
);
icon!(
    COMPASS,
    "rex-proj-compass",
    r#"circle cx="10" cy="10" r="6.75""#,
    r#"path d="m12.5 7.5-1.35 3.85-3.65 1.15 1.35-3.85z""#
);
icon!(
    BRANCH,
    "rex-proj-branch",
    r#"circle cx="6.5" cy="5.5" r="1.75""#,
    r#"circle cx="6.5" cy="14.5" r="1.75""#,
    r#"circle cx="13.5" cy="7.5" r="1.75""#,
    r#"path d="M6.5 7.25v5.5""#,
    r#"path d="M13.5 9.25A3.25 3.25 0 0 1 10.25 12.5H6.5""#
);
icon!(
    LAYERS,
    "rex-proj-layers",
    r#"path d="m10 3.5 6 3.25-6 3.25-6-3.25z""#,
    r#"path d="m4 9.75 6 3.25 6-3.25""#,
    r#"path d="m4 12.75 6 3.25 6-3.25""#
);
icon!(
    GLOBE,
    "rex-proj-globe",
    r#"circle cx="10" cy="10" r="6.75""#,
    r#"path d="M3.5 10h13""#,
    r#"path d="M10 3.25a9 9 0 0 1 0 13.5 9 9 0 0 1 0-13.5""#
);
icon!(
    DATABASE,
    "rex-proj-database",
    r#"path d="M4.5 6.25c0-1.1 2.46-2 5.5-2s5.5.9 5.5 2-2.46 2-5.5 2-5.5-.9-5.5-2z""#,
    r#"path d="M4.5 6.25v7.5c0 1.1 2.46 2 5.5 2s5.5-.9 5.5-2v-7.5""#,
    r#"path d="M4.5 10c0 1.1 2.46 2 5.5 2s5.5-.9 5.5-2""#
);
icon!(
    CPU,
    "rex-proj-cpu",
    r#"rect x="6" y="6" width="8" height="8" rx="1.5""#,
    r#"path d="M8.5 3.5v2.5m3-2.5v2.5m-3 8v2.5m3-2.5v2.5M3.5 8.5H6m-2.5 3H6m8-3h2.5m-2.5 3h2.5""#
);
icon!(
    CARD,
    "rex-proj-card",
    r#"rect x="3" y="4.5" width="14" height="11" rx="2""#,
    r#"path d="M3 8h14M6 12h2.5""#
);
icon!(
    SHIELD,
    "rex-proj-shield",
    r#"path d="M10 3.25 15.5 5.5v4.25c0 3.5-2.3 5.9-5.5 7-3.2-1.1-5.5-3.5-5.5-7V5.5z""#
);
icon!(
    BOOK,
    "rex-proj-book",
    r#"path d="M5.75 4.25h8.5a1.5 1.5 0 0 1 1.5 1.5v8.5a1.5 1.5 0 0 1-1.5 1.5H5.75a1.5 1.5 0 0 1-1.5-1.5v-8.5a1.5 1.5 0 0 1 1.5-1.5z""#,
    r#"path d="M8.25 4.25v11.5""#,
    r#"path d="M11 8h2m-2 3h1""#
);

icon!(
    MAIL,
    "rex-proj-mail",
    r#"rect x="3" y="4.5" width="14" height="11" rx="2""#,
    r#"path d="m3.5 5.5 6.5 5 6.5-5""#
);
icon!(
    SEARCH,
    "rex-proj-search",
    r#"circle cx="8.5" cy="8.5" r="5.25""#,
    r#"path d="m12.5 12.5 4 4""#
);
icon!(
    TERMINAL,
    "rex-proj-terminal",
    r#"rect x="3" y="4.25" width="14" height="11.5" rx="2""#,
    r#"path d="m6.5 7.75 2.5 2.25-2.5 2.25m4.5 0h2.5""#
);

icon!(
    PHONE,
    "rex-proj-phone",
    r#"rect x="5.25" y="3" width="9.5" height="14" rx="2""#,
    r#"path d="M8.75 14.5h2.5""#
);
const ICONS: [&Icon; 16] = [
    &FOLDER, &CODE, &CUBE, &COMPASS, &BRANCH, &LAYERS, &GLOBE, &DATABASE, &CPU, &CARD, &SHIELD,
    &BOOK, &MAIL, &SEARCH, &TERMINAL, &PHONE,
];

const COLORS: [(&str, u32, u32); 8] = [
    ("Blue", 0x7cc4ff, 0x0369a1),
    ("Teal", 0x5eead4, 0x0f766e),
    ("Indigo", 0x93a5ff, 0x394db8),
    ("Amber", 0xfbbf24, 0xa85809),
    ("Orange", 0xff9e7a, 0xc2410c),
    ("Rose", 0xfb7185, 0xbe123c),
    ("Violet", 0xc0a5ff, 0x7447a6),
    ("Green", 0x86efac, 0x15803d),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Symbol {
    /// None uses the project’s own initial, including when only its colour was saved.
    icon: Option<usize>,
    hue: usize,
}

fn icon_name(icon: &Icon) -> &'static str {
    icon.name.trim_start_matches("rex-proj-")
}

fn suggested(name: &str) -> Option<&'static Icon> {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .find_map(|part| {
            Some(match part {
                "rex" | "shell" | "terminal" | "cli" => &TERMINAL,
                "editor" | "code" | "tools" | "sdk" => &CODE,
                "studio" | "design" | "ui" => &LAYERS,
                "inbox" | "email" | "mail" | "mailer" => &MAIL,
                "ios" | "android" | "mobile" | "phone" => &PHONE,
                "atlas" | "maps" | "map" => &COMPASS,
                "db" | "database" | "storage" | "sql" | "data" => &DATABASE,
                "website" | "web" | "site" | "app" => &GLOBE,
                "billing" | "payment" | "payments" | "checkout" => &CARD,
                "identity" | "id" | "auth" | "security" => &SHIELD,
                "docs" | "documentation" | "notes" | "wiki" => &BOOK,
                "search" | "index" => &SEARCH,
                "deploy" | "ci" | "git" => &BRANCH,
                "fleet" | "infra" | "server" | "servers" => &CPU,
                "package" | "packages" | "build" => &CUBE,
                _ => return None,
            })
        })
}

pub(super) fn basename(key: &str) -> &str {
    key.trim()
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(key)
}

impl Symbol {
    fn generate(key: &str, initial: bool) -> Self {
        let name = basename(key).to_ascii_lowercase();
        let h = mix64(hash_key(name.trim_end_matches(':')));
        let icon = (!initial).then(|| {
            suggested(&name)
                .and_then(|i| ICONS.iter().position(|item| std::ptr::eq(*item, i)))
                .unwrap_or((h % ICONS.len() as u64) as usize)
        });
        let hue = (mix64(h.rotate_right(17)) % COLORS.len() as u64) as usize;
        Self { icon, hue }
    }

    fn read(art: &ProjectArt) -> Option<Self> {
        let ProjectArt::Icon { name, hue } = art else {
            return None;
        };
        let icon = match name.as_str() {
            "initial" => None,
            _ => Some(ICONS.iter().position(|i| icon_name(i) == name)?),
        };
        COLORS.get(*hue)?;
        Some(Self { icon, hue: *hue })
    }

    fn art(self) -> ProjectArt {
        ProjectArt::Icon {
            name: self.icon.map_or("initial", |i| icon_name(ICONS[i])).into(),
            hue: self.hue,
        }
    }

    fn swatch(self, dark: bool) -> u32 {
        let (_, dark_hue, light_hue) = COLORS[self.hue];
        if dark { dark_hue } else { light_hue }
    }

    fn color(self, surface: u32, dark: bool) -> u32 {
        let fg = deepen(self.swatch(dark), None, surface, 4.5);
        if contrast(fg, surface) >= 3. {
            fg
        } else {
            rex_rune::color::on(surface)
        }
    }

    fn initial_colors(self, p: &Palette) -> (u32, u32) {
        let color = self.swatch(p.dark);
        let bg = mix(color, p.surface_rail, 0.145);
        let fg = mix(color, p.ink, 0.84);
        let fg = if contrast(fg, bg) >= 4.5 {
            fg
        } else {
            rex_rune::color::readable(fg, bg, rex_rune::color::on(bg), 4.5)
        };
        (fg, bg)
    }

    fn draw(self, key: &str, size: f32) -> El {
        let p = palette();
        let slot = el().size(size, size).center();
        if let Some(icon) = self.icon {
            return slot.child(glyph(
                ICONS[icon],
                size,
                rgb(self.color(p.surface_rail, p.dark)),
            ));
        }
        let letter = basename(key)
            .chars()
            .find(|c| c.is_alphanumeric())
            .and_then(|c| c.to_uppercase().next())
            .unwrap_or('–');
        let side = size - 2.;
        let (fg, bg) = self.initial_colors(&p);
        slot.child(
            el().size(side, side)
                .center()
                .radius(side / 4.)
                .fill(rgb(bg))
                .child(
                    rune::text(letter.to_string())
                        // A capital half as high as its tile: both have a middle on the same pixels.
                        .font(rune::TextStyle::new(11. * (side / 16.), 670.).lh(side - 2.))
                        .color(rgb(fg)),
                ),
        )
    }
}

/// Normalize a project key from an optional directory path, falling back to session or title.
pub fn project_key(folder: Option<&str>, session: &str, title: &str) -> String {
    if let Some(dir) = folder
        && let Some(base) = dir
            .trim()
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .find(|seg| !seg.is_empty() && !matches!(*seg, "~" | "." | ".." | "…"))
    {
        return base.trim().to_ascii_lowercase();
    }
    let session = session.trim();
    if !session.is_empty() {
        return session.to_ascii_lowercase();
    }
    let title = title.trim();
    if !title.is_empty() {
        return title.to_ascii_lowercase();
    }
    "project".to_owned()
}

fn hash_key(key: &str) -> u64 {
    key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

// The chooser knows owner/repository, but a live task can report just the repository.
pub(super) fn override_for<'a>(
    s: &'a Workspace,
    key: &str,
) -> Option<&'a rex_rune::settings::ProjectMark> {
    let name = basename(key);
    s.settings
        .project_marks
        .iter()
        .find(|item| item.project.eq_ignore_ascii_case(name))
}

pub fn mark(s: &Workspace, key: &str, size: f32) -> El {
    render(s, key, size, false)
}

pub(super) fn task_mark(s: &Workspace, key: &str, size: f32) -> El {
    render(s, key, size, s.by_state())
}

/// How far a task mark's own edge lies inside its slot: a letter's tile is 1 pt smaller all round.
pub(super) fn task_mark_inset(s: &Workspace, key: &str) -> f32 {
    let symbol = match override_for(s, key) {
        Some(item) => Symbol::read(&item.art),
        None => Some(Symbol::generate(key, s.by_state())),
    };
    if symbol.is_some_and(|symbol| symbol.icon.is_none()) {
        1.
    } else {
        0.
    }
}

fn render(s: &Workspace, key: &str, size: f32, initial: bool) -> El {
    if let Some(item) = override_for(s, key) {
        if let Some(symbol) = Symbol::read(&item.art) {
            return symbol.draw(key, size);
        }
        if let ProjectArt::Logo(data) = &item.art {
            let mut logos = s.project_logos.borrow_mut();
            if let Some(pixels) = logos.get(&item.project) {
                return el().size(size, size).pixels(pixels);
            }
            if let Some(pixels) = editor::pixels(data) {
                let image = el().size(size, size).pixels(&pixels);
                logos.insert(item.project.clone(), pixels);
                return image;
            }
        }
    }
    Symbol::generate(key, initial).draw(key, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_rune::chrome_theme::BUILTINS;
    use rex_rune::settings::ChromeTheme;
    use std::collections::HashSet;

    #[test]
    fn project_key_normalizes_basenames_and_fallbacks() {
        assert_eq!(project_key(Some("~/work/rex-rune/"), "s", "t"), "rex-rune");
        assert_eq!(
            project_key(Some("/home/dev/work/rex-rune"), "other", "t"),
            "rex-rune"
        );
        assert_eq!(project_key(Some("…/deep/MyApp"), "s", "t"), "myapp");
        assert_eq!(project_key(Some("~"), "Agent-1", "t"), "agent-1");
        assert_eq!(project_key(None, "  Build ", "t"), "build");
        assert_eq!(project_key(None, "", "  Shell "), "shell");
        assert_eq!(project_key(None, "", ""), "project");
    }

    #[test]
    fn symbols_are_recognizable_and_legible_in_every_theme() {
        let generated = |key: &str| Symbol::generate(key, false);
        let name = |key| icon_name(ICONS[generated(key).icon.unwrap()]);
        assert_eq!(name("team/mail-app"), "mail");
        assert_eq!(name("tools/Studio"), "layers");
        assert_eq!(name("atlas"), "compass");
        assert_eq!(name("Inbox"), "mail");
        assert_eq!(generated("team/Inbox"), generated("Inbox"));
        assert_eq!(name("rex-rune"), "terminal");
        assert_eq!(generated("rex-rune"), generated(" REX-RUNE "));
        let symbols: HashSet<_> = (0..64)
            .map(|i| generated(&format!("project-{i}")).icon)
            .collect();
        assert!(symbols.len() >= 8);
        for theme in BUILTINS {
            let p = super::super::theme::palette_of(&ChromeTheme::from_id(theme.id));
            for hue in 0..COLORS.len() {
                let s = Symbol { icon: Some(0), hue };
                let c = s.color(p.surface_rail, p.dark);
                assert!(contrast(c, p.surface_rail) >= 3., "{} {hue}", theme.id);
                assert_eq!(Symbol::read(&s.art()), Some(s));
                let initial = Symbol { icon: None, hue };
                let (fg, bg) = initial.initial_colors(&p);
                assert!(contrast(fg, bg) >= 4.5, "{} {hue}", theme.id);
                assert_eq!(Symbol::read(&initial.art()), Some(initial));
            }
        }
    }
}
