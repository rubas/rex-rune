//! Keys pressed while a tab switch is on its way.
use super::*;

/// A local jump can leave either the old tab or the destination host's last
/// tab focused until the worker confirms the visit. Never send to either or
/// replay input into an unseen pane. A server action cannot silence typing.
pub(in crate::app) fn awaiting_terminal(s: &Workspace) -> bool {
    s.panel.is_none()
        && s.overlay.is_none()
        && (s.navigation.pending.as_ref().is_some_and(|p| !p.remote) || s.pending_find.is_some())
}

pub(in crate::app) fn switching(s: &mut Workspace) -> bool {
    let waiting = awaiting_terminal(s);
    if waiting {
        s.inform("Still switching tabs. Please type that again.");
    }
    waiting
}

/// Keep a key's press, repeats and release from every terminal.
pub fn consume_key(s: &mut Workspace, ev: &KeyEvent, tx: &Tx) {
    take_unnamed_chord(s, ev, tx);
}
