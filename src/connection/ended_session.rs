//! Reading a session that may have just ended.
use super::*;

pub(super) fn session_not_found(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<rexrs::Error>(),
        Some(rexrs::Error::Api(rexrs::ApiError::SessionNotFound { .. }))
    )
}

/// A layout change or block close can reach us before session_destroyed.
/// Return false if Rex confirms the session is already gone.
pub(super) async fn refresh_or_remove_session(
    control: &mut Client,
    shared: &Shared,
    workers: &mut HashMap<String, PaneWorker>,
    state: &mut ControlState,
    sweep: &mut status_sweep::Reader,
    id: &str,
) -> Result<bool> {
    match refresh_for_event(control, shared, state, sweep, id).await {
        Ok(()) => Ok(true),
        Err(error) if session_not_found(&error) => {
            remove_session(shared, workers, state, sweep, id);
            Ok(false)
        }
        Err(error) => Err(error),
    }
}
