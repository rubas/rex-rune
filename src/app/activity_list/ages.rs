//! The clocks of the lists that show terminals.
use super::*;
use crate::app::terminals::RUNNING_HOLD;

impl Workspace {
    /// Whether tab `window` stopped running less than [`RUNNING_HOLD`] ago, so the list by
    /// state keeps it in Running a moment longer.
    pub(in crate::app) fn running_held(&self, index: usize, window: &str, now: Instant) -> bool {
        let host = &self.hosts[index];
        self.activity_times
            .get(&(host.id, window.to_owned()))
            .filter(|t| t.epoch == host.model.activity_epoch)
            .and_then(|t| t.run.stopped)
            .is_some_and(|stopped| now < stopped + RUNNING_HOLD)
    }

    /// While the list by state shows: a redraw when a terminal's moment in Running ends. Its
    /// rows show no ages; the find field's do, and redraw with the Activity list's. Returns a
    /// redraw and the delay to the next one.
    pub(in crate::app) fn poll_terminal_list(&mut self, now: Instant) -> (bool, Option<Duration>) {
        if !self.by_state() && !self.focus_rail_active() {
            self.terminal_list.running_hold_ends = None;
            self.terminal_list.still = None;
            return (false, None);
        }
        let held = self
            .terminal_list
            .running_hold_ends
            .is_some_and(|end| end <= now);
        let still = &mut self.terminal_list.still;
        let settled = still.take_if(|still| still.until <= now).is_some();
        let held = held || settled;
        if held {
            self.keep_rows();
            // A terminal left Running with no host event to say so: an open find field keeps
            // the keyboard's row, as it does when a host wakes.
            self.restore_row_selection();
        }
        self.terminal_list.running_hold_ends = self
            .activity_times
            .values()
            .filter_map(|t| Some(t.run.stopped? + RUNNING_HOLD))
            .filter(|end| *end > now)
            .min();
        let still = self.terminal_list.still.as_ref().map(|still| still.until);
        let next = [self.terminal_list.running_hold_ends, still]
            .into_iter()
            .flatten()
            .min()
            .map(|end| end - now);
        (held, next)
    }

    /// The minute redraw of the ages in the Activity list and in the list of terminals the
    /// find field opens. Returns a redraw and its next wake delay. No activity tracking,
    /// selection reveal, host command or scroll command belongs on this path.
    pub(in crate::app) fn refresh_ages(&mut self, now: Instant) -> (bool, Option<Duration>) {
        let tick = |slot: &mut Option<Instant>| {
            let deadline = slot.get_or_insert(now + Duration::from_secs(60));
            let changed = now >= *deadline;
            if changed {
                *deadline = now + Duration::from_secs(60);
            }
            (changed, deadline.saturating_duration_since(now))
        };
        let (panel_changed, panel_delay) = self.refresh_activity_at(now);
        let panel_tick = panel_delay.map(|delay| (panel_changed, delay));
        // Wake labels follow local time zone changes and count down in minutes
        // when the system can't identify its zone.
        let rail_tick = if crate::app::project_context::enabled(self)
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
}
