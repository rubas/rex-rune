//! Child tabs stay with the agent that opened them, also when they fail. One that waits for
//! the person has a row of its own.
use super::terminals::{Listed, Terminal};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub index: usize,
    pub delegate: bool,
    pub helpers: Helpers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Helpers {
    None,
    Folded,
    Open,
}

type Family = (usize, Vec<usize>);

pub fn arrange(
    rows: &[Listed],
    on_screen: impl Fn(&Listed) -> bool,
    open: impl Fn(&Listed) -> bool,
) -> Vec<Entry> {
    let mut entries = Vec::with_capacity(rows.len());
    for (index, members) in families(rows) {
        let expanded = !members.is_empty() && open(&rows[index]);
        let helpers = if members.is_empty() {
            Helpers::None
        } else if expanded {
            Helpers::Open
        } else {
            Helpers::Folded
        };
        entries.push(Entry {
            index,
            delegate: false,
            helpers,
        });
        for child in members {
            if expanded || on_screen(&rows[child]) {
                entries.push(Entry {
                    index: child,
                    delegate: true,
                    helpers: Helpers::None,
                });
            }
        }
    }
    entries
}

/// The row that each row stands under: the root of its family, or the first one on the way
/// there that waits for the person, which has a row of its own.
pub(super) fn roots(rows: &[Listed]) -> Vec<usize> {
    follow(rows, |l| (l.host, &l.terminal), Terminal::waiting)
}

pub(super) fn family_roots<T>(rows: &[T], row: impl Fn(&T) -> (usize, &Terminal)) -> Vec<usize> {
    follow(rows, row, |_| false)
}

/// Follow opener links within a host. A missing opener ends the chain, and so does a row
/// that `ends` it. In a cycle every member uses the first row in the cycle as its root.
fn follow<T>(
    rows: &[T],
    row: impl Fn(&T) -> (usize, &Terminal),
    ends: impl Fn(&Terminal) -> bool,
) -> Vec<usize> {
    let by_block: HashMap<(usize, &str), usize> = rows
        .iter()
        .enumerate()
        .flat_map(|(i, entry)| {
            let (host, terminal) = row(entry);
            terminal.blocks.iter().map(move |b| ((host, b.as_str()), i))
        })
        .collect();
    let agent = |i: usize| {
        let (host, terminal) = row(&rows[i]);
        (terminal.facts.opener.as_deref())
            .filter(|_| !ends(terminal))
            .and_then(|b| by_block.get(&(host, b)).copied())
            .filter(|&a| a != i)
    };
    let root = |start: usize| {
        let mut path = Vec::new();
        let mut at = start;
        while let Some(next) = agent(at) {
            path.push(at);
            if let Some(seen) = path.iter().position(|&p| p == next) {
                return path[seen..].iter().copied().min().unwrap_or(next);
            }
            at = next;
        }
        at
    };
    (0..rows.len()).map(root).collect()
}

fn families(rows: &[Listed]) -> Vec<Family> {
    let mut families: Vec<Family> = Vec::new();
    for (i, r) in roots(rows).into_iter().enumerate() {
        match families.iter_mut().find(|(root, _)| *root == r) {
            Some((_, members)) if i != r => members.push(i),
            Some(_) => {}
            None => families.push((r, if i == r { Vec::new() } else { vec![i] })),
        }
    }
    families
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        activity::PaneProgram,
        terminals::{Section, State, Terminal},
    };
    use rex_rune::connection::activity::Facts;

    /// A finished terminal `id` in `repo`, opened by `opener`'s agent.
    fn row(id: &str, repo: Option<&str>, opener: Option<&str>) -> Listed {
        Listed {
            host: 0,
            terminal: Terminal {
                session: id.into(),
                window: format!("window:{id}"),
                name: id.into(),
                facts: Facts {
                    repo: repo.map(Into::into),
                    opener: opener.map(|o| format!("block:{o}")),
                    ..Facts::default()
                },
                blocks: vec![format!("block:{id}")],
                folder: None,
                program: PaneProgram::default(),
                state: State::Done { unseen: false },
                age: None,
                message: None,
                pane_title: None,
                progress: None,
                running: false,
                bell: false,
                shown: true,
                muted: false,
                highlighted: false,
                tools: false,
                background: false,
                word: None,
                wake: None,
                section: Section::Ready,
            },
        }
    }

    fn entry(index: usize, delegate: bool, helpers: Helpers) -> Entry {
        Entry {
            index,
            delegate,
            helpers,
        }
    }

    fn shown(rows: &[Listed], on_screen: &str, open: &str) -> Vec<Entry> {
        arrange(
            rows,
            |l| l.terminal.session == on_screen,
            |l| l.terminal.session == open,
        )
    }

    #[test]
    fn helpers_fold_into_the_root_of_their_chain_at_the_familys_newest_place() {
        // a, the newest, was opened by b, which c opened; d stands alone.
        let rows = [
            row("a", None, Some("b")),
            row("d", None, None),
            row("b", None, Some("c")),
            row("c", None, None),
        ];
        assert_eq!(
            shown(&rows, "", ""),
            [
                entry(3, false, Helpers::Folded),
                entry(1, false, Helpers::None),
            ]
        );
        // The helper on screen stays in sight a step in while the rest stay folded.
        assert_eq!(
            shown(&rows, "b", "")[..2],
            [
                entry(3, false, Helpers::Folded),
                entry(2, true, Helpers::None),
            ]
        );
        // Opened, the agent lists every helper, newest first.
        assert_eq!(
            shown(&rows, "", "c")[..3],
            [
                entry(3, false, Helpers::Open),
                entry(0, true, Helpers::None),
                entry(2, true, Helpers::None),
            ]
        );
        // Every row is listed once, with the folded ones under their agent.
        let all: Vec<usize> = shown(&rows, "", "c").iter().map(|e| e.index).collect();
        assert_eq!(all, [3, 0, 2, 1]);
    }

    #[test]
    fn a_family_can_span_all_activity_states() {
        let mut rows = [
            row("a", None, Some("b")),
            row("b", None, Some("c")),
            row("c", None, None),
        ];
        rows[0].terminal.section = Section::NeedsYou;
        rows[1].terminal.section = Section::Running;
        assert_eq!(roots(&rows), [2, 2, 2]);
        assert!(shown(&[], "", "").is_empty());
    }

    #[test]
    fn an_opener_outside_the_section_or_in_a_circle_ends_the_chain() {
        let rows = [
            row("a", None, Some("elsewhere")),
            row("b", None, Some("c")),
            row("c", None, Some("b")),
        ];
        assert_eq!(
            shown(&rows, "", ""),
            [
                entry(0, false, Helpers::None),
                entry(1, false, Helpers::Folded),
            ]
        );
    }

    #[test]
    fn an_opener_only_links_tabs_on_its_own_host() {
        let mut rows = [row("a", None, Some("b")), row("b", None, None)];
        rows[1].host = 1;
        assert_eq!(shown(&rows, "", "").len(), 2);
    }
}
