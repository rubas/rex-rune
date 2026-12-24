//! A tab's menu.
use super::*;

impl Workspace {
    /// Keep all the common snooze times on the tab itself. The clock and
    /// Commands still open the full list.
    pub fn tab_entries(&self, target: &TabTarget) -> Vec<Entry> {
        let connected =
            self.hosts[target.host].model.connected && self.tab_window(target).is_some();
        let item = |label: &'static str, action, enabled| {
            let mut entry = Entry::new(label, "", "", Intent::Window(target.clone(), action));
            entry.enabled = enabled;
            entry.id = Some(label.into());
            entry
        };
        let mut entries = vec![item("Rename…", TabAction::Rename, connected)];
        if self.snooze(target.host, &target.window).is_some() {
            entries.push(item(
                crate::app::snooze::WAKE_NOW,
                TabAction::Unsnooze,
                true,
            ));
        } else if self.lists_by_state() || self.focus_rail_active() {
            if let Some(reason) = self.snooze_blocked(target) {
                let mut snooze = item("Snooze", TabAction::SnoozeMenu, false);
                snooze.detail = reason.into();
                entries.push(snooze);
            } else {
                for (label, _, time) in crate::app::snooze::QUICK {
                    entries.push(item(label, TabAction::Snooze(time), true).in_section(1));
                }
            }
        }
        if let Some(label) = self.watch_label(target) {
            entries.push(item(label, TabAction::Watch, connected).in_section(2));
        }
        if self.lists_by_state() {
            entries.push(item(self.pin_label(target), TabAction::Pin, connected).in_section(2));
        }
        entries.push(
            item("Close…", TabAction::Close, connected)
                .in_section(2)
                .destructive(),
        );
        entries
    }
}
