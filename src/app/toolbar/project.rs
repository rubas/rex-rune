//! The project of the tab in front, in the room the toolbar has to spare.
use super::*;
use crate::app::project_context::{context, enabled, separate};

/// Only takes spare space: a long branch must never squeeze a live chip.
pub(super) fn project(s: &Workspace, budget: &Budget, show_buttons: bool) -> Option<El> {
    let identity_growth = if show_buttons {
        IDENTITY_MAX - IDENTITY_MIN
    } else {
        0.
    };
    let fits = enabled(s)
        && !separate(s)
        && !has_tab_track(s)
        && budget.spare >= GAP + 300. + identity_growth;
    fits.then(|| context(s, !show_buttons).pr(12.).w(0.).grow(1.))
}
