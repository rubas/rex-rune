//! Our actions: `Spec` asks an [`Action`] what it asks its own handlers.
use super::*;
use crate::app::{overlay, slots, tabs};
use rex_rune::slots::AutoGridCap;

/// Highlights the tab on screen in the list by state, or stops.
pub const HIGHLIGHT_TAB: &str = "client.tab.highlight";
/// Goes to the next terminal whose agent waits for the person, across connected hosts.
pub const NEXT_WAITING: &str = "client.tab.next_waiting";
/// Goes to a row the list by state numbers; its keys do nothing elsewhere.
pub const GOTO_TERMINAL: &str = "client.terminal.goto";
/// Switches the focused pane between Max width and its full width.
pub const FULL_WIDTH: &str = "pane.full_width";
pub const SIDEBAR_MODE: &str = "client.sidebar.mode";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    SidebarMode,
    SlotSwapDirection,
    SlotTuck,
    SlotGridCap,
    NextWaiting,
    AnswerStackToggle,
    AnswerStackNext,
    AnswerStackPrev,
    AnswerStackJump,
    QuickPreviewToggle,
    Projects,
    VoiceNote,
    VoiceTask,
    GotoTerminal,
    HighlightTab,
    FullWidth,
}
use Action::*;

impl Action {
    pub(super) fn remote(self) -> Remote {
        Remote::Never(match self {
            VoiceNote | VoiceTask => "Only the person at this computer can record a voice note.",
            SlotSwapDirection | SlotTuck | SlotGridCap => {
                "Only the person at this computer can rearrange workspace splits."
            }
            HighlightTab => "Only the person at this computer highlights tabs.",
            FullWidth => "Only the person at this computer can change a pane's reading width.",
            Projects => "Only the person at this computer can open dialogs and popups.",
            SidebarMode => {
                "Only the person at this computer can change saved interface preferences."
            }
            NextWaiting | GotoTerminal => "Use rex do session.select on the target host instead.",
            AnswerStackToggle | AnswerStackNext | AnswerStackPrev | AnswerStackJump
            | QuickPreviewToggle => {
                "Only the person at this computer can open or navigate overlays."
            }
        })
    }

    pub(super) fn requires_person(self) -> bool {
        !matches!(
            self,
            SidebarMode | NextWaiting | GotoTerminal | HighlightTab
        )
    }

    pub(super) fn is_experimental(self) -> bool {
        matches!(self, SlotSwapDirection | SlotTuck | SlotGridCap)
    }

    pub(super) fn global(self) -> bool {
        self == AnswerStackToggle
    }

    pub(super) fn repeats(self) -> bool {
        matches!(
            self,
            NextWaiting
                | AnswerStackToggle
                | AnswerStackNext
                | AnswerStackPrev
                | AnswerStackJump
                | QuickPreviewToggle
        )
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            SidebarMode => "Switch sidebar mode",
            NextWaiting => "Next waiting agent",
            AnswerStackToggle => "Answer stack",
            AnswerStackNext => "Next waiting card",
            AnswerStackPrev => "Previous waiting card",
            AnswerStackJump => "Jump to waiting card",
            QuickPreviewToggle => "Quick preview",
            Projects => "Open project",
            VoiceTask => crate::app::voice_task::NAME,
            VoiceNote => "Record or send a voice note",
            GotoTerminal => "Go to terminal",
            SlotSwapDirection => "Swap slot",
            SlotTuck => "Tuck active slot",
            SlotGridCap => "Set auto-grid capacity",
            HighlightTab => "Highlight or unhighlight tab",
            FullWidth => "Toggle full width",
        }
    }

    pub(super) fn category(self) -> &'static str {
        match self {
            SidebarMode | SlotSwapDirection | SlotTuck | SlotGridCap => "Interface",
            NextWaiting | AnswerStackToggle | AnswerStackNext | AnswerStackPrev
            | AnswerStackJump | QuickPreviewToggle | Projects | GotoTerminal => "Navigate",
            HighlightTab | VoiceTask => "Create and close",
            FullWidth => "Panes",
            VoiceNote => "Text and view",
        }
    }

    pub(super) fn schema(self) -> Option<Value> {
        let (key, schema) = match self {
            SlotSwapDirection => (
                "direction",
                json!({"type":"string","enum":["left","right","up","down"]}),
            ),
            SlotGridCap => ("cap", json!({"type":"integer","enum":[1, 2, 4, 6]})),
            GotoTerminal => ("index", json!({"type":"integer","minimum":1})),
            AnswerStackJump => ("index", json!({"type":"integer","minimum":1,"maximum":3})),
            _ => return None,
        };
        Some(
            json!({"type":"object","properties":{key:schema},"required":[key],"additionalProperties":false}),
        )
    }

    pub(super) fn accepts(self, args: &Value) -> bool {
        let valid = match self {
            SlotSwapDirection => matches!(
                args["direction"].as_str(),
                Some("left" | "right" | "up" | "down")
            ),
            SlotGridCap => grid_cap(args).is_some(),
            GotoTerminal => index(args).is_some_and(|n| n > 0),
            AnswerStackJump => index(args).is_some_and(|n| (1..=3).contains(&n)),
            _ => return args.is_null() || args.as_object().is_some_and(|o| o.is_empty()),
        };
        valid && args.as_object().is_some_and(|o| o.len() == 1)
    }

    pub(super) fn run(self, s: &mut Workspace, args: &Value, tx: &mut Tx) {
        match self {
            SidebarMode => s.toggle_sidebar_mode(),
            SlotSwapDirection => s.swap_slot_direction(args, tx),
            SlotTuck => s.tuck_focused_slot(tx),
            SlotGridCap => {
                if let Some(cap) = grid_cap(args) {
                    s.set_auto_grid_cap(cap, tx);
                }
            }
            NextWaiting => s.next_waiting(tx),
            AnswerStackToggle => s.toggle_answer_stack(tx),
            AnswerStackNext => s.answer_stack_step(1, tx),
            AnswerStackPrev => s.answer_stack_step(-1, tx),
            AnswerStackJump => {
                if let Some(number) = index(args) {
                    s.answer_stack_jump(number, tx);
                }
            }
            QuickPreviewToggle => s.toggle_quick_preview(tx),
            Projects => s.open_projects(),
            VoiceNote => s.toggle_voice_note(tx),
            VoiceTask => s.toggle_voice_task(),
            GotoTerminal => {
                if let Some(number) = index(args) {
                    s.goto_terminal(number, tx);
                }
            }
            FullWidth => {
                if let Some(key) = s.focused_key() {
                    s.toggle_full_width(key);
                    tx.instant();
                }
            }
            HighlightTab if !s.lists_by_state() => s.inform(tabs::HIGHLIGHT_ELSEWHERE),
            HighlightTab => {
                if let Some(target) = s.active_tab() {
                    let on = !s.tab_highlighted(target.host, &target.window);
                    s.set_tab_highlighted(&target, on);
                }
            }
        }
    }
}

fn index(args: &Value) -> Option<usize> {
    args["index"].as_u64().and_then(|n| usize::try_from(n).ok())
}

fn grid_cap(args: &Value) -> Option<AutoGridCap> {
    let cap = args["cap"].as_u64()?;
    AutoGridCap::from_u8(u8::try_from(cap).ok()?)
}

/// The title of a binding whose arguments say more than its action's title.
pub(super) fn binding_title(binding: &rexrs::api::client::Binding, args: &Value) -> Option<String> {
    Some(match binding.action.as_str() {
        slots::SWAP_DIRECTION => format!(
            "Swap slot {}",
            args["direction"]
                .as_str()
                .unwrap_or_default()
                .replace('_', " ")
        ),
        slots::GRID_CAP => {
            let cap = args["cap"].as_u64().unwrap_or(4);
            format!(
                "Auto-grid: {cap} {}",
                if cap == 1 { "slot" } else { "slots" }
            )
        }
        GOTO_TERMINAL => format!("Go to terminal {}", args["index"]),
        overlay::ANSWER_STACK_JUMP => format!("Jump to waiting card {}", args["index"]),
        _ => return None,
    })
}

pub fn is_overlay_action(name: &str, answer_stack: bool) -> bool {
    matches!(
        name,
        overlay::QUICK_PREVIEW_TOGGLE | "pane.copy" | "pane.paste"
    ) || (answer_stack
        && matches!(
            name,
            overlay::ANSWER_STACK_NEXT
                | overlay::ANSWER_STACK_PREV
                | overlay::ANSWER_STACK_JUMP
                | super::super::voice_note::ACTION
        ))
}
