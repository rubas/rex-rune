//! What this client closed last, and the card that brings it back for a few seconds.
use super::{
    activity, keycaps,
    overlay::look::TABULAR,
    theme::*,
    workspace::{HostId, Workspace},
};
use rex_rune::connection::{HumanClose, blocks};
use rune::{Cursor, El, Tx, row, text};
use serde_json::Value;
use std::time::{Duration, Instant};

/// How long the card stays and Escape brings the close back.
const OFFER: Duration = Duration::from_secs(5);

/// One action's closes that Rex holds for Undo close.
pub(super) struct Closed {
    host: HostId,
    /// Rex keeps the history of closes for one connection.
    epoch: u64,
    kind: HumanClose,
    name: String,
    /// Close other tabs and Close other panes send one close each.
    count: usize,
    at: Instant,
    /// When Rex ends its programs.
    until: Instant,
    /// Typing in a terminal gives Escape back to it.
    escapes: bool,
}

impl Closed {
    fn says(&self) -> String {
        match (self.count, self.kind) {
            (1, _) => format!("Closed {}", self.name),
            (n, HumanClose::Pane) => format!("Closed {n} panes"),
            (n, HumanClose::Tab) => format!("Closed {n} tabs"),
            (n, HumanClose::Session) => format!("Closed {n} sessions"),
        }
    }
}

/// Whole seconds until the card leaves, counted 5 to 1. None once it has left.
pub(super) fn seconds_left(age: Duration) -> Option<u64> {
    let left = OFFER.saturating_sub(age).as_nanos();
    (left > 0).then(|| left.div_ceil(1_000_000_000) as u64)
}

#[derive(Default)]
pub(super) struct Closes {
    /// Oldest first.
    list: Vec<Closed>,
    /// The close and the seconds that the card last showed.
    shown: Option<(Instant, u64)>,
}

impl Closes {
    pub(super) fn len(&self) -> usize {
        self.list.len()
    }

    /// The closes sent since there were `before` came from one action, so one undo takes
    /// them all back.
    pub(super) fn join(&mut self, before: usize) {
        let count = self.list.len().saturating_sub(before);
        if count > 1 {
            self.list.truncate(before + 1);
            self.list[before].count = count;
        }
    }

    pub(super) fn typed(&mut self) {
        for closed in &mut self.list {
            closed.escapes = false;
        }
    }

    #[cfg(test)]
    pub(super) fn age(&mut self, by: Duration) {
        for closed in &mut self.list {
            closed.at -= by;
        }
    }
}

impl Workspace {
    /// Remember a close that Rex holds, by the name it has on screen now. Rex holds one only
    /// for a client that has attached the session, and an empty session leaves nothing to undo.
    pub(super) fn note_close(
        &mut self,
        host: usize,
        kind: HumanClose,
        payload: &Value,
        until: Instant,
    ) {
        let model = &self.hosts[host].model;
        let session = payload["session_id"].as_str().unwrap_or_default();
        let view = model.views.get(session);
        let Some(view) = view.filter(|v| !v.windows.is_empty() && model.attached.contains(session))
        else {
            return;
        };
        let name = match kind {
            HumanClose::Session => Some(self.session_label(host, session)),
            HumanClose::Tab => model
                .window_in(session, payload["window_id"].as_str())
                .map(|w| activity::tab_name(model, w, self.generated_titles())),
            HumanClose::Pane => blocks::all(view)
                .find(|b| b.block_id.as_deref() == payload["block_id"].as_str())
                .map(|b| activity::pane_name(model, b, self.generated_titles())),
        };
        let Some(name) = name else { return };
        let closed = Closed {
            host: self.hosts[host].id,
            epoch: model.connection_epoch,
            kind,
            name,
            count: 1,
            at: Instant::now(),
            until,
            escapes: true,
        };
        self.closes.list.push(closed);
    }

    /// The host of a close that Rex may still hold for this connection.
    fn holding_host(&self, closed: &Closed, now: Instant) -> Option<usize> {
        let index = self.host_index(closed.host)?;
        let model = &self.hosts[index].model;
        (model.connected && model.connection_epoch == closed.epoch && closed.until > now)
            .then_some(index)
    }

    /// The newest close that Rex may still hold, by its place in the list, and its host.
    pub(super) fn last_close(&self, now: Instant) -> Option<(usize, usize)> {
        let mut list = self.closes.list.iter().enumerate().rev();
        list.find_map(|(i, closed)| Some((i, self.holding_host(closed, now)?)))
    }

    /// The close on the card, and the seconds it has left.
    fn offered_close(&self, now: Instant) -> Option<(&Closed, u64)> {
        let closed = &self.closes.list[self.last_close(now)?.0];
        Some((
            closed,
            seconds_left(now.saturating_duration_since(closed.at))?,
        ))
    }

    /// Brings back the newest close and goes to its host, which may not be the one on screen:
    /// the list by state moves on to another host's tab. False if there is none.
    pub(super) fn undo_last_close(&mut self, tx: &mut Tx) -> bool {
        let Some((index, host)) = self.last_close(Instant::now()) else {
            return false;
        };
        let closed = self.closes.list.remove(index);
        if host == self.active {
            self.navigation.cancel();
            // Else the list by state still moves on once a slow host reports the close.
            self.aim_screen(None);
        } else {
            self.activate_host(host, tx);
        }
        for _ in 0..closed.count {
            self.send_undo_close(host);
        }
        true
    }

    pub(super) fn escape_undoes_close(&self, now: Instant) -> bool {
        self.offered_close(now).is_some_and(|(c, _)| c.escapes) && self.escape_is_free()
    }

    /// A popup, a question, a page, copy mode and a key sequence keep their own Escape.
    fn escape_is_free(&self) -> bool {
        self.panel.is_none()
            && self.overlay.is_none()
            && !self.question_card.is_open()
            && !self.page.takes_keys()
            && self.bindings.sequence.depth == 0
            && self.bindings.modes.is_empty()
            && !self.in_copy_mode()
    }

    /// Counts the card down, one wake a second while it shows.
    pub(super) fn poll_closes(&mut self, now: Instant, tx: &mut Tx) -> bool {
        self.closes.list.retain(|c| c.until > now);
        let shown = self.offered_close(now).map(|(c, left)| (c.at, left));
        if let Some((at, left)) = shown {
            let next = at + OFFER - Duration::from_secs(left - 1);
            tx.wake_after(next.saturating_duration_since(now));
        }
        std::mem::replace(&mut self.closes.shown, shown) != shown
    }
}

const HEIGHT: f32 = 40.;
const START: f32 = 12.;
const END: f32 = 8.;
const COUNT: f32 = 20.;
const GAP: f32 = 10.;
const MOST: f32 = 340.;
const BUTTON_PADDING: f32 = 8.;
const BUTTON_GAP: f32 = 6.;
const UNDO: &str = "Undo";

/// The card among the notices, and its size.
pub(super) fn card(s: &Workspace) -> Option<(El, [f32; 2])> {
    let now = Instant::now();
    let (closed, left) = s.offered_close(now)?;
    let measure = |words: &str, font| rune::text::measure(words, &[], font, None).0.ceil();
    let escape = (closed.escapes && s.escape_is_free()).then(|| [vec!["Esc".to_owned()]]);
    let hint = escape
        .as_ref()
        .map_or(0., |keys| BUTTON_GAP + keycaps::width(keys));
    let button = measure(UNDO, medium(12.5)) + 2. * BUTTON_PADDING + hint;
    let says = closed.says();
    let around = START + COUNT + GAP + GAP + button + END;
    let width = (around + measure(&says, ui(12.5)) + 1.).min(MOST);
    let count = row()
        .size(COUNT, COUNT)
        .center()
        .radius(COUNT / 2.)
        .border(1.5, tint(0.22))
        .child(
            text(left.to_string())
                .font(medium(11.))
                .font_features([TABULAR])
                .color(rgb(muted_on_popover())),
        );
    let undo = row()
        .key("undo-close")
        .role("button")
        .label(UNDO)
        .h(24.)
        .px(BUTTON_PADDING)
        .gap(BUTTON_GAP)
        .center_y()
        .radius(6.)
        .continuous_corners()
        .hover(tint(0.08))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press(|s: &mut Workspace, tx: &mut Tx| {
            s.undo_last_close(tx);
        })
        .child(text(UNDO).font(medium(12.5)).color(rgb(chip_ink(accent()))))
        .children(escape.map(|keys| keycaps::keycaps(&keys, false)));
    let card = glass(
        row()
            .key("toast-closed")
            .role("status")
            .label(says.clone())
            .size(width, HEIGHT)
            .pl(START)
            .pr(END)
            .gap(GAP)
            .center_y(),
        12.,
        false,
    )
    .transition(pop_in())
    .preserve_focus_on_press(true)
    .child(count)
    .child(
        text(says)
            .font(ui(12.5))
            .color(rgb(ink()))
            .truncate()
            .grow(1.)
            .shrink()
            .min_w(0.),
    )
    .child(undo);
    Some((card, [width, HEIGHT]))
}
