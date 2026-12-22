//! Dragging a workspace slot by its header onto another swaps the two.
use super::*;
use crate::app::theme::accent;

impl Workspace {
    pub(super) fn slot_draggable(&self, id: SlotId) -> bool {
        let rects = self.slot_rects();
        self.slots.in_workspace() && rects.len() > 1 && rects.iter().any(|(slot, _)| *slot == id)
    }

    /// The slot under the pointer that `from` can swap with.
    pub(super) fn slot_drop(&self, from: SlotId, point: [f32; 2]) -> Option<SlotId> {
        self.slot_rects()
            .into_iter()
            .map(|(id, _)| id)
            .filter(|id| *id != from)
            .find(|&id| {
                self.rearrange
                    .rect(Measure::Slot(id))
                    .is_some_and(|r| contains(r, point))
            })
    }
}

/// Make `header` the handle its slot is dragged by.
pub(in crate::app) fn swap_handle(s: &Workspace, header: El, host: HostId, id: SlotId) -> El {
    let item = Item::Slot(host, id);
    let header = if s.rearrange.dimmed(&item) {
        header.opacity(DIM)
    } else {
        header
    };
    if s.slots.in_workspace() && s.slot_rects().len() > 1 {
        attach(header, item)
    } else {
        header
    }
}

/// Lights the slot that a dragged one would swap with.
pub(in crate::app) fn swap_target(s: &Workspace, id: SlotId, radius: f32) -> Option<El> {
    matches!(s.rearrange.cue, Some(Cue::SwapSlot(target)) if target == id).then(|| {
        el().key(format!("slot-drop-target:{}", id.0))
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .radius(radius)
            .continuous_corners()
            .border(2., rgb(accent()))
            .fill(rgb(accent()).alpha(0.10))
            .inert()
            .motion(STILL)
    })
}
