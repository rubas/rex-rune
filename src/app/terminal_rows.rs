//! How the list by state arranges a section's terminals. A terminal that another terminal's
//! agent opened is that agent's delegate: it folds into the agent at the root of its chain,
//! which takes the family's newest place and counts it after its title. The families then
//! group: each repository of two or more under its label, in the order of its newest terminal,
//! then the ones no label names (no repository, or the only family of theirs).
use super::terminals::Listed;
use std::collections::HashMap;

/// A terminal as its section shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its place in the section's rows.
    pub index: usize,
    /// A delegate listed under its agent, a step in.
    pub delegate: bool,
    /// The delegates its row stands for, when it is an agent that opened some here.
    pub helpers: Helpers,
}

/// An agent's delegates in its section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Helpers {
    /// It opened none here, or the only ones are on screen under it.
    #[default]
    None,
    /// This many fold into its row.
    Folded(usize),
    /// The one on screen is listed under it, and this many more fold into its row.
    More(usize),
    /// The person opened its row: all this many are listed under it.
    Open(usize),
}

/// An agent at the root of an opener chain, and the delegates in its chain, by row.
type Family = (usize, Vec<usize>);

/// A section's terminals under one label, or the ones before the first label under none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// The repository its label names.
    pub label: Option<String>,
    pub entries: Vec<Entry>,
}

/// A section's `rows` (newest first) as the list shows them. Delegates fold into their agent
/// and families group by repository when `fold`; Needs you does neither, since each of its
/// terminals waits for the person: its rows stay newest first under no label. `on_screen` is
/// the terminal on screen, which stays in sight under its agent; `open` an agent whose
/// delegates the person listed.
pub fn arrange(
    rows: &[Listed],
    fold: bool,
    on_screen: impl Fn(&Listed) -> bool,
    open: impl Fn(&Listed) -> bool,
) -> Vec<Group> {
    if !fold {
        return (!rows.is_empty())
            .then(|| Group {
                label: None,
                entries: (0..rows.len())
                    .map(|index| Entry {
                        index,
                        delegate: false,
                        helpers: Helpers::None,
                    })
                    .collect(),
            })
            .into_iter()
            .collect();
    }
    // Families by repository, each repository at its newest family's place.
    let mut repos: Vec<(Option<&str>, Vec<Family>)> = Vec::new();
    for (root, members) in families(rows) {
        let repo = rows[root].terminal.facts.repo.as_deref();
        match repos.iter_mut().find(|(r, _)| repo.is_some() && *r == repo) {
            Some((_, families)) => families.push((root, members)),
            None => repos.push((repo, vec![(root, members)])),
        }
    }
    let family = |(root, members): Family| {
        let (shown, helpers) = if members.is_empty() {
            (Vec::new(), Helpers::None)
        } else if open(&rows[root]) {
            let n = members.len();
            (members, Helpers::Open(n))
        } else {
            let shown: Vec<usize> = members
                .iter()
                .copied()
                .filter(|&m| on_screen(&rows[m]))
                .collect();
            let folded = members.len() - shown.len();
            let helpers = match (folded, shown.is_empty()) {
                (0, _) => Helpers::None,
                (n, true) => Helpers::Folded(n),
                (n, false) => Helpers::More(n),
            };
            (shown, helpers)
        };
        std::iter::once(Entry {
            index: root,
            delegate: false,
            helpers,
        })
        .chain(shown.into_iter().map(|index| Entry {
            index,
            delegate: true,
            helpers: Helpers::None,
        }))
        .collect::<Vec<_>>()
    };
    let (loose, labelled): (Vec<_>, Vec<_>) = repos
        .into_iter()
        .partition(|(repo, families)| repo.is_none() || families.len() == 1);
    let loose: Vec<Entry> = loose
        .into_iter()
        .flat_map(|(_, families)| families.into_iter().flat_map(family))
        .collect();
    labelled
        .into_iter()
        .map(|(repo, families)| Group {
            label: repo.map(str::to_owned),
            entries: families.into_iter().flat_map(family).collect(),
        })
        .chain((!loose.is_empty()).then_some(Group {
            label: None,
            entries: loose,
        }))
        .collect()
}

/// Each family of `rows` as its root and its other members, in the order of each family's
/// newest member. A member's agent is the terminal one of whose panes its opener names; the
/// chain stops at a terminal whose opener isn't in the section, or where it runs in a circle,
/// whose newest member is then the root.
fn families(rows: &[Listed]) -> Vec<Family> {
    let by_block: HashMap<&str, usize> = rows
        .iter()
        .enumerate()
        .flat_map(|(i, l)| l.terminal.blocks.iter().map(move |b| (b.as_str(), i)))
        .collect();
    let agent = |i: usize| {
        rows[i]
            .terminal
            .facts
            .opener
            .as_deref()
            .and_then(|b| by_block.get(b).copied())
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

/// The terminals the list shows, in its order.
pub fn order(groups: &[Group]) -> impl Iterator<Item = &Entry> {
    groups.iter().flat_map(|g| g.entries.iter())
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
                section: Section::Done,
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

    fn loose(entries: Vec<Entry>) -> Group {
        Group {
            label: None,
            entries,
        }
    }

    fn shown(rows: &[Listed], on_screen: &str, open: &str) -> Vec<Group> {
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
            [loose(vec![
                entry(3, false, Helpers::Folded(2)),
                entry(1, false, Helpers::None),
            ])]
        );
        // The helper on screen stays in sight a step in, and the count says how many more
        // fold into its agent.
        assert_eq!(
            shown(&rows, "b", "")[0].entries[..2],
            [
                entry(3, false, Helpers::More(1)),
                entry(2, true, Helpers::None),
            ]
        );
        // Opened, the agent lists every helper, newest first.
        assert_eq!(
            shown(&rows, "", "c")[0].entries[..3],
            [
                entry(3, false, Helpers::Open(2)),
                entry(0, true, Helpers::None),
                entry(2, true, Helpers::None),
            ]
        );
        // Every row is listed once, with the folded ones under their agent.
        let all: Vec<usize> = order(&shown(&rows, "", "c")).map(|e| e.index).collect();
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
            [loose(vec![
                entry(0, false, Helpers::None),
                entry(1, false, Helpers::None),
                entry(2, false, Helpers::None),
            ])]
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
            [loose(vec![
                entry(0, false, Helpers::None),
                entry(1, false, Helpers::Folded(1)),
            ])]
        );
    }

    #[test]
    fn each_repository_at_its_newest_place_then_the_terminals_no_label_names() {
        let rows = [
            row("x", Some("atlas"), None),
            row("y", None, None),
            row("w", Some("beacon"), None),
            row("z", Some("atlas"), None),
            // An agent alone in its repository names it, its helper folded into it.
            row("h", Some("cargo"), Some("v")),
            row("v", Some("cargo"), None),
            row("u", Some("delta"), None),
            row("t", Some("delta"), None),
        ];
        assert_eq!(
            shown(&rows, "", ""),
            [
                Group {
                    label: Some("atlas".into()),
                    entries: vec![
                        entry(0, false, Helpers::None),
                        entry(3, false, Helpers::None),
                    ],
                },
                Group {
                    label: Some("delta".into()),
                    entries: vec![
                        entry(6, false, Helpers::None),
                        entry(7, false, Helpers::None),
                    ],
                },
                loose(vec![
                    entry(1, false, Helpers::None),
                    entry(2, false, Helpers::None),
                    entry(5, false, Helpers::Folded(1)),
                ]),
            ]
        );
    }
}
