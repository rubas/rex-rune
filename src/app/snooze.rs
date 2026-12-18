//! Keep a quiet tab out of Ready without moving it, muting it or marking it read.
use super::{
    activity::TabActivity,
    panel::{Entry, Intent, PanelKind},
    tabs::{TabAction, TabTarget},
    terminals::{Section, Terminal},
    workspace::Workspace,
};
use rex_rune::{
    connection::activity::{ProgramState, TerminalProgress},
    settings::{MarkedTab, SnoozedTab},
};
use rune::Tx;
use std::{
    borrow::Cow,
    time::{Duration, SystemTime},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Activity,
    Hour,
    Day,
    Week,
}

impl When {
    fn until(self, now: SystemTime) -> Option<SystemTime> {
        let hours = match self {
            Self::Activity => return None,
            Self::Hour => 1,
            Self::Day => 24,
            Self::Week => 7 * 24,
        };
        Some(now + Duration::from_hours(hours))
    }
}

pub fn entries(target: &TabTarget) -> Vec<Entry> {
    [
        ("Until new activity", When::Activity),
        ("For 1 hour", When::Hour),
        ("For 1 day", When::Day),
        ("For 1 week", When::Week),
    ]
    .into_iter()
    .map(|(label, when)| {
        Entry::new(
            label,
            "",
            "",
            Intent::Window(target.clone(), TabAction::Snooze(when)),
        )
    })
    .collect()
}

/// A timer can outlast an ordinary run. A question, failure or bell always comes first.
pub(super) fn urgent(activity: &TabActivity, bell: bool) -> bool {
    bell || matches!(activity.state, ProgramState::Blocked | ProgramState::Error)
        || matches!(activity.progress, Some(TerminalProgress::Error(_)))
}

/// Helpers in a snoozed conversation stay with its root even in Focus, which
/// normally lists every tab independently. An alert on a helper can then wake it.
pub(super) fn snoozed_helpers(host: usize, rows: &[Terminal]) -> Vec<(usize, usize)> {
    if !rows.iter().any(|t| t.wake.is_some()) || !rows.iter().any(|t| t.facts.opener.is_some()) {
        return Vec::new();
    }
    super::terminal_rows::family_roots(rows, |t| (host, t))
        .into_iter()
        .enumerate()
        .filter(|&(i, root)| i != root && rows[root].section == Section::Snoozed)
        .collect()
}

impl Workspace {
    pub(super) fn snooze_label(&self, host: usize, window: &str) -> Option<Cow<'static, str>> {
        let mark = self.snooze(host, window)?;
        let Some(end) = mark.until else {
            return Some("Until new activity".into());
        };
        let mins = end
            .duration_since(SystemTime::now())
            .unwrap_or_default()
            .as_secs()
            .div_ceil(60);
        Some(match mins {
            0 | 1 => "In <1m".into(),
            2..60 => format!("In {mins}m").into(),
            60..1440 => format!("In {}h", mins.div_ceil(60)).into(),
            _ => format!("In {}d", mins.div_ceil(1440)).into(),
        })
    }

    pub(super) fn snooze(&self, host: usize, window: &str) -> Option<&SnoozedTab> {
        self.settings.snoozed_tabs.iter().find(|m| {
            m.tab.window == window && m.tab.endpoint == self.settings.hosts[host].endpoint
        })
    }

    fn snooze_blocked(&self, target: &TabTarget) -> Option<&'static str> {
        if !self.by_state() && !self.focus_rail_active() {
            return Some("Only in By state or Focus");
        }
        if !self
            .hosts
            .get(target.host)
            .is_some_and(|h| h.model.connected)
        {
            return Some("Tab unavailable");
        }
        let rows = self.terminals(target.host, std::time::Instant::now());
        let Some(tab) = rows
            .iter()
            .find(|t| t.session == target.session && t.window == target.window)
        else {
            return Some("Tab unavailable");
        };
        if tab.facts.opener.is_some() {
            return Some("Snooze the parent tab");
        }
        // A finished job can be set aside during the brief Running hold.
        if Section::of(tab, false) != Section::Ready {
            return Some("Only for ready tabs");
        }
        let needs_you = |t: &Terminal| t.section == Section::NeedsYou && t.facts.opener.is_some();
        if rows.iter().any(needs_you)
            && super::terminal_rows::family_roots(&rows, |t| (target.host, t))
                .into_iter()
                .enumerate()
                .any(|(i, root)| needs_you(&rows[i]) && rows[root].window == target.window)
        {
            return Some("A helper needs you");
        }
        None
    }

    pub(super) fn snooze_option(
        &self,
        target: &TabTarget,
    ) -> (&'static str, TabAction, Option<&'static str>) {
        if self.snooze(target.host, &target.window).is_some() {
            ("Unsnooze tab", TabAction::Unsnooze, None)
        } else {
            (
                "Snooze tab…",
                TabAction::SnoozeMenu,
                self.snooze_blocked(target),
            )
        }
    }

    pub(super) fn open_snooze_menu(&mut self, target: TabTarget, tx: &mut Tx) {
        if let Some(reason) = self.snooze_blocked(&target) {
            self.close_panel(tx);
            self.inform(reason);
            return;
        }
        let anchor = self.panel.as_ref().and_then(|p| p.anchor);
        if anchor.is_none() {
            // Commands is losing its text field. Keep Enter in the list instead of
            // letting Rune restore focus to a button behind it.
            tx.blur();
        }
        self.open_panel(PanelKind::Snooze, &format!("Snooze · {}", target.name), &[]);
        let panel = self.panel.as_mut().unwrap();
        panel.target = None;
        panel.tab = Some(target);
        panel.anchor = anchor;
    }

    pub(super) fn snooze_tab(&mut self, target: &TabTarget, when: When) {
        // A question can arrive while the person chooses a duration.
        if let Some(reason) = self.snooze_blocked(target) {
            self.inform(reason);
            return;
        }
        if self.snooze(target.host, &target.window).is_some() {
            return;
        }
        self.settings.snoozed_tabs.push(SnoozedTab {
            tab: MarkedTab {
                endpoint: self.settings.hosts[target.host].endpoint.clone(),
                session: target.session.clone(),
                window: target.window.clone(),
            },
            until: when.until(SystemTime::now()),
        });
        self.snoozed_open = false;
        self.save();
        self.relist();
    }

    pub(super) fn unsnooze_tab(&mut self, target: &TabTarget) {
        let endpoint = &self.settings.hosts[target.host].endpoint;
        self.settings
            .snoozed_tabs
            .retain(|m| m.tab.endpoint != *endpoint || m.tab.window != target.window);
        self.save();
        self.relist();
    }

    /// Schedule only the next deadline. Time asleep or with the app closed counts too.
    pub(super) fn expire_snoozes(&mut self, now: SystemTime) -> (bool, Option<Duration>) {
        let marks = &mut self.settings.snoozed_tabs;
        let count = marks.len();
        marks.retain(|m| m.until.is_none_or(|end| end > now));
        let next = marks.iter().filter_map(|m| m.until).min();
        let changed = count != marks.len();
        if changed {
            self.save();
            self.relist();
            self.restore_row_selection();
        }
        (changed, next.map(|end| end.duration_since(now).unwrap()))
    }
}
