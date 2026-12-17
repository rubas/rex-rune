//! Deterministic per-project icons and palette-aware tinted tiles for the Focus Rail.
//! Replaces repeating harness icons with distinct project symbols hashed from the normalized
//! folder basename (or session/title fallback).
use super::{theme::*, widgets::glyph};
use rex_rune::color::{contrast, deepen, over};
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
    r#"path d="m7 7-3 3 3 3""#,
    r#"path d="m13 7 3 3-3 3""#,
    r#"path d="m11 5.5-2 9""#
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
    r#"path d="m10 4 6 3.25-6 3.25-6-3.25z""#,
    r#"path d="m4 10.25 6 3.25 6-3.25""#,
    r#"path d="m4 13.25 6 3.25 6-3.25""#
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
    CRYSTAL,
    "rex-proj-crystal",
    r#"path d="M10 3.25 15.75 10 10 16.75 4.25 10z""#,
    r#"path d="M10 6.75v6.5M6.75 10h6.5""#
);
icon!(
    SHIELD,
    "rex-proj-shield",
    r#"path d="M10 3.25 15.5 5.5v4.25c0 3.5-2.3 5.9-5.5 7-3.2-1.1-5.5-3.5-5.5-7V5.5z""#
);
icon!(
    BOOK,
    "rex-proj-book",
    r#"path d="M5 4.25h8.5a1.5 1.5 0 0 1 1.5 1.5v8.5a1.5 1.5 0 0 1-1.5 1.5H5a1.5 1.5 0 0 1-1.5-1.5v-8.5a1.5 1.5 0 0 1 1.5-1.5z""#,
    r#"path d="M7 4.25v11.5""#,
    r#"path d="M9.5 8h3.5m-3.5 3h2.5""#
);

const ICONS: [&Icon; 12] = [
    &FOLDER, &CODE, &CUBE, &COMPASS, &BRANCH, &LAYERS, &GLOBE, &DATABASE, &CPU, &CRYSTAL, &SHIELD,
    &BOOK,
];

/// Calm per-project hue pairs: `(dark_surface_hue, light_surface_hue)`.
const HUES: [(u32, u32); 10] = [
    (0x7cc4ff, 0x0369a1),
    (0x5eead4, 0x0f766e),
    (0x93c5fd, 0x1d4ed8),
    (0xfbbf24, 0xb45309),
    (0xff9e7a, 0xc2410c),
    (0xfb7185, 0xbe123c),
    (0xa78bfa, 0x6d28d9),
    (0x9ccc9c, 0x3f6f3f),
    (0x67e8f9, 0x0e7490),
    (0x86efac, 0x15803d),
];

/// Resolved visual spec for a project tile on `surface`.
#[derive(Clone, Copy, Debug)]
pub struct TileSpec {
    pub icon: &'static Icon,
    pub bg: u32,
    pub border: u32,
    pub fg: u32,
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
    key.trim()
        .to_ascii_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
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

/// Deterministic project icon and legible palette-aware tile colors (`contrast(fg, bg) >= 3.0`).
pub fn tile_spec(key: &str, surface: u32, dark: bool) -> TileSpec {
    let h = mix64(hash_key(key));
    let icon = ICONS[(h % ICONS.len() as u64) as usize];
    let hue_idx = (mix64(h.rotate_right(17)) % HUES.len() as u64) as usize;
    let (dark_hue, light_hue) = HUES[hue_idx];
    let hue = if dark { dark_hue } else { light_hue };
    let bg = over(hue, surface, if dark { 0.16 } else { 0.13 });
    let border = over(hue, surface, if dark { 0.30 } else { 0.25 });
    let mut fg = deepen(hue, None, bg, 3.6);
    if contrast(fg, bg) < 3.0 {
        fg = rex_rune::color::on(bg);
    }
    TileSpec {
        icon,
        bg,
        border,
        fg,
    }
}

/// Render a `size × size` deterministic tinted project tile for `key`.
pub fn tile(key: &str, size: f32) -> El {
    let p = palette();
    let spec = tile_spec(key, p.surface_rail, p.dark);
    let glyph_size = if size <= 16. {
        11.
    } else {
        (size * 0.65).round()
    };
    let radius = if size <= 16. { 4.5 } else { 6. };
    el().size(size, size)
        .radius(radius)
        .continuous_corners()
        .fill(rgb(spec.bg))
        .border(1., rgb(spec.border))
        .center()
        .child(glyph(spec.icon, glyph_size, rgb(spec.fg)))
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
    fn tiles_are_deterministic_varied_and_legible_in_every_theme() {
        let a = tile_spec("rex-rune", 0x001528, true);
        let b = tile_spec("  REX-RUNE ", 0x001528, true);
        assert_eq!(a.icon.name, b.icon.name);
        assert_eq!((a.bg, a.border, a.fg), (b.bg, b.border, b.fg));

        let mut seen_icons = HashSet::new();
        let mut seen_bgs = HashSet::new();
        for i in 0..64 {
            let spec = tile_spec(&format!("project-{i}"), 0x001528, true);
            seen_icons.insert(spec.icon.name);
            seen_bgs.insert(spec.bg);
        }
        assert!(seen_icons.len() >= 8, "icons: {}", seen_icons.len());
        assert!(seen_bgs.len() >= 8, "bgs: {}", seen_bgs.len());

        for builtin in BUILTINS {
            let p = super::super::theme::palette_of(&ChromeTheme::from_id(builtin.id));
            for key in [
                "rex-rune",
                "atlas",
                "mail-parser",
                "deploy-cli",
                "infra",
                "docs",
                "api",
                "web",
                "mobile",
                "billing",
                "auth",
                "search",
            ] {
                let spec = tile_spec(key, p.surface_rail, p.dark);
                let ratio = contrast(spec.fg, spec.bg);
                assert!(
                    ratio >= 3.0,
                    "theme {} project {key}: contrast {ratio:.2} < 3.0 (fg {:06x} on bg {:06x})",
                    builtin.id,
                    spec.fg,
                    spec.bg
                );
            }
        }
    }
}
