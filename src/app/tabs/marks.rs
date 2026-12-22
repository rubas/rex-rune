//! Mutes and highlights: the marks this client keeps on tabs, on any host.
use super::*;
use rex_rune::settings::MarkedTab;

/// Muted and highlighted tabs are remembered until they close; a server that is never visited
/// again can't grow either list without end.
pub const MARKED_LIMIT: usize = 256;

/// Why a tab can't be highlighted: only the list by state shows it.
pub const HIGHLIGHT_ELSEWHERE: &str = "Only with tabs by state";

/// Whether `marks` holds `window` on the host at `endpoint`.
pub fn marked(marks: &[MarkedTab], endpoint: &str, window: &str) -> bool {
    marks
        .iter()
        .any(|m| m.window == window && m.endpoint == endpoint)
}

/// Add `target` to `marks` or take it out, keeping each host's newest [`MARKED_LIMIT`].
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
        .saturating_sub(MARKED_LIMIT);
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
}
