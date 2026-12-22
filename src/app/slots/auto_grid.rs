//! Auto Grid in a workspace: slots that place themselves, fold when they don't fit, and zoom.
use super::*;
use rex_rune::{
    settings::workspaces::SavedLayout,
    slots::{AUTO_GRID_MIN_CELL, AutoGridCap},
};
use serde_json::json;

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

    /// Take the mode of a saved layout, or of one server's view.
    pub(super) fn set_mode(&mut self, layout: Option<&SavedLayout>) {
        self.mode = layout
            .and_then(SavedLayout::auto_grid_cap)
            .map_or(LayoutMode::Tree, LayoutMode::AutoGrid);
        self.folded.clear();
        self.zoomed = None;
        self.rail_peek = false;
    }

    pub(super) fn auto_grid_layout(&self) -> Option<SavedLayout> {
        let LayoutMode::AutoGrid(cap) = self.mode else {
            return None;
        };
        Some(SavedLayout::AutoGrid {
            cap: cap.as_u8(),
            slots: self
                .leaves
                .iter()
                .map(|slot| slot.saved.clone().unwrap_or_default())
                .collect(),
        })
    }

    pub(super) fn remove_auto_grid(&mut self, id: SlotId) -> bool {
        if self.leaves.len() <= 1 {
            return false;
        }
        let before = self.leaves.len();
        self.leaves.retain(|s| s.id != id);
        if self.leaves.len() == before {
            return false;
        }
        self.folded.retain(|&f| f != id);
        if self.zoomed == Some(id) || self.leaves.len() <= 1 {
            self.zoomed = None;
        }
        if self.focused == id {
            self.focused = self.leaves[0].id;
        }
        true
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

    /// Where the grid's slots show: the zoomed one alone, or those that fit.
    pub(super) fn auto_grid_slot_rects(&self, cap: AutoGridCap) -> Vec<(SlotId, Rect)> {
        let (rects, _) = self.auto_grid_base_rects(cap);
        match self.slots.zoomed {
            Some(zoomed) if rects.len() > 1 && rects.iter().any(|(id, _)| *id == zoomed) => {
                vec![(zoomed, self.slot_bounds())]
            }
            _ => rects,
        }
    }

    /// Fold the slots that don't fit, and end the zoom of one that is folded or alone.
    pub(super) fn fold_auto_grid(&mut self) {
        let Some(cap) = self.slots.auto_grid_cap() else {
            self.slots.zoomed = None;
            self.slots.folded = Vec::new();
            return;
        };
        let (rects, folded) = self.auto_grid_base_rects(cap);
        if self
            .slots
            .zoomed
            .is_some_and(|z| rects.len() <= 1 || !rects.iter().any(|(id, _)| *id == z))
        {
            self.slots.zoomed = None;
        }
        self.slots.folded = folded;
    }

    /// After a layout: focus a slot that shows if the focused one folded, and tell the hosts
    /// which slots show.
    pub(super) fn show_auto_grid(&mut self) {
        if !self.slots.is_auto_grid() {
            return;
        }
        let mut refocused = false;
        if self.slots.is_folded(self.slots.focused)
            && let Some((first_visible, _)) = self.slot_rects().into_iter().next()
        {
            self.slots.focused = first_visible;
            if let Some(slot) = self.slots.get(first_visible).cloned() {
                self.area = slot.area;
                if let Some(host) = self.host_index(slot.host) {
                    self.active = host;
                    if let Some(session) = slot.session {
                        self.hosts[host].model.selected = Some(session);
                        self.hosts[host].model.foreground_window = slot.window;
                    }
                }
            }
            self.clear_focus_history_walk();
            refocused = true;
        }
        self.send_slot_visibility();
        if refocused {
            self.claim_visible();
        }
    }

    pub(super) fn add_auto_grid_slot(
        &mut self,
        direction: Direction,
        beside: SlotId,
    ) -> Option<SlotId> {
        if !self.slots.can_split() {
            return None;
        }
        let id = self.slots.next_id();
        let slot = ViewportSlot::vacant(id, self.hosts[self.active].id);
        let pos = self
            .slots
            .leaves
            .iter()
            .position(|s| s.id == beside)
            .map_or(self.slots.leaves.len(), |idx| match direction {
                Direction::Left | Direction::Up => idx,
                Direction::Right | Direction::Down => idx + 1,
            });
        self.slots.leaves.insert(pos, slot);
        if let LayoutMode::AutoGrid(cap) = &mut self.slots.mode
            && self.slots.leaves.len() > cap.count()
        {
            *cap = AutoGridCap::for_count(self.slots.leaves.len());
        }
        self.slots.zoomed = None;
        Some(id)
    }

    /// The toolbar's workspace menu over a grid.
    pub(super) fn auto_grid_menu(&self) -> Vec<Entry> {
        let row = |label: &str, action: &'static str, args: Value, section: u8| {
            Entry::new(label, "", "", Intent::ClientAction(action, args)).in_section(section)
        };
        let cap_row = |label: &str, cap: AutoGridCap| {
            let mut entry = row(label, GRID_CAP, json!({"cap": cap.as_u8()}), 0);
            entry.current = self.slots.auto_grid_cap() == Some(cap);
            entry
        };
        let mut swap = row("Swap slots", SWAP_SLOTS, Value::Null, 1);
        swap.enabled = self.slots.has_siblings();
        let mut tuck = row("Tuck active slot", TUCK, Value::Null, 1);
        tuck.enabled = !self.slots.is_empty_canvas();
        vec![
            cap_row("Auto-grid: 2 slots", AutoGridCap::Two),
            cap_row("Auto-grid: 4 slots", AutoGridCap::Four),
            cap_row("Auto-grid: 6 slots", AutoGridCap::Six),
            swap,
            tuck,
            row("Rename workspace…", workspaces::RENAME, Value::Null, 2),
            row("Leave workspace", workspaces::LEAVE, Value::Null, 2),
            row("Delete workspace…", workspaces::DELETE, Value::Null, 3).destructive(),
        ]
    }

    pub(super) fn switch_to_auto_grid(&self) -> Entry {
        let action = Intent::ClientAction(GRID_CAP, json!({"cap": 4}));
        Entry::new("Switch to auto-grid", "", "", action).in_section(1)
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
            let layout = self.server_visit().map(|v| SavedLayout::AutoGrid {
                cap: cap.as_u8(),
                slots: vec![self.saved_slot_of(&v)],
            });
            self.create_workspace(layout, 0, tx);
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
