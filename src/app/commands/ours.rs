//! The rows of the actions in `actions/ours.rs`.
use super::*;
use crate::app::{block_panes, overlay, panel::PaneTarget, slots, tabs};
use rex_rune::{settings::interface::SidebarMode, slots::AutoGridCap};

impl Workspace {
    /// Rows that act on the tab on screen: its mark, where it is listed and when it returns.
    pub(super) fn own_tab_commands(&self, in_session: bool) -> Vec<Command> {
        use Group::Tab as G;
        let id = self.model().window().and_then(|w| w.window_id.as_deref());
        let mut rows = Vec::new();
        if let Some(id) = id {
            let label = if self.tab_highlighted(self.active, id) {
                "Unhighlight tab"
            } else {
                "Highlight tab"
            };
            rows.push(
                Command::action("tab.highlight", G, label, actions::HIGHLIGHT_TAB)
                    .keywords("mark stand out")
                    .blocked_by((!self.lists_by_state()).then_some(tabs::HIGHLIGHT_ELSEWHERE)),
            );
        }
        if let Some(target) = self.active_tab() {
            if self.by_state() {
                rows.push(Command::row(
                    "tab.background",
                    G,
                    self.background_action(&target),
                ));
            }
            if self.multi_server_enabled() {
                rows.push(Command::new(
                    "tab.pin",
                    G,
                    self.pin_label(&target),
                    Intent::Window(target.clone(), tabs::TabAction::Pin),
                ));
                if let Some(visit) = self.current_visit() {
                    rows.push(
                        Command::new(
                            "tab.workspace",
                            G,
                            "Add tab to workspace…",
                            Intent::AddToWorkspaceMenu(visit),
                        )
                        .enabled(in_session),
                    );
                }
            }
            if let Some(label) = self.watch_label(&target) {
                rows.push(
                    Command::new(
                        "tab.watch",
                        G,
                        label,
                        Intent::Window(target.clone(), tabs::TabAction::Watch),
                    )
                    .keywords("watching background aside running hide"),
                );
            }
            let (label, action, reason) = self.snooze_option(&target);
            rows.push(
                Command::new("tab.snooze", G, label, Intent::Window(target, action))
                    .keywords("snooze unsnooze later wake restore ready")
                    .blocked_by(reason),
            );
        }
        rows
    }

    /// Full width for one pane, or back to Max width.
    pub(super) fn full_width_command(&self, target: &PaneTarget) -> Command {
        let action = PaneAction::ToggleFullWidth;
        let on = self.pane_verb_available(target, action);
        Command::new(
            actions::FULL_WIDTH,
            Group::Pane,
            self.full_width_label(target),
            Intent::Pane(target.clone(), action),
        )
        .enabled(on)
        .detail(if on {
            ""
        } else {
            "Set a max width in Settings"
        })
        .keywords("max width columns reading")
        .section(2)
    }

    /// Agents that wait for the person, and a look at one without leaving the tab.
    pub(super) fn agent_commands(&self) -> [Command; 5] {
        use Group::Tab as G;
        [
            Command::action(
                "tab.next_waiting",
                G,
                "Next waiting agent",
                actions::NEXT_WAITING,
            )
            .keywords("needs you question approval permission blocked jump"),
            Command::action(
                "answer_stack.toggle",
                G,
                "Answer stack",
                overlay::ANSWER_STACK_TOGGLE,
            )
            .keywords("needs you waiting overlay modal"),
            Command::action(
                "answer_stack.next",
                G,
                "Next waiting card",
                overlay::ANSWER_STACK_NEXT,
            )
            .enabled(self.is_answer_stack_open())
            .keywords("skip answer stack"),
            Command::action(
                "answer_stack.prev",
                G,
                "Previous waiting card",
                overlay::ANSWER_STACK_PREV,
            )
            .enabled(self.is_answer_stack_open())
            .keywords("answer stack"),
            Command::action(
                "quick_preview.toggle",
                G,
                "Quick preview",
                overlay::QUICK_PREVIEW_TOGGLE,
            )
            .keywords("peek modal overlay terminal"),
        ]
    }

    /// The kinds of pane the server on screen can open beside a terminal.
    pub(super) fn open_commands(&self) -> Vec<Command> {
        let model = self.model();
        let ready = model.connected && model.selected.is_some();
        let kinds = model.kinds.iter().filter(|k| ready && k.opens);
        let row = |kind: &rex_rune::connection::blocks::kinds::Kind| {
            let id = format!("pane.open.{}", kind.flavor);
            let action = Intent::Command(Run::OpenKind(kind.flavor.clone()));
            let label = block_panes::open_label(kind);
            let mut row = Command::new(id, Group::Pane, label, action).section(2);
            row.keywords = kind.description.to_lowercase().into();
            row
        };
        kinds.map(row).collect()
    }

    pub(super) fn sidebar_mode_command(&self) -> Command {
        use Group::View as G;
        Command::action(
            "view.sidebar_mode",
            G,
            if !self.by_state() && self.settings.interface.sidebar_mode == SidebarMode::Focus {
                "Use minimal sidebar"
            } else {
                "Use focus sidebar"
            },
            actions::SIDEBAR_MODE,
        )
        .keywords("focus minimal rail mode sessions")
    }

    /// Rows for the slots of a workspace: Auto-grid, swapping and tucking away.
    pub(super) fn grid_commands(&self) -> Vec<Command> {
        use Group::View as G;
        let mut rows = vec![
            Command::action("view.workspace.tuck", G, "Tuck active slot", slots::TUCK)
                .enabled(self.slots.in_workspace() && !self.slots.is_empty_canvas())
                .keywords("hide ready collapse"),
        ];
        for dir in ["left", "right", "up", "down"] {
            rows.push(
                Command::new(
                    format!("view.workspace.swap.{dir}"),
                    G,
                    format!("Swap slot {dir}"),
                    Intent::ClientAction(slots::SWAP_DIRECTION, json!({"direction": dir})),
                )
                .enabled(self.slots.in_workspace() && self.slot_rects().len() > 1),
            );
        }
        for cap in AutoGridCap::ALL {
            let n = cap.as_u8();
            rows.push(
                Command::new(
                    format!("view.workspace.grid_cap.{n}"),
                    G,
                    format!("Auto-grid: {n} {}", if n == 1 { "slot" } else { "slots" }),
                    Intent::ClientAction(slots::GRID_CAP, json!({"cap": n})),
                )
                .detail(if self.slots.auto_grid_cap() == Some(cap) {
                    "Current"
                } else {
                    ""
                })
                .keywords("auto grid layout"),
            );
        }
        rows
    }
}
