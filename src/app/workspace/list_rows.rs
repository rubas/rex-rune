//! The row the keyboard is on when a list opens or its search changes.
use super::*;

impl Workspace {
    pub fn select_row_id(&mut self, index: usize, id: Option<&str>) {
        if let Some(panel) = self.panel.as_mut() {
            panel.reveal |= index != panel.selected;
            panel.row = id.map(|id| (index, id.to_owned()));
            panel.selected = index;
        }
    }

    /// Resolve the index and stable identity from one list. A host wake between
    /// choosing a row and pressing Enter must never change the destination.
    pub(super) fn choose_initial_row(&mut self, opening: bool) {
        let Some(panel) = &self.panel else { return };
        let entries = self.entries();
        let preferred = match panel.kind {
            PanelKind::Terminals => self.terminal_choice(&entries),
            PanelKind::Picker(true) if opening => entries.iter().position(|e| e.current),
            _ => None,
        };
        let index = preferred
            .or_else(|| entries.iter().position(|e| e.enabled))
            .unwrap_or(0);
        let inspector = self.session_inspector_open();
        let panel = self.panel.as_mut().unwrap();
        panel.reveal |= !opening
            || (inspector && panel.selected != index)
            || matches!(panel.kind, PanelKind::Terminals | PanelKind::Picker(true));
        panel.selected = index;
        panel.row = entries
            .get(index)
            .and_then(|e| e.id.as_deref())
            .map(|id| (index, id.to_owned()));
        panel.error = None;
    }
}
