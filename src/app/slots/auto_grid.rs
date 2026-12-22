//! Auto Grid in a workspace: slots that place themselves, fold when they don't fit, and zoom.
use super::*;
use rex_rune::slots::{AUTO_GRID_MIN_CELL, AutoGridCap};

pub const SWAP_DIRECTION: &str = "client.slot.swap_direction";

pub const TUCK: &str = "client.slot.tuck";

pub const GRID_CAP: &str = "client.slot.grid_cap";

pub const AUTO_COLLAPSE_WIDTH: f32 = 1440.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutMode {
    #[default]
    Tree,
    AutoGrid(AutoGridCap),
}
impl Slots {
    pub fn is_auto_grid(&self) -> bool {
        self.in_workspace() && matches!(self.mode, LayoutMode::AutoGrid(_))
    }

    pub fn auto_grid_cap(&self) -> Option<AutoGridCap> {
        match self.mode {
            LayoutMode::AutoGrid(cap) if self.in_workspace() => Some(cap),
            _ => None,
        }
    }

    pub fn is_folded(&self, id: SlotId) -> bool {
        self.folded.contains(&id)
    }

    pub fn swap_auto_grid(&mut self, a: SlotId, b: SlotId) -> bool {
        if a == b {
            return false;
        }
        let Some(ia) = self.leaves.iter().position(|s| s.id == a) else {
            return false;
        };
        let Some(ib) = self.leaves.iter().position(|s| s.id == b) else {
            return false;
        };
        self.leaves.swap(ia, ib);
        true
    }
}

impl Workspace {
    /// Whether the sidebar rail is auto-collapsed due to narrow Auto-Grid viewport.
    pub fn rail_auto_collapsed(&self) -> bool {
        self.slots.is_auto_grid() && (self.viewport[0] / self.ui_scale()) <= AUTO_COLLAPSE_WIDTH
    }

    pub fn effective_sidebar_open(&self) -> bool {
        if self.rail_auto_collapsed() {
            self.slots.rail_peek
        } else {
            self.sidebar.is_open()
        }
    }

    pub fn toggle_rail_peek(&mut self, tx: &mut Tx) {
        if self.rail_auto_collapsed() {
            self.slots.rail_peek = !self.slots.rail_peek;
            tx.instant();
        }
    }

    pub fn auto_grid_base_rects(&self, cap: AutoGridCap) -> (Vec<(SlotId, Rect)>, Vec<SlotId>) {
        let ids: Vec<SlotId> = self.slots.leaves.iter().map(|s| s.id).collect();
        slots::auto_grid_rects(
            &ids,
            self.slot_bounds(),
            self.slot_gap(),
            cap.count(),
            AUTO_GRID_MIN_CELL,
        )
    }

    pub fn slot_rects_and_folded(&self) -> (Vec<(SlotId, Rect)>, Vec<SlotId>) {
        if let Some(cap) = self.slots.auto_grid_cap() {
            let (rects, folded) = self.auto_grid_base_rects(cap);
            if let Some(zoomed) = self.slots.zoomed
                && rects.len() > 1
                && rects.iter().any(|(id, _)| *id == zoomed)
            {
                return (vec![(zoomed, self.slot_bounds())], folded);
            }
            return (rects, folded);
        }
        (
            self.slots
                .tree
                .rects(self.slot_bounds(), self.slot_gap(), FLOOR),
            Vec::new(),
        )
    }

    /// Trade places between two slots (`a` and `b`), preserving tree or Auto-Grid mode.
    pub fn swap_slot_pair(&mut self, a: SlotId, b: SlotId, tx: &mut Tx) {
        if !self.require_multi_server() || !self.slots.has_siblings() {
            return;
        }
        self.cancel_slot_input();
        let swapped = if self.slots.is_auto_grid() {
            self.slots.swap_auto_grid(a, b)
        } else {
            self.slots.tree.swap_leaves(a, b)
        };
        if swapped {
            self.place_slots();
            self.send_slot_visibility();
            self.commit_canvas();
            tx.instant();
        }
    }

    pub fn swap_slot_direction(&mut self, args: &Value, tx: &mut Tx) {
        if !self.require_multi_server() || !self.slots.in_workspace() {
            return;
        }
        let Some(dir) = args["direction"].as_str().and_then(Direction::parse) else {
            return;
        };
        let rects = self.slot_rects();
        if rects.len() <= 1 {
            return;
        }
        if let Some(target) = slots::neighbour(&rects, self.slots.focused, dir) {
            self.swap_slot_pair(self.slots.focused, target, tx);
        }
    }

    pub fn tuck_focused_slot(&mut self, tx: &mut Tx) {
        if !self.require_multi_server() || !self.slots.in_workspace() {
            return;
        }
        if self.slots.is_empty_canvas() {
            return;
        }
        self.close_workspace_split(self.slots.focused, tx);
    }

    pub fn set_auto_grid_cap(&mut self, cap: AutoGridCap, tx: &mut Tx) {
        if !self.require_multi_server() {
            return;
        }
        if !self.slots.in_workspace() {
            let layout = self.server_visit().map(|v| {
                rex_rune::settings::workspaces::SavedLayout::AutoGrid {
                    cap: cap.as_u8(),
                    slots: vec![self.saved_slot_of(&v)],
                }
            });
            self.create_workspace_layout(layout, 0, tx);
            if self.slots.in_workspace() {
                self.slots.mode = LayoutMode::AutoGrid(cap);
                self.place_slots();
                self.commit_canvas();
            }
            return;
        }
        self.slots.mode = LayoutMode::AutoGrid(cap);
        self.slots.zoomed = None;
        self.settle_workspace(false, tx);
        self.commit_canvas();
        tx.instant();
    }

    pub fn auto_grid_can_zoom(&self) -> bool {
        self.slots
            .auto_grid_cap()
            .is_some_and(|cap| self.auto_grid_base_rects(cap).0.len() > 1)
    }

    /// Whether Zoom acts on slot `id` itself: it fills the grid, or gives it back.
    pub fn slot_can_zoom(&self, id: Option<SlotId>) -> bool {
        id.is_some_and(|id| self.slots.zoomed == Some(id) || self.auto_grid_can_zoom())
    }

    /// Whether Zoom acts on the focused slot rather than on a pane of its tab.
    pub fn zooms_slot(&self) -> bool {
        self.slots.is_auto_grid()
            && !self
                .model()
                .window()
                .is_some_and(rex_rune::layout::any_zoomed)
            && (self.slots.zoomed.is_some() || self.auto_grid_can_zoom())
    }

    pub fn zoom_slot_or_pane(&mut self, tx: &mut Tx) {
        if let Some(cap) = self.slots.auto_grid_cap() {
            let next = if self.slots.zoomed.is_some() {
                None
            } else {
                (self.auto_grid_base_rects(cap).0.len() > 1).then_some(self.slots.focused)
            };
            if self.slots.zoomed.is_some() || next.is_some() {
                self.slots.zoomed = next;
                self.place_slots();
                self.claim_visible();
                tx.instant();
                return;
            }
        }
        if !self.input_waits_for_pane()
            && let Some(block) = self.input_block()
        {
            self.request("session.zoom_block", serde_json::json!({"block_id": block}));
        }
    }
}
