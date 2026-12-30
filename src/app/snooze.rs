//! Keep a quiet tab out of Ready, or a question out of Needs you, without moving it, muting it or marking it read.
use super::{
    activity::{TabActivity, blocks, question_stamp, tab_facts},
    panel::{Entry, Intent, Panel, PanelKind},
    tabs::{TabAction, TabTarget},
    terminals::{Section, Terminal, running},
    theme::*,
    widgets::glyph,
    workspace::Workspace,
};
use jiff::{Timestamp, tz::TimeZone};
use rex_rune::{
    connection::activity::{ProgramState, TerminalProgress},
    settings::{MarkedTab, SnoozedTab},
};
use rexrs::api::session::Window;
use rune::{Cursor, El, Tx, col, el, row, text};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    time::{Duration, Instant, SystemTime},
};

pub(super) const WAKE_NOW: &str = "Wake now";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Activity,
    Hours(u64),
    Tomorrow,
}

impl When {
    fn until(self, now: SystemTime) -> Result<Option<SystemTime>, jiff::Error> {
        match self {
            Self::Activity => Ok(None),
            Self::Hours(hours) => Ok(Some(now + Duration::from_hours(hours))),
            Self::Tomorrow => tomorrow_morning(now, &TimeZone::try_system()?).map(Some),
        }
    }
}

fn tomorrow_morning(now: SystemTime, zone: &TimeZone) -> Result<SystemTime, jiff::Error> {
    let tomorrow = zone
        .to_datetime(Timestamp::try_from(now)?)
        .date()
        .tomorrow()?;
    zone.to_timestamp(tomorrow.at(9, 0, 0, 0))?.try_into()
}

fn wake_time(now: SystemTime, end: SystemTime, zone: &TimeZone) -> Result<String, jiff::Error> {
    let today = zone.to_datetime(Timestamp::try_from(now)?).date();
    let wake = zone.to_datetime(Timestamp::try_from(end)?);
    let format = if wake.date() == today {
        "Today %H:%M"
    } else if wake.date() == today.tomorrow()? {
        "Tomorrow %H:%M"
    } else {
        "%d %b %H:%M"
    };
    Ok(wake.strftime(format).to_string())
}

impl Entry {
    pub(super) fn snooze_time(&self) -> Option<When> {
        match self.action {
            Intent::Window(_, TabAction::Snooze(when)) => Some(when),
            _ => None,
        }
    }
}

/// The snooze times that a tab menu shows as one block in place of row `i`. The block stands
/// at the first of them, and the others draw nothing. Each stays an item for the keyboard.
pub(super) fn run(entries: &[Entry], i: usize) -> Option<&[Entry]> {
    let timed = |entry: &&Entry| entry.snooze_time().is_some();
    entries[i].snooze_time()?;
    if entries[..i].last().as_ref().is_some_and(timed) {
        return Some(&[]);
    }
    let len = entries[i..].iter().take_while(timed).count();
    (len > 1).then(|| &entries[i..i + len])
}

// The tab menu and the clock offer the same timers, with shorter labels
// where the hours sit side by side.
pub(super) const QUICK: [(&str, &str, When); 5] = [
    ("1h", "For 1 hour", When::Hours(1)),
    ("2h", "For 2 hours", When::Hours(2)),
    ("4h", "For 4 hours", When::Hours(4)),
    ("8h", "For 8 hours", When::Hours(8)),
    ("Tomorrow 09:00", "Tomorrow 09:00", When::Tomorrow),
];

pub(super) const QUICK_HEIGHT: f32 = 90.;

pub(super) fn quick_times(
    panel: &Panel,
    entries: &[Entry],
    start: usize,
    selected: Option<usize>,
) -> El {
    let (fill, outline) = selection(false);
    let mut hours = row().w_full().gap(4.).h(30.);
    let mut block = col().w_full().px(9.).h(QUICK_HEIGHT).gap(4.).child(
        row()
            .h(22.)
            .center_y()
            .child(text("Snooze").font(ui(13.)).color(rgb(ink()))),
    );
    for (offset, entry) in entries.iter().enumerate() {
        let index = start + offset;
        let highlighted = selected == Some(index);
        let action = entry.action.clone();
        let label = entry.label.clone();
        let id = entry.id.clone();
        let button = row()
            .key(panel.entry_key(index, id.as_deref()))
            .role("menuitem")
            .label(format!("Snooze {label}"))
            .focus_selected(highlighted)
            .h(30.)
            .center()
            .radius(7.)
            .continuous_corners()
            .fill(if highlighted { fill } else { tint(0.055) })
            .border(1., if highlighted { outline } else { tint(0.07) })
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .on_hover(move |s: &mut Workspace| s.select_row_id(index, id.as_deref()))
            .on_press(move |s: &mut Workspace, tx: &mut Tx| s.perform(action.clone(), tx))
            .child(text(label).font(medium(12.)).color(rgb(ink())));
        if entry.snooze_time() == Some(When::Tomorrow) {
            block = block.child(hours).child(button.w_full());
            break;
        }
        hours = hours.child(button.w(0.).grow(1.));
    }
    block
}

pub fn entries(target: &TabTarget) -> Vec<Entry> {
    std::iter::once(("Until new activity", When::Activity))
        .chain(QUICK.map(|(_, label, when)| (label, when)))
        .chain([
            ("For 1 day", When::Hours(24)),
            ("For 1 week", When::Hours(168)),
        ])
        .map(|(label, when)| {
            Entry::new(
                label,
                "",
                "",
                Intent::Window(target.clone(), TabAction::Snooze(when)),
            )
            .in_section(match when {
                When::Activity => 0,
                When::Hours(24 | 168) => 2,
                _ => 1,
            })
        })
        .collect()
}

fn button(host: usize, session: &str, window: &str, label: &'static str, action: TabAction) -> El {
    let (session, window) = (session.to_owned(), window.to_owned());
    el().role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .center()
        .radius(5.)
        .hover(tint(0.10))
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            if let Some(target) = s.tab_target(host, &session, &window) {
                s.perform(Intent::Window(target, action), tx);
            }
        })
}

pub(super) fn clock(host: usize, session: &str, window: &str, color: u32) -> El {
    button(host, session, window, "Snooze tab", TabAction::SnoozeMenu)
        .key(format!("snooze:{host}:{window}"))
        .help("Snooze tab")
        .child(glyph(&PROJECT_CLOCK, 15., rgb(color)))
}

pub(super) fn wake_line(
    host: usize,
    session: &str,
    window: &str,
    label: &str,
    highlighted: bool,
) -> El {
    let (time, action) = if highlighted {
        let lit = list_inks().highlighted;
        (lit.grey, lit.jump)
    } else {
        (muted_on_rail(), muted_on_rail())
    };
    row()
        .h(22.)
        .center_y()
        .gap(4.)
        .child(
            text(label.to_owned())
                .key(format!("wake-time:{host}:{window}"))
                .font(ui(11.5).features("'tnum' 1"))
                .color(rgb(time))
                .grow(1.)
                .shrink()
                .min_w(0.)
                .truncate()
                .help_when_truncated(label.to_owned()),
        )
        .child(
            button(host, session, window, WAKE_NOW, TabAction::Unsnooze)
                .key(format!("wake:{host}:{window}"))
                .h(22.)
                .px(6.)
                .hover_group()
                .child(
                    text(WAKE_NOW)
                        .font(ui(11.5))
                        .color(rgb(action))
                        .group_color(rgb(ink())),
                ),
        )
}

/// A timer can outlast an ordinary run. A failure, a bell or a question that the person didn't put
/// off with the tab always comes first.
pub(super) fn urgent(activity: &TabActivity, bell: bool) -> bool {
    bell || matches!(activity.state, ProgramState::Blocked | ProgramState::Error)
        || matches!(activity.progress, Some(TerminalProgress::Error(_)))
}

/// Which snoozed tabs of a host wake, found while its tabs are compared with their last state.
pub(super) struct Waking {
    /// The host has snoozed tabs at all.
    watching: bool,
    /// Panes that started work since the last look.
    work_started: HashSet<String>,
    woken: HashSet<String>,
    /// News of tabs an agent opened, and whether it is urgent: it can wake the tab's root.
    helpers: HashMap<String, bool>,
}

impl Waking {
    pub(super) fn new(s: &mut Workspace, index: usize) -> Self {
        let endpoint = &s.settings.hosts[index].endpoint;
        let mut snoozed = s.settings.snoozed_tabs.iter();
        Self {
            watching: snoozed.any(|m| m.tab.endpoint == *endpoint),
            work_started: std::mem::take(&mut s.hosts[index].model.work_started),
            woken: HashSet::new(),
            helpers: HashMap::new(),
        }
    }

    pub(super) fn note(
        &mut self,
        s: &Workspace,
        index: usize,
        window: &Window,
        activity: &TabActivity,
        news: bool,
    ) {
        let Some(id) = window.window_id.as_ref().filter(|_| self.watching) else {
            return;
        };
        let host = &s.hosts[index];
        let visible = s.tab_activity_shown(index, id);
        let bell = s.unseen_bells.contains(&(host.id, id.clone()));
        let alert = visible && urgent(activity, bell);
        let changed = news
            || (!self.work_started.is_empty()
                && blocks(window).any(|b| self.work_started.contains(b)));
        if let Some(mark) = s.snooze(index, id) {
            let put_off = !bell
                && activity.state == ProgramState::Blocked
                && mark.question.is_some()
                && mark.question == question_stamp(&host.model, window);
            if alert && !put_off
                || (mark.until.is_none() && (changed || (visible && running(activity))))
            {
                self.woken.insert(id.clone());
            }
        } else if (alert || changed) && tab_facts(&host.model, window).opener.is_some() {
            self.helpers.insert(id.clone(), alert);
        }
    }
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
    /// Left and Right step between the hour choices of a tab menu's snooze row.
    pub(super) fn step_snooze_hour(&mut self, forward: bool) -> bool {
        let entries = self.entries();
        let hour = |i: usize| {
            matches!(
                entries.get(i).and_then(Entry::snooze_time),
                Some(When::Hours(_))
            )
        };
        if let Some(i) = self.highlighted_row(&entries)
            && hour(i)
            && let Some(next) = i.checked_add_signed(if forward { 1 } else { -1 })
            && hour(next)
        {
            self.select_row_id(next, entries[next].id.as_deref());
            return true;
        }
        false
    }

    pub(super) fn snooze_label(&self, host: usize, window: &str) -> Option<Cow<'static, str>> {
        let mark = self.snooze(host, window)?;
        let Some(end) = mark.until else {
            return Some("On new activity".into());
        };
        let now = SystemTime::now();
        let label = TimeZone::try_system()
            .and_then(|zone| wake_time(now, end, &zone))
            .unwrap_or_else(|_| {
                let remaining = end.duration_since(now).unwrap_or_default();
                format!("In {} min", remaining.as_secs().div_ceil(60))
            });
        Some(label.into())
    }

    pub(super) fn wake_snoozed(&mut self, index: usize, waking: Waking) {
        let Waking {
            mut woken, helpers, ..
        } = waking;
        if !helpers.is_empty() {
            let rows = self.terminals(index, Instant::now());
            for (child, root) in snoozed_helpers(index, &rows) {
                let parent = &rows[root].window;
                if let Some(alert) = helpers.get(&rows[child].window)
                    && (*alert
                        || self
                            .snooze(index, parent)
                            .is_some_and(|m| m.until.is_none()))
                {
                    woken.insert(parent.clone());
                }
            }
        }
        if !woken.is_empty() {
            let endpoint = &self.settings.hosts[index].endpoint;
            self.settings
                .snoozed_tabs
                .retain(|m| m.tab.endpoint != *endpoint || !woken.contains(&m.tab.window));
            self.save();
        }
    }

    pub(super) fn snooze(&self, host: usize, window: &str) -> Option<&SnoozedTab> {
        self.settings.snoozed_tabs.iter().find(|m| {
            m.tab.window == window && m.tab.endpoint == self.settings.hosts[host].endpoint
        })
    }

    pub(super) fn snooze_blocked(&self, target: &TabTarget) -> Option<&'static str> {
        if !self.lists_by_state() && !self.focus_rail_active() {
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
        if !tab.waiting() && Section::of(tab, false) != Section::Ready {
            return Some("Only when ready or waiting for you");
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
            (WAKE_NOW, TabAction::Unsnooze, None)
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
        let anchor = match &self.panel {
            Some(panel) => panel.anchor,
            None => tx.press_point().map(|p| {
                let scale = self.ui_scale();
                (p.window_x / scale, p.window_y / scale)
            }),
        };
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
        // Keep the first click on the time shown as the clock opens.
        tx.instant();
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
        let Ok(until) = when.until(SystemTime::now()) else {
            self.warn("Can't determine tomorrow's local time. Choose a duration instead.");
            return;
        };
        let model = &self.hosts[target.host].model;
        let question = model
            .window_in(&target.session, Some(&target.window))
            .and_then(|window| question_stamp(model, window));
        self.settings.snoozed_tabs.push(SnoozedTab {
            tab: MarkedTab {
                endpoint: self.settings.hosts[target.host].endpoint.clone(),
                session: target.session.clone(),
                window: target.window.clone(),
            },
            until,
            question,
        });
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
            self.keep_rows();
            self.restore_row_selection();
        }
        (changed, next.map(|end| end.duration_since(now).unwrap()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tomorrow_uses_the_next_local_date_and_its_own_utc_offset() {
        let zone = TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        let time = |s: &str| SystemTime::try_from(s.parse::<Timestamp>().unwrap()).unwrap();
        for (start, expected) in [
            ("2026-03-28T22:30:45Z", "2026-03-29T07:00:00Z"),
            ("2026-10-24T21:30:45Z", "2026-10-25T08:00:00Z"),
            ("2026-12-31T22:59:59Z", "2027-01-01T08:00:00Z"),
            ("2026-12-31T23:00:00Z", "2027-01-02T08:00:00Z"),
        ] {
            let now = time(start);
            let end = tomorrow_morning(now, &zone).unwrap();
            assert_eq!(end, time(expected));
            assert_eq!(wake_time(now, end, &zone).unwrap(), "Tomorrow 09:00");
            let before = end - Duration::from_secs(1);
            assert_eq!(wake_time(before, end, &zone).unwrap(), "Today 09:00");
        }
    }
}
