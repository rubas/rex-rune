//! Local chrome choice and Rune's native appearance signal.
use super::{
    panel::PanelKind,
    platform::appearance::Desktop,
    theme::{Palette, native_scheme, resolved_palette, set_palette},
    workspace::Workspace,
};
use rex_rune::{
    chrome_theme::{ResolvedTheme, ThemeLibrary},
    platform::dirs::themes_dir_for,
    settings::{ChromeTheme, Settings, TerminalThemeChoice},
    terminal_theme::ThemeDirs,
};
use rune::{Tx, WakeKey};
use std::{path::Path, sync::Arc};

mod theme_files;
pub use theme_files::ThemeWatch;
/// How often the file of an imported theme in use is read again, in seconds.
const THEME_FILE_POLL: f64 = 1.;

/// The one wake the theme file's next read is armed under.
const THEME_FILE_WAKE: WakeKey = WakeKey::new(0x0074_6865_6d65);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChromeSlot {
    Manual,
    Light,
    Dark,
}

impl ChromeSlot {
    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Theme",
            Self::Light => "Light theme",
            Self::Dark => "Dark theme",
        }
    }

    pub fn chosen(self, settings: &Settings) -> &ChromeTheme {
        match self {
            Self::Manual => &settings.chrome_theme,
            Self::Light => &settings.light_chrome_theme,
            Self::Dark => &settings.dark_chrome_theme,
        }
    }
}

/// The terminal theme settings: the one theme (`terminal_theme`), and the light and dark
/// pair terminals switch between once the Theme is **Match system appearance** (#514). The
/// pair follows the system by itself, whether or not the chrome does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalSlot {
    Manual,
    Light,
    Dark,
}

impl TerminalSlot {
    /// The Theme that is a light and a dark theme: the terminal's own name for what the
    /// Interface page's switch of the same name does for the chrome.
    pub const MATCH_SYSTEM: &str = "Match system appearance";
    pub const LIGHT_KEY: &str = "light-terminal-theme";
    pub const DARK_KEY: &str = "dark-terminal-theme";

    /// The row's name in Settings → Terminal → Colours.
    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Theme",
            Self::Light => "Light theme",
            Self::Dark => "Dark theme",
        }
    }

    /// The picker's title, which is read away from the Terminal page.
    pub fn title(self) -> &'static str {
        match self {
            Self::Manual => "Terminal theme",
            Self::Light => "Light terminal theme",
            Self::Dark => "Dark terminal theme",
        }
    }

    /// What this slot declares: its own choice, or for a light or dark slot nobody chose
    /// yet, the manual theme.
    pub fn chosen(self, settings: &Settings) -> &TerminalThemeChoice {
        let own = match self {
            Self::Manual => None,
            Self::Light => settings.light_terminal_theme.as_ref(),
            Self::Dark => settings.dark_terminal_theme.as_ref(),
        };
        own.unwrap_or(&settings.terminal_theme)
    }

    fn of(settings: &Settings, system_dark: bool) -> Self {
        if !settings.match_system_terminal_theme {
            Self::Manual
        } else if system_dark {
            Self::Dark
        } else {
            Self::Light
        }
    }
}

pub struct ChromeState {
    pub library: ThemeLibrary,
    pub palette: Arc<Palette>,
    system_dark: Option<bool>,
    pub(super) watch: ThemeWatch,
    /// What the desktop itself said. Where it states no preference Rune still answers dark;
    /// following the system then draws light instead.
    pub desktop: Desktop,
    /// Whether the desktop is asked and will answer (`platform::appearance::answers`). Until
    /// it has, what Rune says about light or dark is its dark stand-in, not the desktop's.
    pub desktop_answers: bool,
    /// The theme whose file was read last, and when it is read again on Rune's clock: never
    /// while `watch` reports its changes. None while nothing is followed: a built-in theme, or
    /// a window that is not on screen.
    next_read: Option<(ChromeTheme, Option<f64>)>,
}

impl ChromeState {
    /// `watch` is armed before the themes are read, so a theme written while the window
    /// starts is either read here or marks the folder changed.
    pub fn new(settings: &Settings, path: &Path, dirs: &ThemeDirs, watch: ThemeWatch) -> Self {
        let library = ThemeLibrary::selected(&themes_dir_for(path), dirs, &chosen(settings));
        let desktop = super::platform::appearance::current();
        let system_dark = (desktop == Desktop::Neither).then_some(false);
        let (id, theme) =
            library.resolve(active_slot(settings, system_dark.unwrap_or(true)).chosen(settings));
        let palette = resolved_palette(id, theme);
        Self {
            library,
            palette,
            system_dark,
            watch,
            desktop,
            desktop_answers: super::platform::appearance::answers(),
            next_read: None,
        }
    }

    /// Whether native popups and menus follow the system: only while following it and the
    /// desktop states a preference. Otherwise they take the drawn palette's.
    pub fn native_follows(&self, settings: &Settings) -> bool {
        settings.match_system_appearance && self.desktop != Desktop::Neither
    }

    pub fn active_theme(&self, settings: &Settings) -> &ResolvedTheme {
        self.library
            .resolve(active_slot(settings, self.system_dark.unwrap_or(true)).chosen(settings))
            .1
    }

    /// The chrome theme drawn under a system that is dark or light.
    fn theme_under(&self, settings: &Settings, system_dark: bool) -> &ResolvedTheme {
        self.library
            .resolve(active_slot(settings, system_dark).chosen(settings))
            .1
    }

    /// The terminal theme choice in effect: the manual one, or the system appearance's slot
    /// while terminals match the system. Not known yet while
    /// [`Self::terminal_waits_for_system`] holds.
    pub fn terminal_choice<'a>(&self, settings: &'a Settings) -> &'a TerminalThemeChoice {
        settings.terminal_theme_for(self.system_dark.unwrap_or(true))
    }

    /// Whether the terminal theme to declare is still unknown: it depends on the system's
    /// appearance, through its own switch or through a chrome that follows the system, and
    /// the system has not said yet. Nothing provisional is declared until it has. On Linux
    /// that is the desktop's own answer, not Rune's first frame: Rune stops waiting for a
    /// slow portal after a tenth of a second and draws dark, and a light desktop's
    /// terminals would be declared dark, or reset to the server's colours, for that moment.
    pub fn terminal_waits_for_system(&self, settings: &Settings) -> bool {
        (self.system_dark.is_none() || (self.desktop_answers && self.desktop == Desktop::Unread))
            && (settings.match_system_terminal_theme
                || (settings.match_system_appearance
                    && settings.terminal_theme == TerminalThemeChoice::FollowChrome))
    }
}

/// The themes chosen in every slot.
fn chosen(settings: &Settings) -> [&ChromeTheme; 3] {
    [ChromeSlot::Manual, ChromeSlot::Dark, ChromeSlot::Light].map(|slot| slot.chosen(settings))
}

/// A new install starts in the desktop's own colours, where the desktop keeps a theme file
/// that can be read now. Every slot takes it, so the desktop's theme is followed whether or
/// not the system's light or dark preference is, and its paired terminal theme comes with it
/// as it does with a palette chosen in the picker. Nothing is written here: the first save
/// writes these like any other choice. Settings that already exist are never changed.
/// A file of the desktop's name in `themes`, such as `omarchy.toml`, comes first: a script
/// of the person's writes it with more colours than the desktop's own file has.
pub fn start_with_desktop_theme(settings: &mut Settings, themes: &Path, dirs: &ThemeDirs) {
    if !settings.fresh_install {
        return;
    }
    let ids = dirs.desktop.iter().flat_map(|(name, _)| {
        [
            format!("custom:{}", name.to_lowercase()),
            format!("desktop:{name}"),
        ]
    });
    // A name `from_id` refuses would come back as Midnight: leave the defaults alone.
    let theme = ids.map(|id| ChromeTheme::from_id(&id)).find(|theme| {
        theme.builtin_preset().is_none()
            && ThemeLibrary::selected(themes, dirs, &[theme])
                .resolve(theme)
                .0
                == theme
    });
    if let Some(theme) = theme {
        settings.chrome_theme = theme.clone();
        settings.light_chrome_theme = theme.clone();
        settings.dark_chrome_theme = theme;
        settings.terminal_theme = TerminalThemeChoice::FollowChrome;
    }
}

/// Whether the system is dark, where that is known. A desktop that answered is taken at
/// its word: dark, or light, which is also how one with no preference is drawn. Rune's own
/// reading stands in only until then, and where no desktop is asked. It is the same answer
/// a frame later: Rune takes it in when it paints, and polls an idle window before that, so
/// on the poll that brings a light desktop's first answer Rune still says the dark it drew
/// with, and that must not be declared.
fn system_is_dark(desktop: Desktop, tx: &Tx) -> Option<bool> {
    match desktop {
        Desktop::Dark => Some(true),
        Desktop::Light | Desktop::Neither => Some(false),
        Desktop::Unread => tx.system_dark(),
    }
}

fn active_slot(settings: &Settings, system_dark: bool) -> ChromeSlot {
    if !settings.match_system_appearance {
        ChromeSlot::Manual
    } else if system_dark {
        ChromeSlot::Dark
    } else {
        ChromeSlot::Light
    }
}

impl Workspace {
    pub fn current_chrome_slot(&self) -> ChromeSlot {
        active_slot(&self.settings, self.chrome.system_dark.unwrap_or(true))
    }

    pub fn chrome_choice(&self, slot: ChromeSlot) -> (&ChromeTheme, &ResolvedTheme) {
        self.chrome.library.resolve(slot.chosen(&self.settings))
    }

    pub fn current_terminal_slot(&self) -> TerminalSlot {
        TerminalSlot::of(&self.settings, self.chrome.system_dark.unwrap_or(true))
    }

    /// The terminal theme choice in effect (see [`ChromeState::terminal_choice`]).
    pub fn terminal_theme_choice(&self) -> &TerminalThemeChoice {
        self.chrome.terminal_choice(&self.settings)
    }

    /// The chrome theme Follow chrome pairs with in `slot`: the one drawn while that slot is
    /// in effect, which for a light or dark slot is the chrome's own for that appearance
    /// where the chrome matches the system too.
    pub fn chrome_under(&self, slot: TerminalSlot) -> &ResolvedTheme {
        match slot {
            TerminalSlot::Manual => self.chrome.active_theme(&self.settings),
            TerminalSlot::Light => self.chrome.theme_under(&self.settings, false),
            TerminalSlot::Dark => self.chrome.theme_under(&self.settings, true),
        }
    }

    /// Called from Rune's existing frame callback. Rune wakes it on a native appearance
    /// change, including Linux portal updates. Rex schedules no wake or platform query.
    /// A desktop that states no preference is drawn light (see `platform::appearance`).
    pub fn system_appearance(&mut self, tx: &mut Tx) -> bool {
        // Read before the desktop's answer is taken in: that answer may be what ends the wait.
        let waited = self.chrome.terminal_waits_for_system(&self.settings);
        let desktop = match super::platform::appearance::current() {
            Desktop::Unread => self.chrome.desktop,
            answered => answered,
        };
        // The desktop's answer is taken in with the appearance it goes with, never ahead of
        // it: a frame that cannot say leaves both for the next.
        let Some(dark) = system_is_dark(desktop, tx) else {
            return false;
        };
        let desktop_changed = desktop != self.chrome.desktop;
        if self.chrome.system_dark == Some(dark) && !desktop_changed {
            return false;
        }
        self.chrome.desktop = desktop;
        self.chrome.system_dark = Some(dark);
        let follow = self.settings.match_system_appearance;
        // The terminal's own slot first: the chrome then finds its pair already declared.
        let terminal =
            self.settings.match_system_terminal_theme && self.sync_terminal_theme(waited, tx);
        let changed = (follow && self.sync_chrome(tx)) || terminal;
        if desktop_changed && follow {
            self.handle.set_color_scheme(native_scheme(
                self.chrome.native_follows(&self.settings),
                &self.chrome.palette,
            ));
        }
        changed
    }

    /// Follow the file of the imported theme in use, so a desktop's theme change or an edit
    /// shows without a restart. A change in the watched custom folder reads it at once, on
    /// screen or not. The file of any other theme is read again once `clock` (seconds) reaches
    /// the next read, and this asks to be woken for the one after. Only the theme being drawn
    /// is read, and another one as soon as it is drawn. A theme with no file here (a built-in
    /// one, or a desktop this computer does not list) reads nothing and asks for no wake, and
    /// neither does a window that is not on screen: Rune wakes this when it shows again, and
    /// the file is read then. A file that is gone, unreadable or holds no colours keeps the
    /// colours it had (`ThemeLibrary::reload`), and a theme that changed reaches the chrome
    /// and, under Follow chrome, every connected host in the same frame.
    pub(super) fn poll_theme_file(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let edited = self.chrome.watch.take();
        let chosen = self.current_chrome_slot().chosen(&self.settings);
        if !ThemeLibrary::has_file(&self.theme_dirs, chosen) || !(edited || tx.window_visible()) {
            if self.chrome.next_read.take().is_some() {
                tx.cancel_wake(THEME_FILE_WAKE);
            }
            return false;
        }
        if !edited
            && let Some((theme, next)) = &self.chrome.next_read
            && theme == chosen
            && next.is_none_or(|next| clock < next)
        {
            // The same deadline until it is due, so asking on every poll changes nothing.
            if let Some(next) = *next {
                tx.wake_at_key(THEME_FILE_WAKE, next);
            }
            return false;
        }
        let watched = self.chrome.watch.active() && chosen.id().starts_with("custom:");
        let next = (!watched).then_some(clock + THEME_FILE_POLL);
        match next {
            Some(next) => tx.wake_at_key(THEME_FILE_WAKE, next),
            None => tx.cancel_wake(THEME_FILE_WAKE),
        }
        self.chrome.library.reload(
            &themes_dir_for(&self.settings_path),
            &self.theme_dirs,
            chosen,
        );
        self.chrome.next_read = Some((chosen.clone(), next));
        self.sync_chrome(tx)
    }

    /// Whether the theme file in use is being followed: a read is armed.
    #[cfg(test)]
    pub fn follows_theme_file(&self) -> bool {
        self.chrome.next_read.is_some()
    }

    /// Take the system's appearance as it is now, for a setting that starts or stops
    /// following it. Returns whether the terminal theme was still waiting to hear it.
    fn read_system_appearance(&mut self, tx: &Tx) -> bool {
        let waited = self.chrome.terminal_waits_for_system(&self.settings);
        if let Some(dark) = system_is_dark(self.chrome.desktop, tx) {
            self.chrome.system_dark = Some(dark);
        }
        waited
    }

    /// The Theme picker's **Match system appearance**: declare the light or the dark terminal
    /// theme with the system from now on, whatever the chrome follows (#514). Neither slot is
    /// seeded: one nobody chose declares the theme there was, so this changes no colours
    /// until a slot is chosen. Choosing any other Theme goes back to one theme
    /// (`Workspace::apply_theme`) without forgetting either slot.
    pub fn match_terminal_theme_to_system(&mut self, tx: &mut Tx) {
        let waited = self.read_system_appearance(tx);
        self.settings.match_system_terminal_theme = true;
        self.settings.terminal_theme_chosen = true;
        self.sync_terminal_theme(waited, tx);
        // The reading above may be the chrome's first too.
        self.sync_chrome(tx);
        self.save();
    }

    /// Declare the terminal theme choice in effect where it is not the one declared now:
    /// after the system changed appearance while terminals match it, or when they start to.
    /// A named Ghostty theme is read from its file here, as it is when chosen and at launch.
    /// `waited` says nothing was declared yet because the system had not said, so what is in
    /// effect is sent even where it resolves to what this window already held. A theme that
    /// can't be read is reported and leaves the server's colours, as it does at launch, and
    /// the slot keeps its choice for when the file is back.
    pub(super) fn sync_terminal_theme(&mut self, waited: bool, tx: &mut Tx) -> bool {
        if self.chrome.terminal_waits_for_system(&self.settings) {
            return false;
        }
        let paired = &self.chrome.active_theme(&self.settings).terminal;
        let theme = match self
            .theme_dirs
            .resolve(self.terminal_theme_choice(), paired)
        {
            Ok(theme) => theme,
            Err(error) => {
                self.notify(format!("{error:#}; following the server's colours"));
                None
            }
        };
        let changed = theme != self.term_theme;
        self.term_theme = theme;
        if changed {
            tx.instant();
        }
        if changed || (waited && self.declared_theme().is_some()) {
            self.declare_theme();
        }
        changed
    }

    pub fn toggle_system_appearance(&mut self, tx: &mut Tx) {
        let waited = self.read_system_appearance(tx);
        let follow = !self.settings.match_system_appearance;
        if follow && !self.settings.appearance_slots_seeded {
            let manual = self.settings.chrome_theme.clone();
            let dark = self.chrome_choice(ChromeSlot::Manual).1.palette.dark;
            if dark && self.settings.dark_chrome_theme.is_default() {
                self.settings.dark_chrome_theme = manual;
            } else if !dark && self.settings.light_chrome_theme.is_light_default() {
                self.settings.light_chrome_theme = manual;
            }
        }
        self.settings.appearance_slots_seeded = true;
        self.settings.match_system_appearance = follow;
        // The terminals' own slot does not move with the chrome's switch: only a first
        // reading of the system is theirs to declare. A slot that follows the chrome is
        // `sync_chrome`'s, and a named theme is not read again, so one whose file has gone
        // since it was declared stays as it is.
        if waited && self.settings.match_system_terminal_theme {
            self.sync_terminal_theme(waited, tx);
        }
        self.sync_chrome(tx);
        self.handle.set_color_scheme(native_scheme(
            self.chrome.native_follows(&self.settings),
            &self.chrome.palette,
        ));
        self.save();
    }

    /// Update chrome and the terminal declaration together, without recolouring server output.
    pub(super) fn sync_chrome(&mut self, tx: &mut Tx) -> bool {
        let (id, theme) = self.chrome_choice(self.current_chrome_slot());
        let next_palette =
            (**self.chrome.palette != theme.palette).then(|| resolved_palette(id, theme));
        let next_terminal = (*self.terminal_theme_choice() == TerminalThemeChoice::FollowChrome
            && !self.chrome.terminal_waits_for_system(&self.settings)
            && self.term_theme.as_ref() != Some(&theme.terminal))
        .then(|| theme.terminal.clone());
        let changed = next_palette.is_some() || next_terminal.is_some();
        if changed {
            tx.instant();
        }
        if let Some(palette) = next_palette {
            if !self.chrome.native_follows(&self.settings)
                && self.chrome.palette.dark != palette.dark
            {
                self.handle.set_color_scheme(native_scheme(false, &palette));
            }
            set_palette(palette.clone());
            self.chrome.palette = palette;
        }
        if let Some(terminal) = next_terminal {
            self.term_theme = Some(terminal);
            self.declare_theme();
        }
        changed
    }

    pub fn set_chrome(&mut self, chrome: ChromeTheme, tx: &mut Tx) {
        let slot = match self.panel.as_ref().map(|p| &p.kind) {
            Some(PanelKind::Chromes(slot)) => *slot,
            _ => self.current_chrome_slot(),
        };
        let selected = match slot {
            ChromeSlot::Manual => &mut self.settings.chrome_theme,
            ChromeSlot::Light => &mut self.settings.light_chrome_theme,
            ChromeSlot::Dark => &mut self.settings.dark_chrome_theme,
        };
        if *selected == chrome {
            return;
        }
        *selected = chrome;
        if slot == self.current_chrome_slot()
            && !self.settings.terminal_theme_chosen
            && self.settings.terminal_theme == TerminalThemeChoice::FollowServer
        {
            self.settings.terminal_theme = TerminalThemeChoice::FollowChrome;
        }
        self.sync_chrome(tx);
        self.save();
    }

    pub fn open_chromes(&mut self, slot: ChromeSlot, tx: &mut Tx) {
        self.chrome.library =
            ThemeLibrary::scan(&themes_dir_for(&self.settings_path), &self.theme_dirs);
        self.sync_chrome(tx);
        self.open_panel(
            PanelKind::Chromes(slot),
            slot.label(),
            &[("", "Filter themes…", "")],
        );
        if let Some(current) = self.entries().iter().position(|e| e.current) {
            let panel = self.panel.as_mut().unwrap();
            panel.selected = current;
            panel.reveal = true;
        }
    }
}
