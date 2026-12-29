//! Mutes and highlights: the marks this client keeps on tabs, on any host.
use super::*;
use crate::app::{
    activity::{tab_activity, tab_facts},
    terminals::running,
};
use rex_rune::{connection::activity::Left, settings::MarkedTab};

/// Why a tab can't be highlighted: only the list by state shows it.
pub const HIGHLIGHT_ELSEWHERE: &str = "Only with tabs by state";

/// Whether `marks` holds `window` on the host at `endpoint`.
pub fn marked(marks: &[MarkedTab], endpoint: &str, window: &str) -> bool {
    marks
        .iter()
        .any(|m| m.window == window && m.endpoint == endpoint)
}

/// Add `target` to `marks` or take it out, keeping each host's newest [`MUTED_LIMIT`].
pub fn set_mark(marks: &mut Vec<MarkedTab>, endpoint: &str, target: &TabTarget, on: bool) {
    marks.retain(|m| !(m.endpoint == endpoint && m.window == target.window));
    if !on {
        return;
    }
    marks.push(MarkedTab {
        endpoint: endpoint.to_owned(),
        session: target.session.clone(),
        window: target.window.clone(),
    });
    let mut extra = marks
        .iter()
        .filter(|m| m.endpoint == endpoint)
        .count()
        .saturating_sub(MUTED_LIMIT);
    marks.retain(|m| {
        if extra > 0 && m.endpoint == endpoint {
            extra -= 1;
            false
        } else {
            true
        }
    });
}

/// Forget the marks of host `endpoint`'s tabs that closed, and of hosts that were removed.
/// A tab closed when no loaded layout lists it and its session's layout is loaded, or the
/// connected host no longer lists its session; offline, the host's list says nothing about
/// what ended. A tab that moved to another session keeps its mark there, and one in
/// `moving` keeps it until the destination's layout lists it. Returns whether `marks` changed.
pub fn forget_closed<T>(
    marks: &mut Vec<T>,
    tab: impl Fn(&mut T) -> &mut MarkedTab,
    hosts: &[rex_rune::settings::Host],
    endpoint: &str,
    model: &rex_rune::connection::HostModel,
    moving: impl Fn(&str) -> bool,
) -> bool {
    let mut changed = false;
    marks.retain_mut(|entry| {
        let m = tab(entry);
        if !hosts.iter().any(|h| h.endpoint == m.endpoint) {
            changed = true;
            return false;
        }
        if m.endpoint != endpoint || moving(&m.window) {
            return true;
        }
        let listed = model.views.iter().find_map(|(session, view)| {
            view.windows
                .iter()
                .any(|w| w.window_id.as_ref() == Some(&m.window))
                .then_some(session)
        });
        if let Some(session) = listed {
            if *session != m.session {
                m.session = session.clone();
                changed = true;
            }
            return true;
        }
        let closed = model.views.contains_key(&m.session);
        let ended = model.connected && !model.sessions.iter().any(|s| s.session_id == m.session);
        changed |= closed || ended;
        !closed && !ended
    });
    changed
}

impl Workspace {
    /// Whether this client highlights `window` on host `host` in the list by state.
    pub fn tab_highlighted(&self, host: usize, window: &str) -> bool {
        marked(
            &self.settings.highlighted_tabs,
            &self.settings.hosts[host].endpoint,
            window,
        )
    }

    /// Highlight a tab on this client or stop, and remember it. Returns whether it changed.
    pub fn set_tab_highlighted(&mut self, target: &TabTarget, on: bool) -> bool {
        if self.tab_highlighted(target.host, &target.window) == on {
            return false;
        }
        let endpoint = self.settings.hosts[target.host].endpoint.clone();
        set_mark(&mut self.settings.highlighted_tabs, &endpoint, target, on);
        self.save();
        true
    }

    /// Whether `window` on host `host` waits under Watching while it asks nothing.
    pub fn tab_watched(&self, host: usize, window: &str) -> bool {
        marked(
            &self.settings.watched_tabs,
            &self.settings.hosts[host].endpoint,
            window,
        )
    }

    /// Only a running tab moves to Watching by hand, in By state and Focus. A quiet one can
    /// snooze, and a pin keeps its tab at the top.
    pub(in crate::app) fn watch_label(&self, target: &TabTarget) -> Option<&'static str> {
        if !self.lists_by_state() && !self.focus_rail_active() {
            return None;
        }
        if self.tab_watched(target.host, &target.window) {
            return Some("Move out of Watching");
        }
        let model = &self.hosts[target.host].model;
        let window = self.tab_window(target)?;
        let facts = tab_facts(model, window);
        // Its own group keeps a task that he started by voice.
        if facts.voice && self.by_state() {
            return None;
        }
        let left = facts.rest.and_then(|rest| rest.left);
        let runs = running(&tab_activity(model, window)) || left == Some(Left::Working);
        let pinned = self
            .pin_index(target.host, &target.session, &target.window)
            .is_some();
        (runs && !pinned).then_some("Move to Watching")
    }

    pub fn toggle_tab_watched(&mut self, target: &TabTarget) {
        let on = !self.tab_watched(target.host, &target.window);
        let endpoint = self.settings.hosts[target.host].endpoint.clone();
        set_mark(&mut self.settings.watched_tabs, &endpoint, target, on);
        self.terminal_list.read_here = None;
        self.save();
        self.relist();
    }

    /// Forget the marks and the pins of host `index`'s tabs that closed ([`forget_closed`]).
    pub(super) fn forget_closed_marks(&mut self, index: usize) {
        let id = self.hosts[index].id;
        let model = &self.hosts[index].model;
        // Arrived: another session than the one it left lists it.
        let arrived = |window: &str, from: &str| {
            model.views.iter().any(|(session, v)| {
                session != from
                    && v.windows
                        .iter()
                        .any(|w| w.window_id.as_deref() == Some(window))
            })
        };
        self.terminal_list
            .moving_tabs
            .retain(|(host, window), from| *host != id || !arrived(window, from));
        let moving = |window: &str| {
            self.terminal_list
                .moving_tabs
                .contains_key(&(id, window.to_owned()))
        };
        let hosts = &self.settings.hosts;
        let endpoint = &hosts[index].endpoint;
        let mut changed = forget_closed(
            &mut self.settings.snoozed_tabs,
            |m| &mut m.tab,
            hosts,
            endpoint,
            model,
            moving,
        );
        for marks in [
            &mut self.settings.muted_tabs,
            &mut self.settings.highlighted_tabs,
            &mut self.settings.watched_tabs,
        ] {
            changed |= forget_closed(marks, |m| m, hosts, endpoint, model, moving);
        }
        changed |= self.sync_closed_pins(index);
        if changed {
            self.save();
        }
    }
}
