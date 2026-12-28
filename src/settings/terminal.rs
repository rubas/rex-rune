//! How this client draws and copies in its terminals: the cursor's shape, the selection's
//! colours and corners, typography, and what selecting text copies. Preferences stay local;
//! changed cell metrics use the existing owner-only resize path.
use crate::terminal::CursorShape;
use serde::{Deserialize, Serialize};

mod max_columns;

/// The cursor a terminal shows until its program asks for a shape of its own. A value this
/// version doesn't know reads as Block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorStyle {
    Bar,
    Underline,
    #[default]
    #[serde(other)]
    Block,
}
impl CursorStyle {
    /// In the order the control lists them.
    pub const ALL: [CursorStyle; 3] =
        [CursorStyle::Block, CursorStyle::Bar, CursorStyle::Underline];
    pub fn name(self) -> &'static str {
        match self {
            CursorStyle::Block => "Block",
            CursorStyle::Bar => "Bar",
            CursorStyle::Underline => "Underline",
        }
    }
    pub fn shape(self) -> CursorShape {
        match self {
            CursorStyle::Block => CursorShape::Block,
            CursorStyle::Bar => CursorShape::Bar,
            CursorStyle::Underline => CursorShape::Underline,
        }
    }
}

/// How fast the cursor of the pane with the keyboard blinks. Off, the default, draws it
/// steadily. A value this version doesn't know reads as Off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorBlink {
    Slow,
    Normal,
    Fast,
    /// [`TerminalConfig::cursor_blink_ms`] is the cycle.
    Custom,
    #[default]
    #[serde(other)]
    Off,
}
impl CursorBlink {
    /// In the order the control lists them.
    pub const ALL: [CursorBlink; 5] = [
        CursorBlink::Off,
        CursorBlink::Slow,
        CursorBlink::Normal,
        CursorBlink::Fast,
        CursorBlink::Custom,
    ];
    /// The shortest and longest cycle Custom accepts, in milliseconds.
    pub const CUSTOM_MS: (u32, u32) = (400, 10_000);
    /// Normal's cycle and Custom's until it is changed: 600 ms on and 600 ms off, the blink
    /// time GTK, VTE and Ghostty default to.
    pub const NORMAL_MS: u32 = 1200;
    pub fn name(self) -> &'static str {
        match self {
            CursorBlink::Off => "Off",
            CursorBlink::Slow => "Slow",
            CursorBlink::Normal => "Normal",
            CursorBlink::Fast => "Fast",
            CursorBlink::Custom => "Custom",
        }
    }
}

/// Where one of the selection's two colours comes from. A value this version doesn't know
/// reads as Theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionColor {
    /// Each selected cell's own text colour.
    CellForeground,
    /// Each selected cell's own background.
    CellBackground,
    /// The declared terminal theme's selection colour. Without one the fill is the chrome
    /// palette's and the text keeps its own colour.
    #[default]
    #[serde(other)]
    Theme,
}
impl SelectionColor {
    /// In the order the controls list them.
    pub const ALL: [SelectionColor; 3] = [
        SelectionColor::Theme,
        SelectionColor::CellForeground,
        SelectionColor::CellBackground,
    ];
    pub fn name(self) -> &'static str {
        match self {
            SelectionColor::Theme => "Theme",
            SelectionColor::CellForeground => "Cell foreground",
            SelectionColor::CellBackground => "Cell background",
        }
    }
}

/// What a Mac's Option key does in a terminal, as Rex for macOS offers. Elsewhere Alt is
/// always Alt. A value this version doesn't know reads as Automatic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionKey {
    /// Option types the character it composes: ∫ for B, or @ for L on a German layout.
    Characters,
    /// Option is Alt (Meta): Option+B reaches the program as Alt+B.
    Alt,
    /// The left Option is Alt and the right one types the character it composes.
    #[serde(rename = "left_sends_alt")]
    LeftAlt,
    /// The right Option is Alt and the left one types the character it composes.
    #[serde(rename = "right_sends_alt")]
    RightAlt,
    /// Alt on a U.S. layout, where Option is seldom needed for characters, and characters
    /// on every other layout.
    #[default]
    #[serde(other)]
    Automatic,
}
impl OptionKey {
    /// In the order the control lists them, as Rex for macOS does.
    pub const ALL: [OptionKey; 5] = [
        OptionKey::Automatic,
        OptionKey::Characters,
        OptionKey::Alt,
        OptionKey::LeftAlt,
        OptionKey::RightAlt,
    ];
    pub fn name(self) -> &'static str {
        match self {
            OptionKey::Automatic => "Automatic (by keyboard layout)",
            OptionKey::Characters => "Composes characters",
            OptionKey::Alt => "Acts as Alt",
            OptionKey::LeftAlt => "Left sends Alt",
            OptionKey::RightAlt => "Right sends Alt",
        }
    }
    /// Whether both Option keys are Alt with the keyboard layout in use.
    pub fn acts_as_alt(self, us_layout: bool) -> bool {
        self.alt_sides(us_layout) == OptionSides::BOTH
    }
    /// Which Option keys are Alt with the keyboard layout in use.
    pub fn alt_sides(self, us_layout: bool) -> OptionSides {
        match self {
            OptionKey::Automatic if us_layout => OptionSides::BOTH,
            OptionKey::Automatic | OptionKey::Characters => OptionSides::NEITHER,
            OptionKey::Alt => OptionSides::BOTH,
            OptionKey::LeftAlt => OptionSides::LEFT,
            OptionKey::RightAlt => OptionSides::RIGHT,
        }
    }
}

/// A set of a Mac's two Option keys: those that act as Alt, or those held with a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct OptionSides {
    pub left: bool,
    pub right: bool,
}
impl OptionSides {
    pub const NEITHER: OptionSides = OptionSides {
        left: false,
        right: false,
    };
    pub const LEFT: OptionSides = OptionSides {
        left: true,
        right: false,
    };
    pub const RIGHT: OptionSides = OptionSides {
        left: false,
        right: true,
    };
    pub const BOTH: OptionSides = OptionSides {
        left: true,
        right: true,
    };
    /// Whether a key typed with the `held` Option keys is Alt with the key, where these are the
    /// keys that act as Alt, rather than the character Option composes. With both held it is
    /// Alt if either of them acts as Alt. A key whose sides are unknown (`held` empty) is Alt
    /// only when both Option keys act as Alt, as the window decides it then.
    pub fn alt_with(self, held: OptionSides) -> bool {
        (self.left && held.left)
            || (self.right && held.right)
            || (self == OptionSides::BOTH && held == OptionSides::NEITHER)
    }
}

/// When this client predicts typed characters locally before the server echoes them back
/// (Mosh-style speculative local echo). Render-only overlay; never modifies terminal state.
/// Defaults to Off. A value this version doesn't know reads as Off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalEcho {
    /// Predict locally when connection latency is noticeable and the terminal echoes input.
    Adaptive,
    /// Always predict locally when the terminal echoes input, regardless of latency.
    Always,
    /// Never predict typed characters locally (default).
    #[default]
    #[serde(other)]
    Off,
}
impl LocalEcho {
    /// In the order the control lists them.
    pub const ALL: [LocalEcho; 3] = [LocalEcho::Off, LocalEcho::Adaptive, LocalEcho::Always];
    pub fn name(self) -> &'static str {
        match self {
            LocalEcho::Off => "Off",
            LocalEcho::Adaptive => "Adaptive",
            LocalEcho::Always => "Always",
        }
    }
}

/// How an explicit click on a terminal app link is handled on this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppLinks {
    AlwaysOpen,
    NeverOpen,
    #[default]
    #[serde(other)]
    AskFirst,
}

impl AppLinks {
    pub const ALL: [Self; 3] = [Self::AskFirst, Self::AlwaysOpen, Self::NeverOpen];

    pub fn name(self) -> &'static str {
        match self {
            Self::AskFirst => "Ask First",
            Self::AlwaysOpen => "Always Open",
            Self::NeverOpen => "Never Open",
        }
    }
}

/// How this client answers OSC 52 clipboard read queries (`ESC ] 52 ; <sel> ; ?`) from
/// terminal programs. Off until the person turns it on, and an unknown value is off too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardReadAccess {
    Allow,
    Ask,
    #[default]
    #[serde(other)]
    Deny,
}

impl ClipboardReadAccess {
    /// In the order the control lists them.
    pub const ALL: [Self; 3] = [Self::Deny, Self::Ask, Self::Allow];

    pub fn name(self) -> &'static str {
        match self {
            Self::Ask => "Ask",
            Self::Allow => "Allow",
            Self::Deny => "Deny",
        }
    }
}

/// Where a new tab's terminal starts when opened without an explicit `cwd` argument. A
/// value this version doesn't know reads as Inherit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewTabCwd {
    /// Start in the server user's home directory (`~`).
    Home,
    /// Start in [`TerminalConfig::new_tab_cwd_path`].
    Custom,
    /// Inherit the focused pane's shell directory on the server (default).
    #[default]
    #[serde(other)]
    Inherit,
}
impl NewTabCwd {
    /// In the order the control lists them.
    pub const ALL: [NewTabCwd; 3] = [NewTabCwd::Inherit, NewTabCwd::Home, NewTabCwd::Custom];
    pub fn name(self) -> &'static str {
        match self {
            NewTabCwd::Inherit => "Inherit focused pane",
            NewTabCwd::Home => "Home directory (~)",
            NewTabCwd::Custom => "Custom directory",
        }
    }
}

/// Sanitize a custom new-tab directory path: reject control characters anywhere in the raw
/// input before trimming outer spaces, and require a non-empty path.
pub fn sanitize_new_tab_cwd(path: &str) -> Option<&str> {
    if path.chars().any(char::is_control) {
        return None;
    }
    let trimmed = path.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// Default terminal scroll speed multiplier.
pub const DEFAULT_SCROLL_MULTIPLIER: f32 = 1.0;
/// The slowest and fastest terminal scroll speed multipliers accepted from a file or the UI.
pub const SCROLL_MULTIPLIER_RANGE: (f32, f32) = (0.25, 5.0);
/// One step of the Scroll speed control.
pub const SCROLL_MULTIPLIER_STEP: f32 = 0.25;

/// Clamp a scroll speed multiplier into [`SCROLL_MULTIPLIER_RANGE`]. Non-finite values and
/// zero or negative values fall back to [`DEFAULT_SCROLL_MULTIPLIER`].
pub fn normalize_scroll_multiplier(multiplier: f32) -> f32 {
    if multiplier.is_finite() && multiplier > 0.0 {
        multiplier.clamp(SCROLL_MULTIPLIER_RANGE.0, SCROLL_MULTIPLIER_RANGE.1)
    } else {
        DEFAULT_SCROLL_MULTIPLIER
    }
}

/// The Terminal page's cursor, keyboard, scrolling and selection settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalConfig {
    pub font: super::typography::Typography,
    pub cursor_style: CursorStyle,
    /// Draw `cursor_style` whatever shape a program asks for.
    pub cursor_force: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub cursor_blink: CursorBlink,
    /// One whole blink, on and off, in milliseconds, under [`CursorBlink::Custom`].
    #[serde(skip_serializing_if = "is_normal_blink")]
    pub cursor_blink_ms: u32,
    /// Show the keys pressed so far of a multi-key shortcut in the toolbar.
    pub key_sequence_hints: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub option_key: OptionKey,
    /// Speculative Mosh-style local echo for slow connections (default Off).
    #[serde(default, skip_serializing_if = "is_default")]
    pub local_echo: LocalEcho,
    #[serde(skip_serializing_if = "is_default")]
    pub links_open_apps: AppLinks,
    /// Offer and remember paths used by the local path browser.
    #[serde(skip_serializing_if = "is_true")]
    pub show_recent_paths: bool,
    /// Text selected with the pointer goes to the clipboard when the button is released.
    pub copy_on_selection: bool,
    /// Text selected with the pointer also becomes the desktop's primary selection, and a
    /// middle-click pastes that selection unless the program is tracking the mouse.
    pub primary_selection: bool,
    /// Shift+middle-click pastes the primary selection even while the program tracks the
    /// mouse. Used only while [`Self::primary_selection`] is on.
    #[serde(skip_serializing_if = "is_default")]
    pub shift_middle_click_paste: bool,
    pub selection_foreground: SelectionColor,
    pub selection_background: SelectionColor,
    pub selection_rounded: bool,
    /// Keep a background colour a program sets for its pane (OSC 11) instead of substituting
    /// the theme's background.
    #[serde(default, skip_serializing_if = "is_default")]
    pub keep_program_background: bool,
    /// Maximum terminal columns in wide panes; None uses the full pane width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_columns: Option<u16>,
    /// Scale applied to terminal mouse-wheel and touchpad scrolling; 1.0 is the default.
    #[serde(
        default = "default_scroll_multiplier",
        skip_serializing_if = "is_default_scroll_multiplier",
        deserialize_with = "deserialize_scroll_multiplier"
    )]
    pub scroll_multiplier: f32,
    /// Where new tabs start when opened without an explicit `cwd` argument.
    #[serde(default, skip_serializing_if = "is_default")]
    pub new_tab_cwd: NewTabCwd,
    /// Custom directory path used when [`Self::new_tab_cwd`] is [`NewTabCwd::Custom`].
    #[serde(
        default,
        skip_serializing_if = "String::is_empty",
        deserialize_with = "deserialize_optional_string"
    )]
    pub new_tab_cwd_path: String,
    /// Whether terminal programs may read the clipboard via OSC 52 queries.
    #[serde(default, skip_serializing_if = "is_default")]
    pub clipboard_read: ClipboardReadAccess,
}
fn is_true(value: &bool) -> bool {
    *value
}
fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}
fn is_normal_blink(value: &u32) -> bool {
    *value == CursorBlink::NORMAL_MS
}
fn default_scroll_multiplier() -> f32 {
    DEFAULT_SCROLL_MULTIPLIER
}
fn is_default_scroll_multiplier(value: &f32) -> bool {
    *value == DEFAULT_SCROLL_MULTIPLIER
}
fn deserialize_optional_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}
fn deserialize_scroll_multiplier<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value.as_f64().map_or(DEFAULT_SCROLL_MULTIPLIER, |v| {
        if !v.is_finite() || v <= 0.0 {
            DEFAULT_SCROLL_MULTIPLIER
        } else {
            v.clamp(
                f64::from(SCROLL_MULTIPLIER_RANGE.0),
                f64::from(SCROLL_MULTIPLIER_RANGE.1),
            ) as f32
        }
    }))
}

impl TerminalConfig {
    /// One whole blink of the cursor, on and off, in milliseconds; none while it is steady.
    pub fn blink_cycle_ms(&self) -> Option<u32> {
        let (least, most) = CursorBlink::CUSTOM_MS;
        match self.cursor_blink {
            CursorBlink::Off => None,
            CursorBlink::Slow => Some(1600),
            CursorBlink::Normal => Some(CursorBlink::NORMAL_MS),
            CursorBlink::Fast => Some(800),
            CursorBlink::Custom => Some(self.cursor_blink_ms.clamp(least, most)),
        }
    }

    /// The terminal wheel and touchpad scroll speed multiplier, sanitized.
    pub fn scroll_multiplier(&self) -> f32 {
        normalize_scroll_multiplier(self.scroll_multiplier)
    }

    /// The custom starting directory for new tabs when valid and non-empty.
    pub fn custom_new_tab_cwd(&self) -> Option<&str> {
        sanitize_new_tab_cwd(&self.new_tab_cwd_path)
    }

    pub(super) fn normalize(&mut self) {
        self.scroll_multiplier = self.scroll_multiplier();
        self.new_tab_cwd_path = sanitize_new_tab_cwd(&self.new_tab_cwd_path)
            .unwrap_or_default()
            .to_owned();
    }
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            font: Default::default(),
            cursor_style: CursorStyle::default(),
            cursor_force: false,
            cursor_blink: CursorBlink::default(),
            cursor_blink_ms: CursorBlink::NORMAL_MS,
            key_sequence_hints: true,
            option_key: OptionKey::default(),
            local_echo: LocalEcho::default(),
            links_open_apps: AppLinks::default(),
            show_recent_paths: true,
            copy_on_selection: false,
            primary_selection: false,
            shift_middle_click_paste: false,
            selection_foreground: SelectionColor::default(),
            selection_background: SelectionColor::default(),
            selection_rounded: false,
            keep_program_background: false,
            max_columns: None,
            scroll_multiplier: DEFAULT_SCROLL_MULTIPLIER,
            new_tab_cwd: NewTabCwd::default(),
            new_tab_cwd_path: String::new(),
            clipboard_read: ClipboardReadAccess::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn a_file_from_before_these_settings_loads_with_their_defaults() {
        let old: Settings = serde_json::from_str(r#"{"font_size": 13.0}"#).unwrap();
        assert_eq!(old.terminal, TerminalConfig::default());
        let t = old.terminal;
        assert_eq!(t.cursor_style, CursorStyle::Block);
        assert!(!t.cursor_force && !t.copy_on_selection && !t.primary_selection);
        assert!(t.key_sequence_hints && !t.selection_rounded && !t.keep_program_background);
        assert_eq!(
            (t.selection_foreground, t.selection_background),
            (SelectionColor::Theme, SelectionColor::Theme)
        );
    }

    #[test]
    fn a_partial_group_and_values_from_a_newer_version_still_load() {
        let some: Settings = serde_json::from_str(
            r#"{"terminal": {"cursor_style": "bar", "selection_background": "cell_foreground",
                "selection_foreground": "sparkles", "copy_on_selection": true}}"#,
        )
        .unwrap();
        assert_eq!(some.terminal.cursor_style, CursorStyle::Bar);
        assert_eq!(
            some.terminal.selection_background,
            SelectionColor::CellForeground
        );
        assert_eq!(some.terminal.selection_foreground, SelectionColor::Theme);
        assert!(some.terminal.copy_on_selection);
        assert!(
            !some.terminal.selection_rounded,
            "old square selection stays unchanged"
        );
        let newer: Settings =
            serde_json::from_str(r#"{"terminal": {"cursor_style": "beam"}}"#).unwrap();
        assert_eq!(newer.terminal.cursor_style, CursorStyle::Block);
    }

    #[test]
    fn existing_title_and_font_keys_stay_top_level_and_unchanged() {
        let old = serde_json::json!({
            "generated_titles": true, "font_size": 17.,
            "font_family": "User Mono", "font_fallbacks": ["User Fallback"]
        });
        let mut settings: Settings = serde_json::from_value(old.clone()).unwrap();
        settings.terminal.cursor_style = CursorStyle::Underline;
        let saved = serde_json::to_value(&settings).unwrap();
        for key in [
            "generated_titles",
            "font_size",
            "font_family",
            "font_fallbacks",
        ] {
            assert_eq!(saved[key], old[key]);
            assert!(saved["terminal"].get(key).is_none());
        }
        assert_eq!(
            saved["terminal"]["font"],
            serde_json::to_value(super::super::typography::Typography::default()).unwrap()
        );
        assert_eq!(
            saved["terminal"],
            serde_json::json!({
                "cursor_style":"underline", "cursor_force":false, "key_sequence_hints":true,
                "copy_on_selection":false, "primary_selection":false,
                "selection_foreground":"theme", "selection_background":"theme", "selection_rounded":false,
                "font": super::super::typography::Typography::default()
            })
        );
    }

    #[test]
    fn every_choice_round_trips_through_a_saved_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rex-terminal-settings.json");
        for style in CursorStyle::ALL {
            for color in SelectionColor::ALL {
                let terminal = TerminalConfig {
                    cursor_style: style,
                    cursor_force: true,
                    cursor_blink: CursorBlink::Custom,
                    cursor_blink_ms: 1500,
                    key_sequence_hints: false,
                    option_key: OptionKey::Alt,
                    local_echo: LocalEcho::Adaptive,
                    links_open_apps: AppLinks::NeverOpen,
                    show_recent_paths: false,
                    copy_on_selection: true,
                    primary_selection: true,
                    shift_middle_click_paste: true,
                    selection_foreground: color,
                    selection_background: color,
                    selection_rounded: false,
                    keep_program_background: true,
                    max_columns: Some(84),
                    scroll_multiplier: 1.75,
                    new_tab_cwd: NewTabCwd::Custom,
                    new_tab_cwd_path: "/srv/app".into(),
                    clipboard_read: ClipboardReadAccess::Allow,
                    font: Default::default(),
                };
                Settings {
                    terminal: terminal.clone(),
                    ..Settings::default()
                }
                .save(&path)
                .unwrap();
                assert_eq!(Settings::load(&path).unwrap().terminal, terminal);
            }
        }
    }

    #[test]
    fn option_follows_the_layout_until_chosen_and_is_saved_only_when_chosen() {
        let old: Settings = serde_json::from_str(r#"{"terminal": {}}"#).unwrap();
        assert_eq!(old.terminal.option_key, OptionKey::Automatic);
        let saved = serde_json::to_value(&old).unwrap();
        assert!(saved["terminal"].get("option_key").is_none());
        for (key, us, other) in [
            (OptionKey::Automatic, true, false),
            (OptionKey::Characters, false, false),
            (OptionKey::Alt, true, true),
        ] {
            assert_eq!((key.acts_as_alt(true), key.acts_as_alt(false)), (us, other));
        }
        for (value, key) in [
            ("characters", OptionKey::Characters),
            ("alt", OptionKey::Alt),
            ("left_alt", OptionKey::Automatic),
        ] {
            let read: Settings =
                serde_json::from_value(serde_json::json!({"terminal": {"option_key": value}}))
                    .unwrap();
            assert_eq!(read.terminal.option_key, key);
        }
        let mut chosen = Settings::default();
        chosen.terminal.option_key = OptionKey::Characters;
        let saved = serde_json::to_value(&chosen).unwrap();
        assert_eq!(saved["terminal"]["option_key"], "characters");
    }

    #[test]
    fn one_option_key_alone_is_saved_read_back_and_sends_alt_on_its_side() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rex-option-sides.json");
        for (key, value) in [
            (OptionKey::LeftAlt, "left_sends_alt"),
            (OptionKey::RightAlt, "right_sends_alt"),
        ] {
            let mut chosen = Settings::default();
            chosen.terminal.option_key = key;
            let saved = serde_json::to_value(&chosen).unwrap();
            assert_eq!(saved["terminal"]["option_key"], value);
            chosen.save(&path).unwrap();
            assert_eq!(Settings::load(&path).unwrap().terminal.option_key, key);
        }
        assert_eq!(OptionKey::ALL.len(), 5);
        assert_eq!(
            OptionKey::ALL.map(OptionKey::name)[3..],
            ["Left sends Alt", "Right sends Alt"]
        );

        // Neither, left, right, both: whether a key typed with those Options held is Alt.
        let held = [
            OptionSides::NEITHER,
            OptionSides::LEFT,
            OptionSides::RIGHT,
            OptionSides::BOTH,
        ];
        for (key, us, other) in [
            (OptionKey::Automatic, [true; 4], [false; 4]),
            (OptionKey::Characters, [false; 4], [false; 4]),
            (OptionKey::Alt, [true; 4], [true; 4]),
            (
                OptionKey::LeftAlt,
                [false, true, false, true],
                [false, true, false, true],
            ),
            (
                OptionKey::RightAlt,
                [false, false, true, true],
                [false, false, true, true],
            ),
        ] {
            for (layout, want) in [(true, us), (false, other)] {
                let sides = key.alt_sides(layout);
                assert_eq!(held.map(|h| sides.alt_with(h)), want, "{key:?} us={layout}");
            }
        }
        // One side alone is neither "always Alt" nor "never".
        for key in [OptionKey::LeftAlt, OptionKey::RightAlt] {
            assert!(!key.acts_as_alt(true) && !key.acts_as_alt(false));
        }
    }

    #[test]
    fn keep_program_background_defaults_off_omits_default_and_round_trips() {
        let old: Settings = serde_json::from_str(r#"{"terminal": {}}"#).unwrap();
        assert!(!old.terminal.keep_program_background);
        let saved = serde_json::to_value(&old).unwrap();
        assert!(
            saved["terminal"].get("keep_program_background").is_none(),
            "default false is omitted from serialized JSON"
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rex-keep-program-bg.json");
        let mut enabled = Settings::default();
        enabled.terminal.keep_program_background = true;
        let saved = serde_json::to_value(&enabled).unwrap();
        assert_eq!(saved["terminal"]["keep_program_background"], true);
        enabled.save(&path).unwrap();
        assert!(
            Settings::load(&path)
                .unwrap()
                .terminal
                .keep_program_background
        );
    }

    #[test]
    fn shift_middle_click_paste_is_off_and_omitted_until_chosen() {
        let old: Settings =
            serde_json::from_str(r#"{"terminal": {"primary_selection": true}}"#).unwrap();
        assert!(!old.terminal.shift_middle_click_paste);
        let mut saved = serde_json::to_value(&old).unwrap();
        assert!(saved["terminal"].get("shift_middle_click_paste").is_none());

        saved["terminal"]["shift_middle_click_paste"] = true.into();
        let on: Settings = serde_json::from_value(saved).unwrap();
        assert!(on.terminal.shift_middle_click_paste);
        assert_eq!(
            serde_json::to_value(&on).unwrap()["terminal"]["shift_middle_click_paste"],
            true
        );
    }

    #[test]
    fn app_links_ask_for_old_or_unrecognized_settings() {
        for json in [r#"{}"#, r#"{"links_open_apps":"unknown"}"#] {
            let config: TerminalConfig = serde_json::from_str(json).unwrap();
            assert_eq!(config.links_open_apps, AppLinks::AskFirst);
            assert!(
                serde_json::to_value(config)
                    .unwrap()
                    .get("links_open_apps")
                    .is_none()
            );
        }
    }

    #[test]
    fn local_echo_defaults_off_omits_default_and_round_trips() {
        let old: Settings = serde_json::from_str(r#"{"terminal": {}}"#).unwrap();
        assert_eq!(old.terminal.local_echo, LocalEcho::Off);
        let saved = serde_json::to_value(&old).unwrap();
        assert!(
            saved["terminal"].get("local_echo").is_none(),
            "default Off is omitted from serialized JSON"
        );

        let unknown: Settings =
            serde_json::from_str(r#"{"terminal": {"local_echo": "telepathy"}}"#).unwrap();
        assert_eq!(unknown.terminal.local_echo, LocalEcho::Off);

        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("workspace.json");
        for (choice, wire) in [
            (LocalEcho::Adaptive, "adaptive"),
            (LocalEcho::Always, "always"),
        ] {
            let mut settings = Settings::default();
            settings.terminal.local_echo = choice;
            let saved = serde_json::to_value(&settings).unwrap();
            assert_eq!(saved["terminal"]["local_echo"], wire);
            settings.save(&path).unwrap();
            assert_eq!(Settings::load(&path).unwrap().terminal.local_echo, choice);
        }
    }

    #[test]
    fn cursor_blink_defaults_off_is_saved_only_when_chosen_and_bounds_its_cycle() {
        let old: Settings =
            serde_json::from_str(r#"{"terminal": {"cursor_style": "bar"}}"#).unwrap();
        assert_eq!(old.terminal.cursor_blink, CursorBlink::Off);
        assert_eq!(old.terminal.blink_cycle_ms(), None);
        let saved = serde_json::to_value(&old).unwrap();
        for key in ["cursor_blink", "cursor_blink_ms"] {
            assert!(saved["terminal"].get(key).is_none(), "{key} is left out");
        }
        let newer: Settings =
            serde_json::from_str(r#"{"terminal": {"cursor_blink": "strobe"}}"#).unwrap();
        assert_eq!(newer.terminal.cursor_blink, CursorBlink::Off);

        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("workspace.json");
        for (choice, wire, cycle) in [
            (CursorBlink::Slow, "slow", 1600),
            (CursorBlink::Normal, "normal", 1200),
            (CursorBlink::Fast, "fast", 800),
            (CursorBlink::Custom, "custom", 1200),
        ] {
            let mut settings = Settings::default();
            settings.terminal.cursor_blink = choice;
            let saved = serde_json::to_value(&settings).unwrap();
            assert_eq!(saved["terminal"]["cursor_blink"], wire);
            assert!(saved["terminal"].get("cursor_blink_ms").is_none());
            settings.save(&path).unwrap();
            let read = Settings::load(&path).unwrap().terminal;
            assert_eq!(read.cursor_blink, choice);
            assert_eq!(read.blink_cycle_ms(), Some(cycle));
        }
        // Only Custom reads the saved cycle, held within its range.
        for (ms, custom) in [(0, 400), (399, 400), (900, 900), (10_001, 10_000)] {
            let mut terminal = TerminalConfig {
                cursor_blink: CursorBlink::Custom,
                cursor_blink_ms: ms,
                ..TerminalConfig::default()
            };
            assert_eq!(terminal.blink_cycle_ms(), Some(custom));
            terminal.cursor_blink = CursorBlink::Fast;
            assert_eq!(terminal.blink_cycle_ms(), Some(800));
            let saved = serde_json::to_value(&terminal).unwrap();
            assert_eq!(saved["cursor_blink_ms"], ms);
        }
    }

    #[test]
    fn scroll_multiplier_defaults_to_one_is_omitted_and_sanitizes_files() {
        let old: Settings = serde_json::from_str(r#"{"terminal": {}}"#).unwrap();
        assert_eq!(old.terminal.scroll_multiplier, DEFAULT_SCROLL_MULTIPLIER);
        assert_eq!(old.terminal.scroll_multiplier(), DEFAULT_SCROLL_MULTIPLIER);
        let saved = serde_json::to_value(&old).unwrap();
        assert!(
            saved["terminal"].get("scroll_multiplier").is_none(),
            "default 1.0 is omitted from serialized JSON"
        );

        for (value, expected) in [
            (serde_json::json!(0), 1.0),
            (serde_json::json!(-2), 1.0),
            (serde_json::json!(0.05), 0.25),
            (serde_json::json!(2.5), 2.5),
            (serde_json::json!(99), 5.0),
            (serde_json::json!(1e50), 5.0),
            (serde_json::json!(1e-50), 0.25),
            (serde_json::json!("fast"), 1.0),
            (serde_json::json!(null), 1.0),
            (serde_json::json!(true), 1.0),
        ] {
            let parsed: Settings = serde_json::from_value(serde_json::json!({
                "terminal": { "scroll_multiplier": value }
            }))
            .unwrap();
            assert_eq!(parsed.terminal.scroll_multiplier(), expected, "{value}");
        }

        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(normalize_scroll_multiplier(bad), DEFAULT_SCROLL_MULTIPLIER);
        }
        assert_eq!(normalize_scroll_multiplier(0.2), SCROLL_MULTIPLIER_RANGE.0);
        assert_eq!(normalize_scroll_multiplier(7.0), SCROLL_MULTIPLIER_RANGE.1);
        assert_eq!(normalize_scroll_multiplier(1.5), 1.5);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let mut settings = Settings::default();
        settings.terminal.scroll_multiplier = 2.25;
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["terminal"]["scroll_multiplier"], 2.25);
        settings.save(&path).unwrap();
        let back = Settings::load(&path).unwrap();
        assert_eq!(back.terminal.scroll_multiplier, 2.25);
        assert_eq!(back.terminal.scroll_multiplier(), 2.25);

        // A hand-edited invalid value is sanitized on load.
        let mut raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        raw["terminal"]["scroll_multiplier"] = serde_json::json!(0);
        std::fs::write(&path, serde_json::to_vec_pretty(&raw).unwrap()).unwrap();
        let loaded = Settings::load(&path).unwrap();
        assert_eq!(loaded.terminal.scroll_multiplier, DEFAULT_SCROLL_MULTIPLIER);

        let mut invalid = TerminalConfig {
            scroll_multiplier: f32::NAN,
            ..TerminalConfig::default()
        };
        assert_eq!(invalid.scroll_multiplier(), DEFAULT_SCROLL_MULTIPLIER);
        invalid.normalize();
        assert_eq!(invalid.scroll_multiplier, DEFAULT_SCROLL_MULTIPLIER);
        let mut clamped = TerminalConfig {
            scroll_multiplier: 0.05,
            ..TerminalConfig::default()
        };
        clamped.normalize();
        assert_eq!(clamped.scroll_multiplier, SCROLL_MULTIPLIER_RANGE.0);
    }

    #[test]
    fn new_tab_cwd_defaults_to_inherit_omits_defaults_and_sanitizes_custom_paths() {
        let old: Settings = serde_json::from_str(r#"{"terminal": {}}"#).unwrap();
        assert_eq!(old.terminal.new_tab_cwd, NewTabCwd::Inherit);
        assert!(old.terminal.new_tab_cwd_path.is_empty());
        assert_eq!(old.terminal.custom_new_tab_cwd(), None);
        let saved = serde_json::to_value(&old).unwrap();
        assert!(saved["terminal"].get("new_tab_cwd").is_none());
        assert!(saved["terminal"].get("new_tab_cwd_path").is_none());

        let unknown: Settings = serde_json::from_str(
            r#"{"terminal": {"new_tab_cwd": "future_mode", "new_tab_cwd_path": null}}"#,
        )
        .unwrap();
        assert_eq!(unknown.terminal.new_tab_cwd, NewTabCwd::Inherit);
        assert!(unknown.terminal.new_tab_cwd_path.is_empty());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        for (mode, wire) in [(NewTabCwd::Home, "home"), (NewTabCwd::Custom, "custom")] {
            let mut settings = Settings::default();
            settings.terminal.new_tab_cwd = mode;
            let saved = serde_json::to_value(&settings).unwrap();
            assert_eq!(saved["terminal"]["new_tab_cwd"], wire);
            assert!(saved["terminal"].get("new_tab_cwd_path").is_none());
            settings.save(&path).unwrap();
            assert_eq!(Settings::load(&path).unwrap().terminal.new_tab_cwd, mode);
        }

        let mut custom = Settings::default();
        custom.terminal.new_tab_cwd = NewTabCwd::Custom;
        custom.terminal.new_tab_cwd_path = "/srv/work".into();
        custom.save(&path).unwrap();
        let loaded = Settings::load(&path).unwrap();
        assert_eq!(loaded.terminal.new_tab_cwd, NewTabCwd::Custom);
        assert_eq!(loaded.terminal.new_tab_cwd_path, "/srv/work");
        assert_eq!(loaded.terminal.custom_new_tab_cwd(), Some("/srv/work"));

        // Switching back to Inherit omits new_tab_cwd while retaining the remembered path.
        let mut back = loaded;
        back.terminal.new_tab_cwd = NewTabCwd::Inherit;
        let saved = serde_json::to_value(&back).unwrap();
        assert!(saved["terminal"].get("new_tab_cwd").is_none());
        assert_eq!(saved["terminal"]["new_tab_cwd_path"], "/srv/work");

        // Whitespace and control characters are sanitized on load and lookup; control chars
        // anywhere (leading, trailing, or internal) are rejected before trimming.
        for (raw, expected) in [
            ("", None),
            ("     ", None),
            ("  /srv/app  ", Some("/srv/app")),
            ("\t/srv/app", None),
            ("/srv/app\n", None),
            ("/srv/app\r", None),
            ("/srv/bad\npath", None),
            ("/srv/bad\tpath", None),
            ("/srv/bad\0path", None),
        ] {
            assert_eq!(sanitize_new_tab_cwd(raw), expected, "{raw:?}");
        }
        std::fs::write(
            &path,
            r#"{"terminal": {"new_tab_cwd": "custom", "new_tab_cwd_path": "  /srv/trimmed  "}}"#,
        )
        .unwrap();
        let loaded = Settings::load(&path).unwrap();
        assert_eq!(loaded.terminal.new_tab_cwd_path, "/srv/trimmed");

        for control in ["\t/srv/app", "/srv/app\n", "/srv/app\r", "/srv/\0app"] {
            std::fs::write(
                &path,
                serde_json::to_vec(&serde_json::json!({
                    "terminal": { "new_tab_cwd": "custom", "new_tab_cwd_path": control }
                }))
                .unwrap(),
            )
            .unwrap();
            let rejected = Settings::load(&path).unwrap();
            assert!(
                rejected.terminal.new_tab_cwd_path.is_empty(),
                "expected control-char path {control:?} to be cleared"
            );
        }

        std::fs::write(
            &path,
            r#"{"terminal": {"new_tab_cwd": "custom", "new_tab_cwd_path": "   "}}"#,
        )
        .unwrap();
        let blank = Settings::load(&path).unwrap();
        assert_eq!(blank.terminal.new_tab_cwd, NewTabCwd::Custom);
        assert!(blank.terminal.new_tab_cwd_path.is_empty());
        assert_eq!(blank.terminal.custom_new_tab_cwd(), None);
    }

    #[test]
    fn clipboard_read_defaults_to_deny_omits_default_and_maps_unknown_to_deny() {
        let old: Settings = serde_json::from_str(r#"{"terminal": {}}"#).unwrap();
        assert_eq!(old.terminal.clipboard_read, ClipboardReadAccess::Deny);
        let saved = serde_json::to_value(&old).unwrap();
        assert!(
            saved["terminal"].get("clipboard_read").is_none(),
            "default Deny is omitted from serialized JSON"
        );

        for raw in [
            r#"{"terminal": {"clipboard_read": "always"}}"#,
            r#"{"terminal": {"clipboard_read": "auto"}}"#,
            r#"{"terminal": {"clipboard_read": "future_mode"}}"#,
        ] {
            let unknown: Settings = serde_json::from_str(raw).unwrap();
            assert_eq!(
                unknown.terminal.clipboard_read,
                ClipboardReadAccess::Deny,
                "unknown values must fall back to Deny: {raw}"
            );
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        for (choice, wire) in [
            (ClipboardReadAccess::Allow, "allow"),
            (ClipboardReadAccess::Ask, "ask"),
        ] {
            let mut settings = Settings::default();
            settings.terminal.clipboard_read = choice;
            let saved = serde_json::to_value(&settings).unwrap();
            assert_eq!(saved["terminal"]["clipboard_read"], wire);
            settings.save(&path).unwrap();
            assert_eq!(
                Settings::load(&path).unwrap().terminal.clipboard_read,
                choice
            );
        }

        // Explicit "deny" in JSON round-trips to Deny and omits on save.
        let explicit_deny: Settings =
            serde_json::from_str(r#"{"terminal": {"clipboard_read": "deny"}}"#).unwrap();
        assert_eq!(
            explicit_deny.terminal.clipboard_read,
            ClipboardReadAccess::Deny
        );
        let saved = serde_json::to_value(&explicit_deny).unwrap();
        assert!(saved["terminal"].get("clipboard_read").is_none());
    }
}
