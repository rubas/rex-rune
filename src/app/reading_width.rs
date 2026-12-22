//! Max width (`terminal.max_columns`): a wide pane draws its terminal as a centred column
//! that is comfortable to read. One pane can switch to its full width and back.
use super::{
    panel::{PaneAction, PaneTarget},
    settings_kit::{card, footnote, section, setting, stepper},
    term::Term,
    workspace::{HostId, Workspace},
};
use rune::El;

impl Term {
    /// The grid's left margin and width within `room` points. A frame that is wider than Max
    /// width, because another client sized it, takes the room it needs.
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

    /// What switching `target` would do, in the pane menu and Commands.
    pub fn full_width_label(&self, target: &PaneTarget) -> &'static str {
        let key = (target.host_id, target.block.clone());
        if self.full_width_panes.contains(&key) {
            "Reading width"
        } else {
            "Full width"
        }
    }

    /// The pane menu's row, below Zoom, while Max width is on.
    pub fn add_full_width_row(
        &self,
        rows: &mut Vec<(&'static str, u8, PaneAction)>,
        target: &PaneTarget,
    ) {
        let zoom = rows
            .iter()
            .position(|row| matches!(row.2, PaneAction::Zoom));
        if let Some(zoom) = zoom.filter(|_| self.settings.terminal.max_columns().is_some()) {
            let label = self.full_width_label(target);
            rows.insert(zoom + 1, (label, 1, PaneAction::ToggleFullWidth));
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
        self.apply_max_columns(&key);
    }

    /// Step Max width, resize every pane to it and save.
    pub fn step_max_columns(&mut self, direction: i16) {
        self.settings.terminal.step_max_columns(direction);
        for key in self.terminals.keys().cloned().collect::<Vec<_>>() {
            self.apply_max_columns(&key);
        }
        self.save();
    }

    fn apply_max_columns(&mut self, key: &(HostId, String)) {
        let most = self.max_columns(key);
        if let Some(term) = self.terminals.get_mut(key) {
            term.max_columns = most;
        }
        self.refresh_terminal(key);
    }

    /// Gives each pane its own size back when an overlay that showed its terminal closes: a
    /// pane that stayed laid out behind the overlay reports no new layout.
    pub fn restore_pane_rects(&mut self) {
        let shown: Vec<_> = self
            .terminals
            .iter_mut()
            .filter(|(_, term)| term.lent || term.pane_rect[2] > 0. && term.rect != term.pane_rect)
            .map(|(key, term)| {
                term.lent = false;
                term.rect = term.pane_rect;
                key.clone()
            })
            .collect();
        for key in shown {
            self.refresh_terminal(&key);
        }
    }
}

/// Settings → Terminal → Reading width.
pub fn settings(s: &Workspace) -> El {
    let value = match s.settings.terminal.max_columns() {
        Some(cols) => format!("{cols} cols"),
        None => "Off".to_owned(),
    };
    let step = |direction| {
        move |s: &mut Workspace, tx: &mut rune::Tx| {
            s.step_max_columns(direction);
            tx.instant();
        }
    };
    section(
        "Reading width",
        [
            card([setting(
                "Max width",
                "Limit columns in wide panes and centre the terminal.",
                stepper("max-columns", value, step(-1), step(1)).label("Max width"),
            )]),
            footnote("One pane can use its full width: switch it in its menu or in Commands."),
        ],
    )
}
