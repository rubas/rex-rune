//! The blocks where work began since the UI last took a snapshot, which wakes a snoozed
//! terminal. A short run can replace Done with Working and back to Done before the UI sees
//! either update.
use super::*;

impl HostModel {
    /// Before `event` is applied: whether it begins work in `block`.
    pub(super) fn note_work_started(&mut self, block: &str, event: &BlockEvent) {
        let started = match event {
            BlockEvent::StatusChanged { id, record } => {
                let previous = self.activity.get(block).and_then(|r| r.get(id));
                record.reports_work(id)
                    && previous.is_none_or(|old| !old.live || old.state != record.state)
            }
            BlockEvent::Progress(Some(progress)) => {
                let ran = self.progress.get(block).is_some_and(|p| p.running());
                !ran && progress.running()
            }
            _ => false,
        };
        if started {
            self.work_started.insert(block.into());
        }
    }

    /// [`report_seq::confirm`], which also begins the work it confirms.
    pub(super) fn confirm_report(&mut self, block: &str, change: &BlockEvent) -> bool {
        let confirmed = report_seq::confirm(self.activity.get_mut(block), change);
        if confirmed
            && let BlockEvent::StatusChanged { id, record } = change
            && record.reports_work(id)
        {
            self.work_started.insert(block.into());
        }
        confirmed
    }
}
