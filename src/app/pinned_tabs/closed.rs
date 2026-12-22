//! Pins of tabs that closed.
use super::*;

impl Workspace {
    /// A transfer by another client looks like a close followed by an open.
    /// The destination can still be showing its old layout. Undo close also
    /// returns the same window ID. Restore its position if the list is unedited.
    pub fn sync_closed_pins(&mut self, index: usize) -> bool {
        let active = &self.settings.pinned_tabs;
        let order = self.pins_before_close.as_ref().unwrap_or(active);
        let host = &self.hosts[index];
        let model = &host.model;
        let endpoint = &self.settings.hosts[index].endpoint;
        if !model.connected
            || !order.iter().any(|p| &p.endpoint == endpoint)
            || model
                .sessions
                .iter()
                .any(|s| !model.views.contains_key(&s.session_id))
        {
            return false;
        }
        let next = order.iter().filter(|pin| {
            if &pin.endpoint != endpoint {
                return active.contains(pin);
            }
            self.pin_window(index, pin).is_some()
                || self
                    .terminal_list
                    .moving_tabs
                    .keys()
                    .any(|(id, window)| *id == host.id && window == &pin.window)
        });
        if next.clone().eq(active) {
            return false;
        }
        let next: Vec<_> = next.cloned().collect();
        let complete = next.len() == order.len();
        let old = std::mem::replace(&mut self.settings.pinned_tabs, next);
        if complete {
            self.pins_before_close = None;
        } else {
            self.pins_before_close.get_or_insert(old);
        }
        self.reveal_tab_again = true;
        true
    }
}
