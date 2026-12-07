//! How the list by state arranges a section's terminals. A terminal that another terminal's
//! agent opened is that agent's helper: it folds into the agent at the root of its chain, which
//! takes the family's newest place, as a count after its title. The families group by their
//! repository, at the place of the repository's newest; a repository of one family names it
//! after its title instead.
use super::terminals::Listed;
use std::collections::HashMap;

/// A terminal as its section shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its place in the section's rows.
    pub index: usize,
    /// Steps in from the list's edge: one under its repository's name, one under its agent.
    pub depth: u8,
    /// The helpers its row stands for, when it is an agent that opened some here.
    pub helpers: Helpers,
    /// Its repository after its title, where no other terminal of it is in the section.
    pub suffix: Option<String>,
}

/// An agent's helpers in its section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Helpers {
    /// It opened none here, or the only ones are on screen under it.
    #[default]
    None,
    /// This many are folded into its row.
    Folded(usize),
    /// The person opened its row: all this many are listed under it.
    Open(usize),
}

/// An agent at the root of an opener chain, and the helpers in its chain, by row.
type Family = (usize, Vec<usize>);

/// A section's next part, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// An agent, or a terminal of its own, and its helpers listed under it.
    Alone(Vec<Entry>),
    /// A repository's terminals under its name.
    Repo { name: String, entries: Vec<Entry> },
}

/// A section's `rows` (newest first) as the list shows them. Helpers fold into their agent
/// when `fold`; Needs you doesn't, since each of its terminals waits for the person. `on_screen`
/// is the terminal on screen, which stays in sight under its agent; `open` an agent whose
/// helpers the person listed.
pub fn arrange(
    rows: &[Listed],
    fold: bool,
    on_screen: impl Fn(&Listed) -> bool,
    open: impl Fn(&Listed) -> bool,
) -> Vec<Part> {
    let families = if fold {
        families(rows)
    } else {
        (0..rows.len()).map(|i| (i, Vec::new())).collect()
    };
    // Families by repository, each repository at its newest family's place.
    let mut groups: Vec<(Option<&str>, Vec<Family>)> = Vec::new();
    for (root, members) in families {
        let repo = rows[root].terminal.facts.repo.as_deref();
        match groups
            .iter_mut()
            .find(|(r, _)| repo.is_some() && *r == repo)
        {
            Some((_, families)) => families.push((root, members)),
            None => groups.push((repo, vec![(root, members)])),
        }
    }
    let family = |(root, members): Family, depth: u8, suffix: Option<&str>| {
        let alone = members.is_empty();
        let (shown, helpers) = if alone {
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
            (
                shown,
                if folded > 0 {
                    Helpers::Folded(folded)
                } else {
                    Helpers::None
                },
            )
        };
        // Helpers share their agent's repository, so it names it only alone.
        let suffix = suffix.filter(|_| alone).map(str::to_owned);
        std::iter::once(Entry {
            index: root,
            depth,
            helpers,
            suffix,
        })
        .chain(shown.into_iter().map(|index| Entry {
            index,
            depth: depth + 1,
            helpers: Helpers::None,
            suffix: None,
        }))
        .collect::<Vec<_>>()
    };
    groups
        .into_iter()
        .map(|(repo, mut families)| match repo {
            Some(name) if families.len() > 1 => Part::Repo {
                name: name.to_owned(),
                entries: families
                    .into_iter()
                    .flat_map(|f| family(f, 1, None))
                    .collect(),
            },
            _ => Part::Alone(family(families.remove(0), 0, repo)),
        })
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
pub fn order(parts: &[Part]) -> impl Iterator<Item = &Entry> {
    parts.iter().flat_map(|part| match part {
        Part::Alone(entries) | Part::Repo { entries, .. } => entries.iter(),
    })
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
                background: false,
                word: None,
                section: Section::Done,
            },
        }
    }

    fn entry(index: usize, depth: u8, helpers: Helpers, suffix: Option<&str>) -> Entry {
        Entry {
            index,
            depth,
            helpers,
            suffix: suffix.map(Into::into),
        }
    }

    fn shown(rows: &[Listed], on_screen: &str, open: &str) -> Vec<Part> {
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
                Part::Alone(vec![entry(3, 0, Helpers::Folded(2), None)]),
                Part::Alone(vec![entry(1, 0, Helpers::None, None)]),
            ]
        );
        // The helper on screen stays in sight a step in, and leaves the count.
        assert_eq!(
            shown(&rows, "b", "")[0],
            Part::Alone(vec![
                entry(3, 0, Helpers::Folded(1), None),
                entry(2, 1, Helpers::None, None),
            ])
        );
        // Opened, the agent lists every helper, newest first.
        assert_eq!(
            shown(&rows, "", "c")[0],
            Part::Alone(vec![
                entry(3, 0, Helpers::Open(2), None),
                entry(0, 1, Helpers::None, None),
                entry(2, 1, Helpers::None, None),
            ])
        );
        // Every row is listed once, with the folded ones under their agent.
        let all: Vec<usize> = order(&shown(&rows, "", "c")).map(|e| e.index).collect();
        assert_eq!(all, [3, 0, 2, 1]);
    }

    #[test]
    fn under_needs_you_every_helper_keeps_its_own_row() {
        let rows = [row("a", None, Some("b")), row("b", None, None)];
        assert_eq!(
            arrange(&rows, false, |_| false, |_| false),
            [
                Part::Alone(vec![entry(0, 0, Helpers::None, None)]),
                Part::Alone(vec![entry(1, 0, Helpers::None, None)]),
            ]
        );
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
                Part::Alone(vec![entry(0, 0, Helpers::None, None)]),
                Part::Alone(vec![entry(1, 0, Helpers::Folded(1), None)]),
            ]
        );
    }

    #[test]
    fn repositories_group_at_their_newest_place_and_one_alone_follows_its_title() {
        let rows = [
            row("x", Some("atlas"), None),
            row("y", None, None),
            row("w", Some("beacon"), None),
            row("z", Some("atlas"), None),
            // An agent with a helper names no repository, though it is alone in it.
            row("h", Some("cargo"), Some("v")),
            row("v", Some("cargo"), None),
        ];
        assert_eq!(
            shown(&rows, "", ""),
            [
                Part::Repo {
                    name: "atlas".into(),
                    entries: vec![
                        entry(0, 1, Helpers::None, None),
                        entry(3, 1, Helpers::None, None),
                    ],
                },
                Part::Alone(vec![entry(1, 0, Helpers::None, None)]),
                Part::Alone(vec![entry(2, 0, Helpers::None, Some("beacon"))]),
                Part::Alone(vec![entry(5, 0, Helpers::Folded(1), None)]),
            ]
        );
    }
}
