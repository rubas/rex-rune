//! Move to Background and Move back.
use super::*;
use crate::app::{
    terminal_list::List,
    terminals::{BACKGROUND, in_background},
};
use rex_rune::connection::HostModel;

impl List {
    /// Remember the session in front on a host as where Move back takes a background tab.
    pub fn note_front_session(&mut self, endpoint: &str, model: &HostModel) {
        if let Some(selected) = &model.selected
            && model.sessions.iter().any(|s| s.session_id == *selected)
            && !in_background(model, selected)
        {
            self.last_sessions
                .insert(endpoint.to_owned(), selected.clone());
        }
    }
}

impl Workspace {
    pub fn background_action(&self, target: &TabTarget) -> Entry {
        let model = &self.hosts[target.host].model;
        let (label, action) = if in_background(model, &target.session) {
            ("Move back", TabAction::MoveBack)
        } else {
            ("Move to Background", TabAction::ToBackground)
        };
        let mut entry = Entry::new(label, "", "", Intent::Window(target.clone(), action));
        entry.enabled = model.connected
            && model
                .protocol
                .api_revision_at_least(TRANSFER_WINDOW_MIN_API_REVISION)
            && (action != TabAction::MoveBack || self.return_session(target.host).is_some());
        entry
    }

    /// Where Move back takes a tab of the background session: the session last selected on its
    /// host, else its first session that isn't a background one.
    pub fn return_session(&self, host: usize) -> Option<&str> {
        let model = &self.hosts[host].model;
        let usable = |id: &str| {
            model
                .sessions
                .iter()
                .any(|s| s.session_id == id && s.label != BACKGROUND)
        };
        self.terminal_list
            .last_sessions
            .get(&self.settings.hosts[host].endpoint)
            .map(String::as_str)
            .filter(|id| usable(id))
            .or_else(|| {
                model
                    .sessions
                    .iter()
                    .find(|s| s.label != BACKGROUND)
                    .map(|s| s.session_id.as_str())
            })
    }

    /// Move to Background and Move back send the transfer a drop onto another session sends.
    /// The host's worker picks the background session, or makes one for the tab.
    /// A terminal on screen that moves leaves the screen to the row after it, as its close
    /// would, before its host moves it: in By state its old place is gone, and the
    /// destination's layout can arrive after the source's.
    pub fn background_transfer(&mut self, target: &TabTarget, action: TabAction, tx: &mut Tx) {
        let epoch = self.hosts[target.host].model.connection_epoch;
        let command = if action == TabAction::MoveBack {
            let Some(to) = self.return_session(target.host) else {
                return;
            };
            HostCommand::LayoutDrop {
                epoch,
                operation: LayoutDrop::TransferWindow(session::TransferWindow::new(
                    &target.session,
                    &target.window,
                    to,
                )),
            }
        } else {
            HostCommand::TransferToLabelledSession {
                epoch,
                session: target.session.clone(),
                window: target.window.clone(),
                label: BACKGROUND.into(),
            }
        };
        self.terminal_list.moving_tabs.insert(
            (self.hosts[target.host].id, target.window.clone()),
            target.session.clone(),
        );
        let row = crate::app::terminal_list::Row {
            host: self.hosts[target.host].id,
            session: target.session.clone(),
            window: target.window.clone(),
        };
        // Only the terminal on screen hands the screen on; another workspace slot's stays.
        if self.row_on_screen().as_ref() == Some(&row)
            && let Some(next) = self.row_after(&row)
            && let Some(index) = self.host_index(next.host)
        {
            self.select_window(index, next.session, next.window, tx);
        }
        self.send(target.host, command);
    }
}
