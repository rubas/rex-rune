//! Font smoothing (#513): `interface.font_smoothing`, how Rune rasterises and places every
//! glyph of the window, chrome and terminals alike. Default is Rune's own mode for the
//! platform; Hinted is `rune::FontSmoothing::Hinted`, which fonts drawn with hinting in mind
//! need to keep their stems sharp at a fractional display scale.
//!
//! The saved choice is given to Rune as the window is built ([`at_launch`]) and again, on the
//! open window, whenever Settings changes it (`Tx::set_font_smoothing`). Only rasterisation
//! changes: nothing is measured again, so no terminal is resized and nothing is sent to a
//! server. Rune's own `--font-smoothing` flag (after `--`) still wins at launch, as it always
//! did, until a choice is made in Settings.
//!
//! One limit, on macOS only. Rune's default there (`On`) follows the system's
//! `AppleFontSmoothing` preference, and neither giving Rune a mode at launch nor switching
//! one here changes that: a window launched without the flag honours the preference again
//! whenever Default is chosen. A launch with `--font-smoothing` is different: Rune stops
//! reading the preference for that whole run, and has no public way to turn it back on
//! (`Tx` only sets the mode; `respect_user_font_smoothing` is private to Rune). Default
//! chosen in Settings during such a run is therefore Rune's `On` with smoothing, even where
//! the preference turns smoothing off, until the next launch without the flag. Do not patch
//! `vendor/rune` for it; a `Tx` setter for the preference belongs upstream.
use super::{settings_kit::select_row, workspace::Workspace};
use rex_rune::settings::interface::FontSmoothing;
use rune::{El, Tx};

/// Rune's launch flag for the same choice, given after `--` with the mode as the next word.
const FLAG: &str = "--font-smoothing";

pub(super) const LABEL: &str = "Font smoothing";
const HELP: &str = "Chrome and terminals together. Hinted fits letters to whole pixels, \
     sharper at fractional display scales.";
const FLAG_HELP: &str = " This launch's --font-smoothing applies until you choose here.";

/// The Rune mode a choice draws in.
pub fn mode(choice: FontSmoothing) -> rune::FontSmoothing {
    match choice {
        FontSmoothing::Default => rune::FontSmoothing::default(),
        FontSmoothing::Hinted => rune::FontSmoothing::Hinted,
    }
}

/// Whether this launch's Rune arguments name a mode themselves.
pub fn flagged(rune_args: &[String]) -> bool {
    rune_args.iter().any(|arg| arg == FLAG)
}

/// Give the saved choice to a window being built. Default asks Rune for nothing, so Rune's
/// own default stands, with the system's font smoothing preference where it reads one
/// (macOS). Rune's flag replaces either when the window opens.
pub fn at_launch<S>(app: rune::App<S>, choice: FontSmoothing) -> rune::App<S> {
    match choice {
        FontSmoothing::Default => app,
        choice => app.font_smoothing(mode(choice)),
    }
}

/// Font smoothing in Settings → Interface → Appearance.
pub(super) fn row(s: &Workspace) -> El {
    let choice = s.settings.interface.font_smoothing;
    let help = if s.launch_font_smoothing {
        format!("{HELP}{FLAG_HELP}")
    } else {
        HELP.to_owned()
    };
    select_row(
        "font-smoothing",
        LABEL,
        &help,
        &FontSmoothing::ALL.map(FontSmoothing::name),
        FontSmoothing::ALL
            .iter()
            .position(|listed| *listed == choice)
            .unwrap_or_default(),
        |s, i, tx| {
            if let Some(choice) = FontSmoothing::ALL.get(i) {
                s.choose_font_smoothing(*choice, tx);
            }
        },
    )
}

impl Workspace {
    /// Draw the window's text as `choice` says from the next frame, and save it. A choice
    /// made here ends the launch's `--font-smoothing`, even one that picks what was already
    /// saved, as choosing a family ends `--font`. After that flag, Default on macOS does not
    /// read the system's smoothing preference again in this run (see the module's note).
    pub fn choose_font_smoothing(&mut self, choice: FontSmoothing, tx: &mut Tx) {
        let changed = self.settings.interface.font_smoothing != choice;
        if !changed && !self.launch_font_smoothing {
            return;
        }
        self.launch_font_smoothing = false;
        self.settings.interface.font_smoothing = choice;
        tx.set_font_smoothing(mode(choice));
        if changed {
            self.save();
        }
    }
}
