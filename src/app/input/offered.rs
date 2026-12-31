//! Which bindings count on the view that is open.
use super::*;
use crate::app::{overlay, slots, voice_note, voice_task};
use rex_rune::keymap::Resolved;
use rexrs::api::client::Binding;

pub(super) struct Offered {
    listing: bool,
    multi_server: bool,
    in_workspace: bool,
    pub(super) answer_stack: bool,
    pastes: bool,
    voice_note: bool,
    voice_task: bool,
    composes: bool,
}

impl Offered {
    pub(super) fn of(s: &Workspace, text_focused: bool) -> Self {
        Self {
            listing: s.lists_by_state(),
            multi_server: s.multi_server_enabled(),
            in_workspace: s.slots.in_workspace(),
            answer_stack: s.panel.is_none() && s.is_answer_stack_open(),
            pastes: s.answer_stack_lets_type(text_focused),
            voice_note: s.chooses_project() || s.records() || s.voice.recording(),
            voice_task: s.panel.is_none() || s.composes_task(),
            composes: s.composes_task(),
        }
    }

    /// Whether an action counts over the panel or the preview that is open. What he records ends
    /// from anywhere, and a new task starts from anywhere but a dialog. Answer Stack would replace
    /// the task that he writes.
    pub(super) fn in_panel(&self, spec: &actions::Spec) -> bool {
        match spec.name {
            voice_note::ACTION => self.voice_note,
            voice_task::ACTION => self.voice_task,
            overlay::ANSWER_STACK_TOGGLE => !self.composes,
            _ => spec.global(),
        }
    }

    pub(super) fn includes(&self, binding: &Binding, local: &Resolved) -> bool {
        match binding.action.as_str() {
            // A host may bind client actions, but must never choose a microphone shortcut.
            voice_note::ACTION | voice_task::ACTION => {
                if !local.bindings.iter().any(|row| {
                    row.binding.action == binding.action
                        && row.binding.keys == binding.keys
                        && row.binding.mode == binding.mode
                }) {
                    return false;
                }
            }
            // Only the list by state numbers rows; elsewhere its keys stay the terminal's.
            actions::GOTO_TERMINAL if !self.listing => return false,
            overlay::ANSWER_STACK_NEXT
            | overlay::ANSWER_STACK_PREV
            | overlay::ANSWER_STACK_JUMP
                if !self.answer_stack =>
            {
                return false;
            }
            // One that comes too early is neither the reply's nor a pane's.
            "pane.paste" if !self.pastes => return false,
            _ => {}
        }
        let builtin = binding.source.is_none() || binding.source.as_deref() == Some("linux");
        let slots_only = matches!(binding.action.as_str(), slots::TUCK | slots::SWAP_DIRECTION);
        !builtin
            || !actions::find(&binding.action).is_some_and(|spec| spec.is_experimental())
            || self.multi_server && (self.in_workspace || !slots_only)
    }
}
