//! The list by state's icons: Lucide's geometry (lucide-static 1.88; its licence is in
//! `resources/lucide/LICENSE`, which packages ship) on a 24 pt grid, drawn at 16 pt on a 1.5 pt
//! round stroke, the width the list's type standard gives every icon. Claude Code's asterisk
//! runs its rays 20 of 24 long, not Lucide's 14, so the four agent icons fill one optical box:
//! the sparkle and the hexagon stand 20 tall.
use rune::Icon;

/// The size every icon of the list takes.
pub const SIZE: f32 = 16.;

macro_rules! lucide {
    ($(#[$doc:meta])* $name:ident, $id:literal, $($el:literal),+) => {
        $(#[$doc])*
        pub static $name: Icon = Icon {
            name: $id,
            view: 24.0,
            body: concat!($("<", $el, r#" fill="none" stroke="currentColor" stroke-width="2.25" stroke-linecap="round" stroke-linejoin="round"/>"#),+),
        };
    };
}

lucide!(
    /// Needs you.
    WAITS,
    "lucide-message-circle-question-mark",
    r#"path d="M2.992 16.342a2 2 0 0 1 .094 1.167l-1.065 3.29a1 1 0 0 0 1.236 1.168l3.413-.998a2 2 0 0 1 1.099.092 10 10 0 1 0-4.777-4.719""#,
    r#"path d="M9 9.5a3 2.5 0 0 1 6 0c0 2-2 2-3 3.5""#,
    r#"path d="M12 17h.01""#
);
lucide!(
    /// Done.
    DONE,
    "lucide-circle-check",
    r#"circle cx="12" cy="12" r="10""#,
    r#"path d="m16 9-5.5 5.5L8 12""#
);
lucide!(
    /// Idle.
    IDLE,
    "lucide-circle-dashed",
    r#"path d="M10.1 2.182a10 10 0 0 1 3.8 0""#,
    r#"path d="M13.9 21.818a10 10 0 0 1-3.8 0""#,
    r#"path d="M17.609 3.721a10 10 0 0 1 2.69 2.7""#,
    r#"path d="M2.182 13.9a10 10 0 0 1 0-3.8""#,
    r#"path d="M20.279 17.609a10 10 0 0 1-2.7 2.69""#,
    r#"path d="M21.818 10.1a10 10 0 0 1 0 3.8""#,
    r#"path d="M3.721 6.391a10 10 0 0 1 2.7-2.69""#,
    r#"path d="M6.391 20.279a10 10 0 0 1-2.69-2.7""#
);
lucide!(
    /// Paused.
    PAUSED,
    "lucide-circle-pause",
    r#"circle cx="12" cy="12" r="10""#,
    r#"line x1="10" x2="10" y1="15" y2="9""#,
    r#"line x1="14" x2="14" y1="15" y2="9""#
);
lucide!(
    /// Running.
    RUNS,
    "lucide-loader-circle",
    r#"path d="M21 12a9 9 0 1 1-6.219-8.56""#
);
lucide!(
    /// Background: the sessions kept out of sight.
    BACKGROUND,
    "lucide-layers",
    r#"path d="M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83z""#,
    r#"path d="M2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 12""#,
    r#"path d="M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 17""#
);
lucide!(
    /// Claude Code.
    CLAUDE,
    "lucide-asterisk",
    r#"path d="M12 2v20""#,
    r#"path d="m20.66 7-17.321 10""#,
    r#"path d="m3.34 7 17.321 10""#
);
lucide!(
    /// Antigravity (agy).
    AGY,
    "lucide-sparkle",
    r#"path d="M11.017 2.814a1 1 0 0 1 1.966 0l1.051 5.558a2 2 0 0 0 1.594 1.594l5.558 1.051a1 1 0 0 1 0 1.966l-5.558 1.051a2 2 0 0 0-1.594 1.594l-1.051 5.558a1 1 0 0 1-1.966 0l-1.051-5.558a2 2 0 0 0-1.594-1.594l-5.558-1.051a1 1 0 0 1 0-1.966l5.558-1.051a2 2 0 0 0 1.594-1.594z""#
);
lucide!(
    /// Codex.
    CODEX,
    "lucide-hexagon",
    r#"path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16""#
);
lucide!(
    /// A shell, or any other program.
    SHELL,
    "lucide-square-terminal",
    r#"path d="m7 11 2-2-2-2""#,
    r#"path d="M11 13h4""#,
    r#"rect width="18" height="18" x="3" y="3" rx="2" ry="2""#
);
lucide!(
    /// This machine.
    MONITOR,
    "lucide-monitor",
    r#"rect width="20" height="14" x="2" y="3" rx="2""#,
    r#"line x1="8" x2="16" y1="21" y2="21""#,
    r#"line x1="12" x2="12" y1="17" y2="21""#
);
lucide!(
    /// A machine on the network.
    SERVER,
    "lucide-server",
    r#"rect width="20" height="8" x="2" y="2" rx="2" ry="2""#,
    r#"rect width="20" height="8" x="2" y="14" rx="2" ry="2""#,
    r#"line x1="6" x2="6.01" y1="6" y2="6""#,
    r#"line x1="6" x2="6.01" y1="18" y2="18""#
);
lucide!(
    /// A folded section.
    FOLDED,
    "lucide-chevron-right",
    r#"path d="m9 18 6-6-6-6""#
);
lucide!(
    /// An open section.
    UNFOLDED,
    "lucide-chevron-down",
    r#"path d="m6 9 6 6 6-6""#
);
lucide!(
    /// A new session.
    PLUS,
    "lucide-plus",
    r#"path d="M5 12h14""#,
    r#"path d="M12 5v14""#
);
