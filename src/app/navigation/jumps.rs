//! Our jumps on top of the history: the next waiting agent, and a visit that Ctrl+Tab settles.
use super::*;
use crate::app::{
    activity::waiting_block, notify::NoteTarget, terminal_search::PendingFind, terminals::Listed,
};

impl History {
    pub(in crate::app) fn next_id(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
}

impl Workspace {
    pub fn finish_control_tab(&mut self, tx: &mut Tx) -> bool {
        if self.window_focused
            && let Some(pending) = &mut self.navigation.pending
            && pending.control_tab
            && let Some(at) = &mut pending.dispatch_at
        {
            let now = Instant::now();
            *at = now;
            return self.poll_navigation(now, tx);
        }
        false
    }

    /// `client.tab.next_waiting`: show the next terminal whose agent waits for the person
    /// ([`Terminal::waiting`](crate::app::terminals::Terminal::waiting)), in the list by state's
    /// order across connected hosts, wrapping, or the first from anywhere else, and focus its
    /// waiting pane. A repeat while switching goes on from where the last one is going.
    /// Nothing happens while none waits.
    pub fn next_waiting(&mut self, tx: &mut Tx) {
        self.observe_navigation();
        let waiting: Vec<(usize, Row)> = self
            .sidebar_sections(Instant::now())
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .filter(|l| l.terminal.waiting())
            .map(|Listed { host, terminal: t }| {
                let row = Row {
                    host: self.hosts[host].id,
                    session: t.session,
                    window: t.window,
                };
                (host, row)
            })
            .collect();
        if waiting.is_empty() {
            return;
        }
        let current = match &self.navigation.pending {
            Some(p) => Row::aimed(&p.visit),
            None => self.row_on_screen(),
        };
        let at = current.as_ref().and_then(|c| {
            waiting
                .iter()
                .position(|(_, r)| r.host == c.host && r.window == c.window)
        });
        let (host, row) = waiting[at.map_or(0, |i| (i + 1) % waiting.len())].clone();
        let model = &self.hosts[host].model;
        let Some(block) = model
            .window_in(&row.session, Some(&row.window))
            .and_then(|window| waiting_block(model, window))
        else {
            return;
        };
        if current.as_ref() != Some(&row) {
            self.step_to(
                Visit {
                    host: row.host,
                    session: row.session.clone(),
                    window: Some(row.window.clone()),
                },
                tx,
            );
        }
        let tab = NoteTarget {
            host: row.host,
            session: row.session,
            window: Some(row.window),
        };
        // A repeat keeps a focus already asked for; anything else starts over.
        if !self
            .pending_find
            .as_ref()
            .is_some_and(|p| p.asked_focus(&tab, &block))
        {
            self.pending_find = Some(PendingFind::new(tab, block, None));
        }
    }
}
