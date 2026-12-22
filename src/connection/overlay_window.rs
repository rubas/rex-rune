//! A tab streamed above the others, for Answer Stack and Quick Preview, that leaves the selection
//! and the workspace slots alone.
use super::*;

/// The next session a visible host shows but has not attached: a slot's, or after a
/// reconnect while split, the one view's selection restored from before the split (the
/// bootstrap attached no selection then). Hidden hosts attach nothing eagerly.
pub(super) fn retain_slot_attach_failed(shared: &Shared, state: &mut ControlState) {
    let m = shared.model.lock().expect("host model");
    state.slot_attach_failed.retain(|id| {
        m.visible_windows.iter().any(|w| &w.session == id)
            || m.overlay_window.as_ref().is_some_and(|w| &w.session == id)
    });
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
    retain_slot_attach_failed(shared, state);
    state.prune(&shared.model.lock().expect("host model"));
    reconcile(endpoint, shared, sender, workers, state, had_overlay);
}
