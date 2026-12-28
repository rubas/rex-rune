//! What selecting text with the pointer copies, when Settings → Terminal says so: the
//! clipboard (Copy on selection) and the desktop's primary selection, which a middle-click
//! pastes.
//!
//! A selection's text is made by the pane's worker and arrives with a frame, so the copy
//! happens when that frame does, once. Nothing here is input to a program or a request to a
//! server: selecting and copying never claim a pane, and only the paste is sent, as any
//! paste is.
use super::platform::selection;
use super::workspace::{HostId, Workspace};
use rex_rune::connection::Command;
use rune::Tx;

impl Workspace {
    /// Whether selecting sets the primary selection and a middle-click pastes it: the
    /// setting, on a desktop that has one.
    pub fn primary_selection(&self) -> bool {
        selection::AVAILABLE && self.settings.terminal.primary_selection
    }

    /// Whether Shift+middle-click pastes the primary selection over a program that tracks the
    /// mouse, which otherwise gets nothing from it.
    pub fn shift_middle_click_paste(&self) -> bool {
        self.primary_selection() && self.settings.terminal.shift_middle_click_paste
    }

    /// A pane's worker has a new frame. With it may come the text of a selection the
    /// pointer just finished.
    pub fn terminal_woke(&mut self, key: &(HostId, String), tx: &mut Tx) {
        self.refresh_terminal(key);
        self.reconcile_clipboard_read(tx);
        self.deliver_copy_yank(key, tx);
        self.copy_selected(key, tx);
        self.handle_clipboard_read(key, tx);
    }

    fn deliver_copy_yank(&mut self, key: &(HostId, String), tx: &mut Tx) {
        let Some(yank) = self
            .terminals
            .get_mut(key)
            .and_then(|term| term.take_copy_yank())
        else {
            return;
        };
        let overlay_host =
            self.panel.is_none() && self.overlay_target().is_some_and(|t| t.host == key.0);
        if (!overlay_host && key.0 != self.hosts[self.active].id) || yank.text.is_empty() {
            return;
        }
        if self.primary_selection() {
            self.set_primary(yank.text.clone());
        }
        tx.copy(yank.text);
    }

    fn copy_selected(&mut self, key: &(HostId, String), tx: &mut Tx) {
        let Some(text) = self
            .terminals
            .get_mut(key)
            .and_then(|term| term.take_selected_text())
        else {
            return;
        };
        let overlay_host =
            self.panel.is_none() && self.overlay_target().is_some_and(|t| t.host == key.0);
        if !self.window_focused
            || self.panel.is_some()
            || (!overlay_host && key.0 != self.hosts[self.active].id)
        {
            return;
        }
        if self.primary_selection() {
            self.set_primary(text.clone());
        }
        if self.settings.terminal.copy_on_selection {
            tx.copy(text);
        }
    }

    /// A middle-click on `block` that goes to no program: paste the primary selection there,
    /// if the setting is on. A program that tracks the mouse is pasted into only when
    /// `over_tracking`. The read answers later and reaches the pane only if it is still a
    /// pane of the session on screen and no dialog has opened since.
    pub fn paste_primary(&mut self, block: &str, over_tracking: bool) {
        if !self.primary_selection() || self.in_copy_mode() || self.input_waits_for_pane() {
            return;
        }
        let asked = self.term_key(block);
        let shift_pastes = over_tracking && self.shift_middle_click_paste();
        let Some(term) = self
            .terminals
            .get(&asked)
            .filter(|t| t.status().live && (shift_pastes || !t.tracking()))
        else {
            return;
        };
        let original = std::sync::Arc::downgrade(&term.connection.model);
        let session = self.model().selected.clone();
        let in_overlay = self.overlay_focused_block().as_ref() == Some(&asked);
        let host = asked.0;
        let epoch = move |s: &Workspace| {
            s.host_index(host)
                .map(|host| s.hosts[host].model.connection_epoch)
        };
        let asked_epoch = epoch(self);
        let arrived = move |s: &mut Workspace, text: Result<String, String>| {
            let text = match text {
                Ok(text) => text,
                Err(error) => return s.primary_unavailable(error),
            };
            // Answer Stack and Quick Preview show a pane of any host and session.
            let on_screen = if in_overlay {
                s.overlay_focused_block().as_ref() == Some(&asked)
            } else {
                s.hosts[s.active].id == asked.0
                    && s.model().selected == session
                    && s.target(&asked.1).is_some_and(|t| s.target_exists(&t))
            };
            let still = on_screen
                && epoch(s) == asked_epoch
                && s.terminals.get(&asked).is_some_and(|term| {
                    original.ptr_eq(&std::sync::Arc::downgrade(&term.connection.model))
                        && term.status().live
                });
            if !still
                || !s.window_focused
                || s.panel.is_some()
                || s.in_copy_mode()
                || s.awaiting_pane()
                || !s.primary_selection()
                || text.is_empty()
            {
                return;
            }
            let shift_pastes = over_tracking && s.shift_middle_click_paste();
            if let Some(term) = s.terminals.get_mut(&asked)
                && term.status().live
                && (shift_pastes || !term.tracking())
                && term.try_send(Command::Paste(text))
            {
                s.typed_into_terminal();
            }
        };
        #[cfg(test)]
        arrived(self, Ok(memory::get()));
        #[cfg(not(test))]
        {
            let handle = self.handle.clone();
            selection::read(move |text| handle.update(move |s, _| arrived(s, text)));
        }
    }

    fn set_primary(&mut self, text: String) {
        #[cfg(test)]
        memory::set(text);
        #[cfg(not(test))]
        {
            let handle = self.handle.clone();
            selection::write(text, move |error| {
                handle.update(move |s, _| s.primary_unavailable(error))
            });
        }
    }

    /// Say once per launch that this desktop has no primary selection to use.
    fn primary_unavailable(&mut self, error: String) {
        use std::sync::atomic::{AtomicBool, Ordering};
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            self.notify(format!(
                "The primary selection isn't available on this desktop: {error}"
            ));
        }
    }
}

/// The primary selection of a headless test: one per test thread.
#[cfg(test)]
pub mod memory {
    use std::cell::RefCell;
    thread_local! {
        static PRIMARY: RefCell<String> = const { RefCell::new(String::new()) };
    }
    pub fn get() -> String {
        PRIMARY.with_borrow(Clone::clone)
    }
    pub fn set(text: String) {
        PRIMARY.set(text);
    }
}
