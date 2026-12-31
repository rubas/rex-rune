//! Rows of the list by state keep their places while the person aims at one. The list orders
//! itself by what programs do, so between two moves of the pointer another tab could take the
//! place of the one under it, and the press would open that.
use super::{
    terminal_list::Group,
    terminal_rows::family_roots,
    terminals::Listed,
    workspace::{HostId, Workspace},
};
use rune::{El, PointerEvent, Tx};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// How long the rows stay after the pointer's last move over them. A pointer left there while
/// the person types must not keep the list from showing what is new.
pub const STILL: Duration = Duration::from_secs(2);

/// The rows as they stood when the person began to aim.
pub struct Still {
    places: HashMap<(HostId, String), Place>,
    /// The pinned tabs stood among the others ([`Workspace::lists_pins_together`]).
    pub together: bool,
    pub until: Instant,
}

struct Place {
    group: Group,
    /// From the top.
    at: usize,
    /// The list showed it, which it doesn't do for folded helpers.
    drawn: bool,
}

impl Still {
    /// `sections` with every family that was listed back in its place. New tabs end their
    /// section.
    pub fn place(
        &self,
        s: &Workspace,
        sections: Vec<(Group, Vec<Listed>)>,
    ) -> Vec<(Group, Vec<Listed>)> {
        let rows: Vec<_> = each(sections).collect();
        let before: Vec<_> = rows.iter().map(|(_, l)| self.of(s, l)).collect();
        let at = |i: usize| before[i].map_or(usize::MAX, |place| place.at);
        let keys: Vec<_> = family_roots(&rows, |(_, l)| (l.host, &l.terminal))
            .into_iter()
            .enumerate()
            .map(|(i, root)| {
                let group = before[root].map_or(rows[root].0, |place| place.group);
                (rank(group), at(root), root, i != root, at(i), i, group)
            })
            .collect();
        let mut rows: Vec<_> = keys.into_iter().zip(rows).collect();
        rows.sort_by_key(|((rank, family, root, child, at, i, _), _)| {
            (*rank, *family, *root, *child, *at, *i)
        });
        let mut placed: Vec<(Group, Vec<Listed>)> = Vec::new();
        for ((.., group), (_, row)) in rows {
            match placed.last_mut() {
                Some((last, rows)) if *last == group => rows.push(row),
                _ => placed.push((group, vec![row])),
            }
        }
        placed
    }

    /// Whether the list showed the row. A folded helper that asks meanwhile would push the rows
    /// under it away.
    pub fn drew(&self, s: &Workspace, row: &Listed) -> bool {
        self.of(s, row).is_some_and(|place| place.drawn)
    }

    fn of(&self, s: &Workspace, row: &Listed) -> Option<&Place> {
        let id = (s.hosts[row.host].id, row.terminal.window.clone());
        self.places.get(&id)
    }
}

fn each(sections: Vec<(Group, Vec<Listed>)>) -> impl Iterator<Item = (Group, Listed)> {
    sections
        .into_iter()
        .flat_map(|(group, rows)| rows.into_iter().map(move |l| (group, l)))
}

/// Where the list shows `group`, from the top.
fn rank(group: Group) -> usize {
    match group {
        Group::Pinned => 0,
        Group::Activity(section) => 1 + section as usize,
    }
}

/// The part of the sidebar that hears the pointer move over the rows and leave them.
pub fn watch(list: El) -> El {
    list.on_pointer_move_local(|s: &mut Workspace, _: PointerEvent, tx: &mut Tx| {
        s.hold_rows(Instant::now(), tx);
        // The rows stay as they are drawn.
        tx.live_only();
    })
    .on_hover_change(|s: &mut Workspace, inside: bool, tx: &mut Tx| {
        // The jump keys hold the rows too.
        if inside || s.terminal_list.show_terminal_keys || s.terminal_list.still.is_none() {
            tx.live_only();
        } else {
            s.relist();
        }
    })
}

impl Workspace {
    /// The places the list keeps to at `now`.
    pub(super) fn held(&self, now: Instant) -> Option<&Still> {
        let still = self.terminal_list.still.as_ref()?;
        (self.by_state() && now < still.until).then_some(still)
    }

    /// Keep the rows of the list by state where they are for [`STILL`] from `now`.
    pub(super) fn hold_rows(&mut self, now: Instant, tx: &mut Tx) {
        let until = now + STILL;
        if let Some(still) = &mut self.terminal_list.still
            && now < still.until
        {
            still.until = until;
        } else if self.lists_by_state() {
            let drawn = self.shown_rows(now);
            let together = self.lists_pins_together();
            let places = each(self.sections(now, together))
                .enumerate()
                .map(|(at, (group, l))| {
                    let (host, window) = (self.hosts[l.host].id, l.terminal.window);
                    let drawn = drawn.iter().any(|r| r.host == host && r.window == window);
                    ((host, window), Place { group, at, drawn })
                })
                .collect();
            self.terminal_list.still = Some(Still {
                places,
                together,
                until,
            });
            tx.wake_after(STILL);
        }
    }
}
