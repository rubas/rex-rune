//! One queued sync per host, however often its worker wakes the window.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// One enqueued UI update per host. Like the worker's one-slot wake channel,
/// this carries no data: sync reads the current snapshot and drains queued events.
#[derive(Default)]
pub struct HostUpdates(Arc<AtomicBool>);

impl HostUpdates {
    pub fn schedule(
        &self,
        id: HostId,
    ) -> Option<impl FnOnce(&mut Workspace, &mut Tx) + Send + 'static> {
        if self.0.swap(true, Ordering::AcqRel) {
            return None;
        }
        let queued = self.0.clone();
        Some(move |s: &mut Workspace, tx: &mut Tx| {
            // A change after the snapshot must be able to schedule its own sync.
            queued.store(false, Ordering::Release);
            s.sync_host(id, tx);
        })
    }
}
