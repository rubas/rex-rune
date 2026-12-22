//! A read-only index of already-known tab activity. No queries or subscriptions.
use super::{
    activity::{TabActivity, blocked_word, tab_activity, tab_facts},
    notify::NoteTarget,
    panel::{Entry, Intent, PanelKind},
    program_icons::ProgramIcon,
    terminals::{RUNNING_HOLD, running},
    theme::{accent, danger, muted, warning},
    workspace::Workspace,
};
use rex_rune::connection::{
    HostModel,
    activity::{ProgramState, TerminalProgress, time::Age},
};
use rex_rune::settings::ActivityView;
use rune::Tx;
use std::time::{Duration, Instant};

pub const ACTION: &str = "client.activity";
pub const COVERAGE: &str = "Reading activity…";
pub const INCOMPLETE: &str = "Some activity could not be read.";

pub struct Presentation {
    pub icon: &'static ProgramIcon,
    pub place: String,
    pub tone: u32,
    pub elapsed: Option<Elapsed>,
}

/// One cached window, with the position it occupies in its own session.
pub(super) struct KnownTab<'a> {
    pub host: usize,
    pub session: &'a rexrs::api::session::Session,
    pub window: &'a rexrs::api::session::Window,
    pub id: &'a str,
    pub position: usize,
}

pub struct TabTime {
    epoch: u64,
    state: ProgramState,
    age: Option<Age>,
    /// Its programs ran ([`running`]) when last seen.
    running: bool,
    /// When its programs stopped running, until they run again.
    stopped: Option<Instant>,
}

pub struct Elapsed {
    pub text: String,
    pub label: String,
}

/// An age as a row's corner shows it: `now`, `4m`, `2h`, `3d`.
pub(super) fn short_elapsed(age: Age, now: Instant) -> String {
    let seconds = age.elapsed(now).as_secs();
    match seconds {
        0..60 => "now".into(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}

pub(super) fn elapsed(age: Age, state: ProgramState, now: Instant) -> Elapsed {
    let seconds = age.elapsed(now).as_secs();
    let short = short_elapsed(age, now);
    let long = if seconds < 60 {
        "less than a minute".into()
    } else {
        let (n, unit) = if seconds < 3600 {
            (seconds / 60, "minute")
        } else if seconds < 86400 {
            (seconds / 3600, "hour")
        } else {
            (seconds / 86400, "day")
        };
        format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
    };
    let state = match state {
        ProgramState::Blocked => "waiting",
        ProgramState::Error => "in error",
        ProgramState::Working => "working",
        ProgramState::Done => "done",
        ProgramState::Idle => "idle",
    };
    if age.reported {
        Elapsed {
            text: format!("reported {short}"),
            label: format!("Known {state} from a report {long} ago; state may have begun earlier"),
        }
    } else {
        Elapsed {
            text: short,
            label: format!("Observed {state} for {long}"),
        }
    }
}

/// Oldest known current record in the winning group, or none when any record in that
/// group has no known age: an exact-looking time from one pane must not stand for a tab
/// whose other pane has been in the state for an unknown, perhaps longer, time. A
/// completion latch without a matching Done record has no timestamp. Never let a progress
/// change choose a new age.
fn tab_age(
    model: &HostModel,
    window: &rexrs::api::session::Window,
    state: ProgramState,
    now: Instant,
) -> Option<Age> {
    window
        .layers
        .iter()
        .flat_map(|l| &l.blocks)
        .filter_map(|b| model.activity.get(b.block_id.as_deref()?))
        .flat_map(rex_rune::connection::activity::statuses)
        .filter(|r| r.state == state)
        .map(|r| r.age)
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .max_by_key(|a| a.elapsed(now))
}

impl Workspace {
    /// Follow the folded tab state even while the popup is closed. Otherwise an old
    /// Working pane re-exposed by a blocked sibling finishing would look as though the
    /// tab had been in Working throughout. This cache has no notification policy.
    pub(super) fn track_activity_times_at(&mut self, index: usize, now: Instant) {
        let host = &self.hosts[index];
        let id = host.id;
        let model = &host.model;
        let mut next = Vec::new();
        if model.connected {
            for view in model.views.values() {
                for window in &view.windows {
                    let Some(window_id) = window.window_id.as_deref() else {
                        continue;
                    };
                    let activity = tab_activity(model, window);
                    let state = activity.state;
                    let running = running(&activity);
                    let candidate = tab_age(model, window, state, now);
                    let key = (id, window_id.to_owned());
                    let previous = self
                        .activity_times
                        .get(&key)
                        .filter(|t| t.epoch == model.activity_epoch);
                    let age = match previous {
                        // The tab's own clock, unless its records say something younger:
                        // model wakes coalesce, so a tab can leave a state and return to
                        // it between two of them, and the records then know better. With
                        // no known record age there is nothing to show.
                        Some(p) if p.state == state => match (p.age, candidate) {
                            (Some(kept), Some(record)) => {
                                Some(if record.elapsed(now) < kept.elapsed(now) {
                                    record
                                } else {
                                    kept
                                })
                            }
                            (_, record) => record,
                        },
                        Some(_) => candidate.map(|a| if a.reported { a } else { Age::live(now) }),
                        None => candidate,
                    };
                    // The hold covers only the moment right after running: a pause, a question,
                    // trouble or a bell out of sight shows at once, and ends it.
                    let elsewhere = matches!(state, ProgramState::Blocked | ProgramState::Error)
                        || matches!(
                            activity.progress,
                            Some(TerminalProgress::Paused(_) | TerminalProgress::Error(_))
                        )
                        || self.unseen_bells.contains(&key);
                    let stopped = match previous {
                        _ if running || elsewhere => None,
                        Some(p) if p.running => Some(now),
                        Some(p) => p.stopped,
                        None => None,
                    };
                    next.push((
                        key,
                        TabTime {
                            epoch: model.activity_epoch,
                            state,
                            age,
                            running,
                            stopped,
                        },
                    ));
                }
            }
        }
        self.activity_times
            .retain(|(h, _), _| *h != id && self.hosts.iter().any(|host| host.id == *h));
        self.activity_times.extend(next);
    }

    /// How long tab `window` has been in `state`: its own clock while that is the state it
    /// follows, else the oldest age its records in that state know ([`tab_age`]).
    pub(super) fn tab_clock(
        &self,
        index: usize,
        session: &str,
        window: &str,
        state: ProgramState,
        now: Instant,
    ) -> Option<Age> {
        let host = &self.hosts[index];
        self.activity_times
            .get(&(host.id, window.to_owned()))
            .filter(|t| t.epoch == host.model.activity_epoch && t.state == state)
            .map(|t| t.age)
            .unwrap_or_else(|| {
                let tab = host.model.window_in(session, Some(window))?;
                tab_age(&host.model, tab, state, now)
            })
    }

    /// Whether tab `window` stopped running less than [`RUNNING_HOLD`] ago, so the list by
    /// state keeps it in Running a moment longer.
    pub(super) fn running_held(&self, index: usize, window: &str, now: Instant) -> bool {
        let host = &self.hosts[index];
        self.activity_times
            .get(&(host.id, window.to_owned()))
            .filter(|t| t.epoch == host.model.activity_epoch)
            .and_then(|t| t.stopped)
            .is_some_and(|stopped| now < stopped + RUNNING_HOLD)
    }

    /// While the list by state shows: a redraw when a terminal's moment in Running ends. Its
    /// rows show no ages; the find field's do, and redraw with the Activity list's. Returns a
    /// redraw and the delay to the next one.
    pub(super) fn poll_terminal_list(&mut self, now: Instant) -> (bool, Option<Duration>) {
        if !self.by_state() && !self.focus_rail_active() {
            self.terminal_list.running_hold_ends = None;
            return (false, None);
        }
        let held = self
            .terminal_list
            .running_hold_ends
            .is_some_and(|end| end <= now);
        if held {
            // A terminal left Running with no host event to say so: an open find field keeps
            // the keyboard's row, as it does when a host wakes.
            self.restore_row_selection();
        }
        self.terminal_list.running_hold_ends = self
            .activity_times
            .values()
            .filter_map(|t| Some(t.stopped? + RUNNING_HOLD))
            .filter(|end| *end > now)
            .min();
        let next = self.terminal_list.running_hold_ends.map(|end| end - now);
        (held, next)
    }

    /// The minute redraw of the ages in the Activity list and in the list of terminals the
    /// find field opens. Returns a redraw and its next wake delay. No activity tracking,
    /// selection reveal, host command or scroll command belongs on this path.
    pub(super) fn refresh_activity_at(&mut self, now: Instant) -> (bool, Option<Duration>) {
        let tick = |slot: &mut Option<Instant>| {
            let deadline = slot.get_or_insert(now + Duration::from_secs(60));
            let changed = now >= *deadline;
            if changed {
                *deadline = now + Duration::from_secs(60);
            }
            (changed, deadline.saturating_duration_since(now))
        };
        let panel_tick = self
            .panel
            .as_mut()
            .filter(|p| matches!(p.kind, PanelKind::Activity | PanelKind::Terminals))
            .map(|panel| tick(&mut panel.activity_refresh));
        // Wake labels follow local time zone changes and count down in minutes
        // when the system can't identify its zone.
        let rail_tick = if super::project_context::enabled(self)
            || self.focus_rail_active()
            || self.activity_sidebar()
            || (self.by_state() && self.settings.snoozed_tabs.iter().any(|s| s.until.is_some()))
        {
            Some(tick(&mut self.focus_rail_refresh))
        } else {
            self.focus_rail_refresh = None;
            None
        };
        let overlay_tick = if self.panel.is_none()
            && let Some(overlay) = self.overlay.as_mut()
        {
            Some(tick(&mut overlay.activity_refresh))
        } else {
            None
        };
        [panel_tick, rail_tick, overlay_tick]
            .into_iter()
            .flatten()
            .fold((false, None), |(changed, min_delay), (c, d)| {
                (
                    changed || c,
                    Some(min_delay.map_or(d, |cur: Duration| cur.min(d))),
                )
            })
    }

    pub fn show_activity(&mut self) {
        self.open_panel(
            PanelKind::Activity,
            "Activity",
            &[("", "Filter activity…", "")],
        );
    }

    /// Only ordering and a local preference change. The filter and selected identity survive.
    pub fn set_activity_view(&mut self, view: ActivityView) {
        if self.settings.activity_view == view {
            return;
        }
        let selected = self.activity_selection();
        self.settings.activity_view = view;
        self.restore_activity_selection(selected);
        // Regrouping changes row heights even when the same tab keeps its index.
        if let Some(panel) = &mut self.panel
            && matches!(panel.kind, PanelKind::Activity)
        {
            panel.reveal = true;
        }
        self.save();
    }

    pub fn toggle_activity_view(&mut self) {
        self.set_activity_view(if self.settings.activity_view.is_priority() {
            ActivityView::Session
        } else {
            ActivityView::Priority
        });
    }

    /// Opened from the toolbar chip, which counts tabs other than the one on screen: start
    /// on the first row that is one of them, not on the tab already in front.
    pub fn show_activity_elsewhere(&mut self) {
        self.show_activity();
        let elsewhere = self.entries().iter().position(|e| match &e.action {
            Intent::ActivityTab(t) => !self.host_index(t.host).is_some_and(|host| {
                t.window
                    .as_deref()
                    .is_some_and(|window| self.tab_in_front(host, &t.session, window))
            }),
            _ => false,
        });
        if let (Some(panel), Some(index)) = (&mut self.panel, elsewhere) {
            panel.selected = index;
            panel.reveal = true;
        }
    }

    /// The list's one quiet line: what it cannot know. A host that is not connected (offline,
    /// still connecting or reconnecting) is named first, so an empty list beside a host that
    /// is down does not read as all clear.
    pub fn activity_coverage(&self) -> String {
        let mut parts = Vec::new();
        match self.hosts.iter().filter(|h| !h.model.connected).count() {
            0 => {}
            1 => parts.push("1 host is not connected.".into()),
            n => parts.push(format!("{n} hosts are not connected.")),
        }
        let connected = || self.hosts.iter().filter(|h| h.model.connected);
        if connected().any(|h| h.model.activity_reading) {
            parts.push(COVERAGE.into());
        } else if connected().any(|h| h.model.activity_incomplete) {
            parts.push(INCOMPLETE.into());
        }
        parts.join(" ")
    }

    /// Saved host then server session/window order, including the sweep's background
    /// views. Callers decide what to do with muted tabs. Nothing is fetched or seen.
    pub(super) fn known_tabs(&self) -> impl Iterator<Item = KnownTab<'_>> {
        self.hosts
            .iter()
            .enumerate()
            .filter(|(_, h)| h.model.connected)
            .flat_map(|(host, h)| {
                h.model
                    .sessions
                    .iter()
                    .filter_map(move |session| {
                        Some((session, h.model.views.get(&session.session_id)?))
                    })
                    .flat_map(move |(session, view)| {
                        view.windows
                            .iter()
                            .enumerate()
                            .filter_map(move |(i, window)| {
                                Some(KnownTab {
                                    host,
                                    session,
                                    window,
                                    id: window.window_id.as_deref()?,
                                    position: i + 1,
                                })
                            })
                    })
            })
    }

    /// The list and its toolbar entry point share this unmuted inventory. In By state a tab
    /// its agent opened speaks through its parent's row.
    pub fn activity_tabs(&self) -> impl Iterator<Item = (usize, &str, &str, TabActivity)> {
        self.known_tabs()
            .filter(|t| {
                !self.by_state()
                    || tab_facts(&self.hosts[t.host].model, t.window)
                        .opener
                        .is_none()
            })
            .filter(|t| !self.tab_muted(t.host, t.id))
            .map(|t| {
                (
                    t.host,
                    t.session.session_id.as_str(),
                    t.id,
                    tab_activity(&self.hosts[t.host].model, t.window),
                )
            })
    }

    pub fn activity_entries(&self, lower: &str) -> Vec<Entry> {
        self.activity_entries_at(lower, Instant::now())
    }

    pub(super) fn activity_entries_at(&self, lower: &str, now: Instant) -> Vec<Entry> {
        let by_session = self.settings.activity_view == ActivityView::Session;
        let mut entries = Vec::new();
        let mut sessions = std::collections::HashMap::new();
        for (index, session, id, activity) in self.activity_tabs() {
            let (rank, group, word, tone) = match activity.state {
                ProgramState::Blocked => (0, "Needs you", blocked_word(activity.kind), warning()),
                ProgramState::Error => (1, "Error", "Error", danger()),
                ProgramState::Working => (3, "Working", "Working", muted()),
                _ if self.unseen_on(index, id) => (2, "Done", "Done", accent()),
                _ => continue,
            };
            let (title, place) = self.describe_tab(index, session, Some(id));
            // The state is searchable too: "error", "needs", "working".
            if !format!("{title} {place} {word} {group}")
                .to_lowercase()
                .contains(lower)
            {
                continue;
            }
            let mut entry = Entry::new(
                title,
                word,
                group,
                Intent::ActivityTab(NoteTarget {
                    host: self.hosts[index].id,
                    session: session.to_owned(),
                    window: Some(id.to_owned()),
                }),
            );
            // Names are presentation, not identity: even identically named sessions
            // on identically named hosts must keep separate headings.
            let session_order = if by_session {
                let order = self.hosts[index]
                    .model
                    .sessions
                    .iter()
                    .position(|s| s.session_id == session)
                    .expect("activity inventory session");
                sessions
                    .entry((index, order))
                    .and_modify(|best: &mut u8| *best = (*best).min(rank))
                    .or_insert(rank);
                entry.group_icon = Some(self.host_icon(index));
                entry.group = place.clone();
                entry.group_name = Some(place.clone());
                entry.group_key = Some(format!("activity:{index}:{session}"));
                order
            } else {
                0
            };
            entry.activity = Some(Presentation {
                icon: activity.icon(),
                // The heading already supplies both parts; don't repeat them on every row.
                place: if by_session { String::new() } else { place },
                tone,
                elapsed: {
                    let state = if rank == 2 {
                        ProgramState::Done
                    } else {
                        activity.state
                    };
                    self.tab_clock(index, session, id, state, now)
                        .map(|age| elapsed(age, state, now))
                },
            });
            entries.push((rank, index, session_order, entry));
        }
        // Stable sort keeps server tab order among equal priorities.
        if by_session {
            entries.sort_by_key(|(rank, host, session, _)| {
                (sessions[&(*host, *session)], *host, *session, *rank)
            });
        } else {
            entries.sort_by_key(|(rank, _, _, _)| *rank);
        }
        entries.into_iter().map(|(_, _, _, entry)| entry).collect()
    }

    pub fn activity_selection(&self) -> Option<NoteTarget> {
        let panel = self
            .panel
            .as_ref()
            .filter(|p| matches!(p.kind, PanelKind::Activity))?;
        match &self.entries().get(panel.selected)?.action {
            Intent::ActivityTab(target) => Some(target.clone()),
            _ => None,
        }
    }

    pub fn restore_activity_selection(&mut self, target: Option<NoteTarget>) {
        if !self
            .panel
            .as_ref()
            .is_some_and(|p| matches!(p.kind, PanelKind::Activity))
        {
            return;
        }
        let entries = self.entries();
        let panel = self.panel.as_mut().unwrap();
        let selected = entries
            .iter()
            .position(|e| matches!(&e.action, Intent::ActivityTab(t) if Some(t) == target.as_ref()))
            .unwrap_or(panel.selected.min(entries.len().saturating_sub(1)));
        panel.reveal |= selected != panel.selected;
        panel.selected = selected;
    }

    pub fn choose_activity(&mut self, target: NoteTarget, tx: &mut Tx) {
        let valid = self.host_index(target.host).is_some_and(|index| {
            let model = &self.hosts[index].model;
            model.connected
                && model
                    .views
                    .get(&target.session)
                    .is_some_and(|v| v.windows.iter().any(|w| w.window_id == target.window))
        });
        if valid {
            // The notification path owns navigation and notification closing, without
            // asking the desktop to raise a window that is already in front. Done/Bell
            // clear only after the selected view is acknowledged, through track_activity.
            self.show_noted_tab(target, tx);
        } else {
            self.inform("That tab is no longer available.");
        }
    }
}
