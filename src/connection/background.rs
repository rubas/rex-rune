//! Move to Background.
use super::*;

/// Transfer a tab to the host's first session called `label`, made for it when there is none.
/// False when the connection changed or its server is too old, so nothing was sent.
#[allow(clippy::too_many_arguments)]
pub(super) async fn transfer_to_labelled(
    control: &mut Client,
    shared: &Shared,
    workers: &mut HashMap<String, PaneWorker>,
    state: &mut ControlState,
    sweep: &mut status_sweep::Reader,
    epoch: u64,
    (from, window): (String, String),
    label: String,
) -> Result<bool> {
    let found = {
        let m = shared.model.lock().expect("host model");
        if epoch != m.connection_epoch
            || control.welcome().api_revision < TRANSFER_WINDOW_MIN_API_REVISION
        {
            return Ok(false);
        }
        // Read here, not when the person chose the move: a move queued behind the one
        // that made the session finds it listed.
        m.sessions
            .iter()
            .find(|s| s.label == label)
            .map(|s| s.session_id.clone())
    };
    let to = match found {
        Some(to) => to,
        None => {
            let created = request(control, "session.create", json!({"label": label})).await?;
            let to = created["session_id"]
                .as_str()
                .context("new session ID")?
                .to_owned();
            list(control, shared, state, sweep).await?;
            to
        }
    };
    let transfer = session::TransferWindow::new(from.clone(), window, to.clone());
    let (method, payload) = LayoutDrop::TransferWindow(transfer).wire();
    request(control, method, payload).await?;
    let cached = shared
        .model
        .lock()
        .expect("host model")
        .views
        .contains_key(&to);
    // Before the source, as for a dropped tab, and also when it is not cached: the list by
    // state shows the background session either way.
    refresh_destination(control, shared, workers, state, sweep, &to).await?;
    if !cached {
        // Read only for the move, as a prefetch reads it: not a session this client opened.
        shared.update(|m| {
            if m.selected.as_deref() != Some(to.as_str()) && m.views.contains_key(&to) {
                m.background_views.insert(to);
            }
        });
    }
    after_request(control, shared, workers, state, sweep, Some(&from)).await?;
    Ok(true)
}
