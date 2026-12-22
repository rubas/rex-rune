//! A tab streamed above the others, for Answer Stack and Quick Preview, that leaves the selection
//! and the workspace slots alone.
use super::*;

impl HostModel {
    /// Every window on screen: the slots' or the selected one ([`Self::slot_targets`]), then
    /// the overlay's.
    pub(super) fn visible_targets(&self) -> Vec<(&str, &session::Window)> {
        let mut targets = self.slot_targets();
        if let Some(overlay) = &self.overlay_window
            && let Some(window) = self.window_in(&overlay.session, overlay.window.as_deref())
        {
            targets.push((overlay.session.as_str(), window));
        }
        targets
    }

    /// Whether `window` is the overlay's. The overlay can show any pane of it, also one that a zoom
    /// or a minimized layer hides in the tab: the pane that waits.
    pub(super) fn overlay_shows(&self, session: &str, window: &session::Window) -> bool {
        self.overlay_window
            .as_ref()
            .is_some_and(|o| o.session == session && o.window == window.window_id)
    }

    pub(super) fn shown_windows(&self) -> impl Iterator<Item = &VisibleWindow> {
        self.visible_windows.iter().chain(&self.overlay_window)
    }

    /// Whether `session` is on screen as the selection, without workspace slots.
    pub(super) fn shows_selection(&self, session: &str) -> bool {
        self.visible && self.visible_windows.is_empty() && self.selected.as_deref() == Some(session)
    }
}

/// [`next_slot_attach`], then the overlay's session.
pub(super) fn next_attach(m: &HostModel, state: &ControlState) -> Option<String> {
    next_slot_attach(m, state).or_else(|| {
        let id = &m.overlay_window.as_ref()?.session;
        (!state.attached.contains(id)
            && !state.slot_attach_failed.contains(id)
            && m.sessions.iter().any(|s| s.session_id == *id))
        .then(|| id.clone())
    })
}

pub(super) fn apply_overlay_window(
    target: Option<VisibleWindow>,
    endpoint: &str,
    shared: &Shared,
    sender: &flume::Sender<HostCommand>,
    workers: &mut HashMap<String, PaneWorker>,
    state: &mut ControlState,
) {
    let had_overlay = shared
        .model
        .lock()
        .expect("host model")
        .overlay_window
        .is_some();
    shared.update(|m| {
        m.overlay_window = target;
    });
    {
        let m = shared.model.lock().expect("host model");
        let shown = |id: &String| m.shown_windows().any(|w| w.session == *id);
        state.slot_attach_failed.retain(shown);
        state.prune(&m);
    }
    reconcile(endpoint, shared, sender, workers, state, had_overlay);
}
