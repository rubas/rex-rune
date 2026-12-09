//! The list by state's icons: Lucide's geometry (lucide-static 1.88; its licence is in
//! `resources/lucide/LICENSE`, which packages ship) on a 24 pt grid, on a round stroke 2 of 24
//! wide: 1 pt at 12 pt, the size of the chevrons and the pluses, and 0.92 pt at 11 pt, the size
//! of a machine's or a folder's icon beside small text. The chevrons' and the plus's view boxes
//! end on their ink, so it meets the right edge the list's text ends on.
use rune::Icon;

/// The size of the chevrons and the pluses.
pub const SIZE: f32 = 12.;

macro_rules! lucide {
    ($(#[$doc:meta])* $name:ident, $id:literal, view $view:literal, $($el:literal),+) => {
        $(#[$doc])*
        pub static $name: Icon = Icon::svg(
            $id,
            concat!(r#"<svg viewBox=""#, $view, r#"">"#, $("<", $el, r#" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#),+, "</svg>"),
        );
    };
    ($(#[$doc:meta])* $name:ident, $id:literal, $($el:literal),+) => {
        lucide!($(#[$doc])* $name, $id, view "0 0 24 24", $($el),+);
    };
}

lucide!(
    /// A laptop, its ink moved half a point down to the middle of its grid.
    LAPTOP,
    "lucide-laptop",
    view "0 0.5 24 24",
    r#"path d="M18 5a2 2 0 0 1 2 2v8.526a2 2 0 0 0 .212.897l1.068 2.127a1 1 0 0 1-.9 1.45H3.62a1 1 0 0 1-.9-1.45l1.068-2.127A2 2 0 0 0 4 15.526V7a2 2 0 0 1 2-2z""#,
    r#"path d="M20.054 15.987H3.946""#
);
lucide!(
    /// A desktop.
    MONITOR,
    "lucide-monitor",
    r#"rect width="20" height="14" x="2" y="3" rx="2""#,
    r#"line x1="8" x2="16" y1="21" y2="21""#,
    r#"line x1="12" x2="12" y1="17" y2="21""#
);
lucide!(
    /// A server.
    SERVER,
    "lucide-server",
    r#"rect width="20" height="8" x="2" y="2" rx="2" ry="2""#,
    r#"rect width="20" height="8" x="2" y="14" rx="2" ry="2""#,
    r#"line x1="6" x2="6.01" y1="6" y2="6""#,
    r#"line x1="6" x2="6.01" y1="18" y2="18""#
);
lucide!(
    /// A machine somewhere else.
    CLOUD,
    "lucide-cloud",
    r#"path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9""#
);
lucide!(
    /// A machine whose settings name no icon.
    HARD_DRIVE,
    "lucide-hard-drive",
    r#"path d="M10 16h.01""#,
    r#"path d="M2.212 11.577a2 2 0 0 0-.212.896V18a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-5.527a2 2 0 0 0-.212-.896L18.55 5.11A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z""#,
    r#"path d="M21.946 12.013H2.054""#,
    r#"path d="M6 16h.01""#
);
lucide!(
    /// A repository's folder, its ink moved half a point up to the middle of its grid.
    FOLDER,
    "lucide-folder",
    view "0 -0.5 24 24",
    r#"path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z""#
);
lucide!(
    /// A folded section.
    FOLDED,
    "lucide-chevron-right",
    view "-8 0 24 24",
    r#"path d="m9 18 6-6-6-6""#
);
lucide!(
    /// An open section.
    UNFOLDED,
    "lucide-chevron-down",
    view "-5 0 24 24",
    r#"path d="m6 9 6 6 6-6""#
);
lucide!(
    /// A new session.
    PLUS,
    "lucide-plus",
    view "-4 0 24 24",
    r#"path d="M5 12h14""#,
    r#"path d="M12 5v14""#
);

/// A machine's icon, by the Lucide name its settings give it: a hard drive for none, or for a
/// name the list has no icon for.
pub fn machine(name: Option<&str>) -> &'static Icon {
    match name {
        Some("laptop") => &LAPTOP,
        Some("monitor") => &MONITOR,
        Some("server") => &SERVER,
        Some("cloud") => &CLOUD,
        _ => &HARD_DRIVE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_shows_the_icon_its_settings_name_else_a_hard_drive() {
        for (name, icon) in [
            (Some("laptop"), &LAPTOP),
            (Some("monitor"), &MONITOR),
            (Some("server"), &SERVER),
            (Some("cloud"), &CLOUD),
            (Some("toaster"), &HARD_DRIVE),
            (None, &HARD_DRIVE),
        ] {
            assert!(std::ptr::eq(machine(name), icon), "{name:?}");
        }
    }
}
