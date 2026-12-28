//! What Find a terminal finds by topic: the terminals that a command of the person's own
//! ([`rex_rune::topic_search`]) says fit the search, best first, each with the words that show
//! why. They come after the terminals found by name, so none of those moves when the answer
//! arrives. They go above the matching lines, or below them once he moved to one.
use crate::app::{
    panel::{Entry, Intent, Panel, PanelKind},
    project_icons,
    terminal_list::Group,
    terminals::Listed,
    workspace::{HostId, Workspace},
};
use rex_rune::topic_search::{Answer, Found, Outcome, Question, Terminal};
use std::{ops::Range, time::Instant};

/// Fewer letters say no topic.
const MIN_SEARCH: usize = 3;
/// How many terminals it shows.
const SHOWN: usize = 5;
/// The heading the terminals are listed under.
pub const GROUP: &str = "Related";
/// What the list says while it waits for the command, and when that failed.
pub const LOOKING: &str = "Searching by topic…";
pub const FAILED: &str = "Topic search failed.";

/// The search the list asked for last, and what came of it.
pub struct Topics {
    pub(in crate::app) id: u64,
    search: String,
    /// None until the command answers.
    outcome: Option<Outcome>,
    /// He was on a matching line when they came, so they go below the lines.
    pub(in crate::app) below_lines: bool,
}

fn id(host: HostId, window: &str) -> String {
    format!("{}:{window}", host.0)
}

/// The words of `search` that a word of `text` starts with, in either case.
fn marks(search: &str, text: &str) -> Vec<Range<usize>> {
    let folded = text.to_ascii_lowercase();
    let search = search.to_ascii_lowercase();
    let mut found = Vec::new();
    for word in search.split_whitespace().filter(|w| w.len() >= MIN_SEARCH) {
        found.extend(
            folded
                .match_indices(word)
                .filter(|(at, _)| !folded[..*at].ends_with(char::is_alphanumeric))
                .map(|(at, word)| at..at + word.len()),
        );
    }
    rex_rune::fuzzy::merge_ranges(found)
}

impl Workspace {
    fn topics(&self) -> Option<&Topics> {
        self.panel.as_ref()?.topics.as_ref()
    }

    /// The search changed: what the one before it found goes, and the command gets this one.
    pub(in crate::app) fn ask_topics(&mut self) {
        let search = self.query();
        let Some(panel) = &mut self.panel else { return };
        let Some(command) = &mut self.topic_search else {
            return;
        };
        if !matches!(panel.kind, PanelKind::Terminals)
            || panel.topics.as_ref().is_some_and(|t| t.search == search)
        {
            return;
        }
        if panel.topics.take().is_some() {
            command.stop();
        }
        if search.chars().count() < MIN_SEARCH {
            return;
        }
        let terminals = self
            .sidebar_sections(Instant::now())
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .map(|Listed { host, terminal: t }| Terminal {
                id: id(self.hosts[host].id, &t.window),
                repo: t.facts.repo.clone().unwrap_or_else(|| {
                    let session = self.session_label(host, &t.session);
                    project_icons::project_key(t.folder.as_deref(), &session, &t.name)
                }),
                machine: self.settings.hosts[host].label.clone(),
                message: t.description().map(str::to_owned),
                blocks: t.blocks,
                title: t.name,
            })
            .collect();
        let question = Question {
            search: search.clone(),
            terminals,
        };
        let id = self.topic_search.as_mut().unwrap().ask(question);
        self.panel.as_mut().unwrap().topics = Some(Topics {
            id,
            search,
            outcome: None,
            below_lines: false,
        });
    }

    /// The command answered. An answer to an earlier search changes nothing.
    pub(in crate::app) fn topics_answered(&mut self, id: u64, outcome: Outcome) {
        if self.topics().is_none_or(|t| t.id != id) {
            return;
        }
        let entries = self.entries();
        let first_line = entries.iter().position(|e| e.text_match.is_some());
        let below_lines = first_line
            .zip(self.highlighted_row(&entries))
            // The first row of all is lit without a move of his.
            .is_some_and(|(line, at)| at >= line && at > 0);
        let topics = self.panel.as_mut().and_then(|p| p.topics.as_mut()).unwrap();
        topics.outcome = Some(outcome);
        topics.below_lines = below_lines;
        self.restore_row_selection();
    }

    /// The list is gone, so nobody waits for its answer.
    pub(in crate::app) fn stop_topics(&mut self, panel: &Panel) {
        if panel.topics.is_some()
            && let Some(command) = &mut self.topic_search
        {
            command.stop();
        }
    }

    /// The terminals that fit `query` by topic and aren't in `entries` yet.
    pub(in crate::app) fn topic_entries(
        &self,
        query: &str,
        listed: &[(Group, Listed)],
        entries: &[Entry],
        now: Instant,
    ) -> Vec<Entry> {
        let Some(Topics {
            search,
            outcome: Some(Ok(Answer {
                terminals: found, ..
            })),
            ..
        }) = self.topics()
        else {
            return Vec::new();
        };
        if search != query {
            return Vec::new();
        }
        let named = |host: HostId, window: &str| {
            entries.iter().any(|e| {
                matches!(&e.action, Intent::ActivityTab(t)
                    if t.host == host && t.window.as_deref() == Some(window))
            })
        };
        let row = |Found {
                       id: found, reason, ..
                   }: &Found| {
            let (_, Listed { host, terminal }) = listed
                .iter()
                .find(|(_, l)| id(self.hosts[l.host].id, &l.terminal.window) == *found)?;
            let host_id = self.hosts[*host].id;
            if named(host_id, &terminal.window) {
                return None;
            }
            let reason = reason.as_deref().and_then(|r| r.trim().lines().next());
            let mut entry = self.terminal_entry(GROUP, *host, terminal, reason, now);
            entry.id = Some(format!("topic:{found}").into());
            if let Some(shown) = &mut entry.activity {
                shown.marks = marks(search, &shown.place);
            }
            Some(entry)
        };
        found.iter().filter_map(row).take(SHOWN).collect()
    }

    /// Whether the terminals found by topic go below the matching lines.
    pub(in crate::app) fn topics_below_lines(&self) -> bool {
        self.topics().is_some_and(|t| t.below_lines)
    }

    /// What the list says under its rows: what it still reads or couldn't read, and how the
    /// search by topic goes, unless it is done and has nothing to say.
    pub(in crate::app) fn search_coverage(&self) -> Option<String> {
        let texts = self.text_coverage();
        let topics = match self.topics().map(|t| &t.outcome) {
            None => None,
            Some(None) => return texts.or_else(|| Some(LOOKING.into())),
            Some(Some(Err(()))) => Some(FAILED),
            Some(Some(Ok(answer))) => answer.note.as_deref().and_then(|n| n.trim().lines().next()),
        };
        let lines: Vec<&str> = texts.as_deref().into_iter().chain(topics).collect();
        (!lines.is_empty()).then(|| lines.join(" "))
    }

    /// Whether more rows can still come for this search.
    pub(in crate::app) fn still_searching(&self) -> bool {
        self.text_reading() || self.topics().is_some_and(|t| t.outcome.is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::marks;

    #[test]
    fn words_are_marked_where_a_word_starts() {
        let marked = |search, text: &'static str| -> Vec<&str> {
            marks(search, text).into_iter().map(|r| &text[r]).collect()
        };
        assert_eq!(
            marked(
                "iphone design",
                "laptop · The iPhone app, redesigned: Designs"
            ),
            ["iPhone", "Design"]
        );
        assert!(marked("bettwäsche", "Bezüge für die Decke").is_empty());
        assert!(marked("to do", "to do it").is_empty());
    }
}
