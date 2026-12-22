//! Max width (`terminal.max_columns`): a wide pane draws its terminal as a centred column
//! that is comfortable to read. One pane can switch to its full width and back.
use super::{
    term::Term,
    workspace::{HostId, Workspace},
};

impl Term {
    /// The grid's left margin and width within `room` points. A frame that is wider than Max
    /// width, because another client sized it, keeps the width it needs.
    pub fn column(&self, room: f32, cell_w: f32) -> (f32, f32) {
        let Some(most) = self.max_columns else {
            return (0., room);
        };
        let drawn = self.frame.as_ref().map_or(0, |f| f.cols);
        let width = (f32::from(most.max(drawn)) * cell_w).ceil().min(room);
        (((room - width) / 2.).floor(), width)
    }
}

impl Workspace {
    /// The most columns `key`'s pane takes, or None where it takes its full width.
    pub fn max_columns(&self, key: &(HostId, String)) -> Option<u16> {
        self.settings
            .terminal
            .max_columns()
            .filter(|_| !self.full_width_panes.contains(key))
    }

    /// What switching `key`'s pane would do, in the pane menu and Commands.
    pub fn full_width_label(&self, key: Option<&(HostId, String)>) -> &'static str {
        if key.is_some_and(|key| self.full_width_panes.contains(key)) {
            "Reading width"
        } else {
            "Full width"
        }
    }

    /// Switch a pane between Max width and its full width.
    pub fn toggle_full_width(&mut self, key: (HostId, String)) {
        if self.settings.terminal.max_columns().is_none() {
            return;
        }
        if !self.full_width_panes.remove(&key) {
            self.full_width_panes.insert(key.clone());
        }
        let most = self.max_columns(&key);
        if let Some(term) = self.terminals.get_mut(&key) {
            term.max_columns = most;
        }
        self.refresh_terminal(&key);
    }

    /// Step Max width, resize every pane to it and save.
    pub fn step_max_columns(&mut self, direction: i16) {
        self.settings.terminal.step_max_columns(direction);
        let most = self.settings.terminal.max_columns();
        if most.is_none() {
            self.full_width_panes.clear();
        }
        for (key, term) in self.terminals.iter_mut() {
            term.max_columns = most.filter(|_| !self.full_width_panes.contains(key));
        }
        self.resize_terminals();
        self.save();
    }
}
