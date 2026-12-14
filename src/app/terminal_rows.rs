//! Each family takes its newest member’s place. Questions and failures always
//! keep their own rows, even when their parent is folded.
use super::terminals::Listed;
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
    fold: bool,
    on_screen: impl Fn(&Listed) -> bool,
    open: impl Fn(&Listed) -> bool,
) -> Vec<Entry> {
    if !fold {
        return (0..rows.len())
            .map(|index| Entry {
                index,
                delegate: false,
                helpers: Helpers::None,
            })
            .collect();
    }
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

/// Each family of `rows` as its root and its other members, in the order of each family's
/// newest member. A member's agent is the terminal one of whose panes its opener names; the
/// chain stops at a terminal whose opener isn't in the section, or where it runs in a circle,
/// whose newest member is then the root.
fn families(rows: &[Listed]) -> Vec<Family> {
    let by_block: HashMap<(usize, &str), usize> = rows
        .iter()
        .enumerate()
        .flat_map(|(i, l)| {
            l.terminal
                .blocks
                .iter()
                .map(move |b| ((l.host, b.as_str()), i))
        })
        .collect();
    let agent = |i: usize| {
        rows[i]
            .terminal
            .facts
            .opener
            .as_deref()
            .and_then(|b| by_block.get(&(rows[i].host, b)).copied())
            .filter(|&a| a != i)
    };
    let root = |start: usize| {
        let mut path = vec![start];
        let mut at = start;
        while let Some(next) = agent(at) {
            if let Some(seen) = path.iter().position(|&p| p == next) {
                return path[seen..].iter().copied().min().unwrap_or(next);
            }
            path.push(next);
            at = next;
        }
        at
    };
    let mut families: Vec<Family> = Vec::new();
    for i in 0..rows.len() {
        let r = root(i);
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
                progress: None,
                running: false,
                bell: false,
                shown: true,
                muted: false,
                highlighted: false,
                background: false,
                word: None,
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
            true,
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
    fn under_needs_you_every_helper_keeps_its_own_row() {
        // Newest first, even where a repository's oldest would join its newest.
        let rows = [
            row("a", Some("atlas"), Some("b")),
            row("b", Some("beacon"), None),
            row("c", Some("atlas"), None),
        ];
        assert_eq!(
            arrange(&rows, false, |_| false, |_| false),
            [
                entry(0, false, Helpers::None),
                entry(1, false, Helpers::None),
                entry(2, false, Helpers::None),
            ]
        );
        assert_eq!(arrange(&[], false, |_| false, |_| false), []);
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
