//! Where typing goes while a terminal is shown above the tabs.
use super::*;

impl Workspace {
    /// Whether typing waits for the server to focus the split an Activity row named. A
    /// terminal shown above the tabs takes its own typing meanwhile.
    pub fn awaiting_pane(&self) -> bool {
        (self.panel.is_some() || self.overlay.is_none()) && self.navigation.awaiting_pane()
    }

    /// [`Self::input_block`] with its host, which differs from the one on screen for a
    /// terminal shown above the tabs.
    pub fn input_key(&self) -> Option<(HostId, String)> {
        (!self.awaiting_pane())
            .then(|| self.focused_key())
            .flatten()
    }

    /// The host and session of `block` where typing goes ([`Self::term_key`]).
    pub(in crate::app) fn input_session(&self, block: &str) -> Option<(usize, String)> {
        if self.panel.is_none()
            && let Some(target) = self.overlay_target()
            && self
                .overlay_focused_block()
                .is_some_and(|(_, b)| b == block)
        {
            return Some((self.host_index(target.host)?, target.session));
        }
        Some((self.active, self.model().selected.clone()?))
    }
}
