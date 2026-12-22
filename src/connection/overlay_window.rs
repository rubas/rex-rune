//! Tabs streamed above the others, for Answer Stack and Quick Preview, that leave the selection
//! and the workspace slots alone.
use super::*;

/// The tabs that an overlay streams from one host.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlayWindows {
    /// The one on screen.
    pub shown: Option<VisibleWindow>,
    /// The one Answer Stack goes to next. It streams already, so it is drawn at once.
    pub next: Option<VisibleWindow>,
}

impl OverlayWindows {
    fn all(&self) -> impl Iterator<Item = &VisibleWindow> {
        self.shown.iter().chain(&self.next)
    }

    /// A closed session streams no more.
    pub(super) fn forget(&mut self, session: &str) {
        for window in [&mut self.shown, &mut self.next] {
            window.take_if(|window| window.session == session);
        }
    }
}

impl HostModel {
    /// Every window on screen: the slots' or the selected one ([`Self::slot_targets`]), then
    /// the overlay's.
    pub(super) fn visible_targets(&self) -> Vec<(&str, &session::Window)> {
        let mut targets = self.slot_targets();
        targets.extend(self.targets(self.overlay_windows.shown.iter()));
        targets
    }

    /// Every window that streams: those on screen, and the overlay's next.
    pub(super) fn streamed_targets(&self) -> Vec<(&str, &session::Window)> {
        let mut targets = self.visible_targets();
        targets.extend(self.targets(self.overlay_windows.next.iter()));
        targets
    }

    fn targets<'a>(
        &'a self,
        windows: impl Iterator<Item = &'a VisibleWindow>,
    ) -> impl Iterator<Item = (&'a str, &'a session::Window)> {
        windows.filter_map(|target| {
            let window = self.window_in(&target.session, target.window.as_deref())?;
            Some((target.session.as_str(), window))
        })
    }

    /// Whether `window` is an overlay's. The overlay can show any pane of it, also one that a zoom
    /// or a minimized layer hides in the tab: the pane that waits.
    pub(super) fn overlay_streams(&self, session: &str, window: &session::Window) -> bool {
        let mut all = self.overlay_windows.all();
        all.any(|o| o.session == session && o.window == window.window_id)
    }

    /// The panes of the overlay's windows.
    fn overlay_panes(&self) -> HashSet<String> {
        panes(self.targets(self.overlay_windows.all()))
    }

    pub(super) fn shown_windows(&self) -> impl Iterator<Item = &VisibleWindow> {
        self.visible_windows
            .iter()
            .chain(self.overlay_windows.all())
    }

    /// Whether `session` is on screen as the selection, without workspace slots.
    pub(super) fn shows_selection(&self, session: &str) -> bool {
        self.visible && self.visible_windows.is_empty() && self.selected.as_deref() == Some(session)
    }
}

fn panes<'a>(targets: impl Iterator<Item = (&'a str, &'a session::Window)>) -> HashSet<String> {
    targets
        .flat_map(|(_, window)| &window.layers)
        .flat_map(|layer| &layer.blocks)
        .filter_map(|block| block.block_id.clone())
        .collect()
}

/// [`next_slot_attach`], then the overlay's sessions.
pub(super) fn next_attach(m: &HostModel, state: &ControlState) -> Option<String> {
    next_slot_attach(m, state).or_else(|| {
        let mut sessions = m.overlay_windows.all().map(|window| &window.session);
        let wanted = |id: &&String| {
            !state.attached.contains(*id)
                && !state.slot_attach_failed.contains(*id)
                && m.sessions.iter().any(|s| s.session_id == **id)
        };
        sessions.find(wanted).cloned()
    })
}

/// Streams `windows`, and stops what streamed only for the overlay and has left it. A pane whose
/// tab he opened himself goes on, as it does without an overlay.
pub(super) fn apply_overlay_windows(
    windows: OverlayWindows,
    endpoint: &str,
    shared: &Shared,
    sender: &flume::Sender<HostCommand>,
    workers: &mut HashMap<String, PaneWorker>,
    state: &mut ControlState,
) {
    let mut left = HashSet::new();
    shared.update(|m| {
        left = m.overlay_panes();
        let his = workers.keys().filter(|id| !left.contains(*id)).cloned();
        state.opened.extend(his);
        for (_, tab) in m.slot_targets() {
            let on_screen = |id: &String| {
                let mut layers = tab.layers.iter();
                layers.any(|layer| crate::layout::block_visible(tab, layer, id))
            };
            state
                .opened
                .extend(panes([("", tab)].into_iter()).into_iter().filter(on_screen));
        }
        m.overlay_windows = windows;
        let now = m.overlay_panes();
        left.retain(|id| !now.contains(id) && !state.opened.contains(id));
        state.opened.retain(|id| now.contains(id));
    });
    let stay = workers.keys().filter(|id| !left.contains(*id));
    let stay = stay.cloned().collect();
    retain_visible_workers(shared, workers, &stay);
    {
        let m = shared.model.lock().expect("host model");
        let shown = |id: &String| m.shown_windows().any(|w| w.session == *id);
        state.slot_attach_failed.retain(shown);
        state.prune(&m);
    }
    reconcile(endpoint, shared, sender, workers, state, false);
}
