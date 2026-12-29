//! Rows of the list by state keep their places while the person aims at one. The list orders
//! itself by what programs do, so between two moves of the pointer another tab could take the
//! place of the one under it, and the press would open that.
use super::{
    terminal_list::Group,
    terminal_rows::family_roots,
    terminals::{Listed, Section},
    workspace::{HostId, Workspace},
};
use rune::{El, PointerEvent, Tx};
use std::time::{Duration, Instant};

/// How long the rows stay after the pointer's last move over them. A pointer left there while
/// the person types must not keep the list from showing what is new.
pub const STILL: Duration = Duration::from_secs(2);

/// The rows as they stood when the person began to aim, from the top.
pub struct Still {
    places: Vec<(Group, HostId, String)>,
    pub until: Instant,
}

impl Still {
    /// `sections` with every family that was listed back in its place. New tabs end their
    /// section. Only the person pins, so pins stand where they are now.
    pub fn place(
        &self,
        s: &Workspace,
        sections: Vec<(Group, Vec<Listed>)>,
    ) -> Vec<(Group, Vec<Listed>)> {
        let rows: Vec<_> = each(sections).collect();
        let roots = family_roots(&rows, |(_, l)| (l.host, &l.terminal));
        let before = |i: usize| {
            let (_, l) = &rows[i];
            let host = s.hosts[l.host].id;
            self.places
                .iter()
                .position(|(_, h, window)| *h == host && *window == l.terminal.window)
        };
        let place = |root: usize| match before(root).map(|at| (self.places[at].0, at)) {
            Some((group, at)) if group != Group::Pinned && rows[root].0 != Group::Pinned => {
                (group, at)
            }
            _ => (rows[root].0, usize::MAX),
        };
        let mut order: Vec<_> = roots
            .iter()
            .enumerate()
            .map(|(i, &root)| {
                let (group, family) = place(root);
                let own = (i != root, before(i).unwrap_or(usize::MAX), i);
                ((rank(group), family, root, own), group)
            })
            .collect();
        order.sort_by_key(|(key, _)| *key);
        let mut rows: Vec<_> = rows.into_iter().map(|(_, l)| Some(l)).collect();
        let mut placed: Vec<(Group, Vec<Listed>)> = Vec::new();
        for ((.., (_, _, i)), group) in order {
            let row = rows[i].take().expect("each row has one place");
            match placed.last_mut() {
                Some((last, rows)) if *last == group => rows.push(row),
                _ => placed.push((group, vec![row])),
            }
        }
        placed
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
        Group::Activity(Section::NeedsYou) => 1,
        Group::Voice => 2,
        Group::Activity(section) => 2 + section as usize,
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
        if inside || s.terminal_list.still.take().is_none() {
            tx.live_only();
        }
    })
}

impl Workspace {
    /// Keep the rows of the list by state where they are for [`STILL`] from `now`.
    pub(super) fn hold_rows(&mut self, now: Instant, tx: &mut Tx) {
        let until = now + STILL;
        if let Some(still) = &mut self.terminal_list.still
            && now < still.until
        {
            still.until = until;
        } else if self.lists_by_state() {
            let places = each(self.sidebar_sections(now))
                .map(|(group, l)| (group, self.hosts[l.host].id, l.terminal.window))
                .collect();
            self.terminal_list.still = Some(Still { places, until });
            tx.wake_after(STILL);
        }
    }
}
