//! Which bindings count on the view that is open.
use super::*;
use crate::app::{overlay, slots, voice_note};
use rex_rune::keymap::Resolved;
use rexrs::api::client::Binding;

pub(super) struct Offered {
    listing: bool,
    multi_server: bool,
    in_workspace: bool,
    pub(super) answer_stack: bool,
}

impl Offered {
    pub(super) fn of(s: &Workspace) -> Self {
        Self {
            listing: s.lists_by_state(),
            multi_server: s.multi_server_enabled(),
            in_workspace: s.slots.in_workspace(),
            answer_stack: s.panel.is_none() && s.is_answer_stack_open(),
        }
    }

    pub(super) fn includes(&self, binding: &Binding, local: &Resolved) -> bool {
        match binding.action.as_str() {
            // A host may bind client actions, but must never choose a microphone shortcut.
            voice_note::ACTION => {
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
            _ => {}
        }
        let builtin = binding.source.is_none() || binding.source.as_deref() == Some("linux");
        let slots_only = matches!(binding.action.as_str(), slots::TUCK | slots::SWAP_DIRECTION);
        !builtin
            || !actions::find(&binding.action).is_some_and(|spec| spec.is_experimental())
            || self.multi_server && (self.in_workspace || !slots_only)
    }
}
