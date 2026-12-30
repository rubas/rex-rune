//! What a program says about itself in records that report no state: its title, model, folder.
use super::*;
use crate::connection::HostModel;
use std::collections::BTreeMap;

/// The id under which a program tells this client about itself, in idle records that say no
/// state: `rex-rune/model`, `rex-rune/repo`, `rex-rune/github`, `rex-rune/opener`, `rex-rune/title`,
/// `rex-rune/voice`, `rex-rune/phone` and `rex-rune/rest`, each with its value as the record's title. A program reports them as it
/// reports its status (OSC 7501), and may change them at any time.
pub const FACTS: &str = "rex-rune";

/// Whether record `id` is one of the [`FACTS`], which are never a status.
pub fn is_fact(id: &str) -> bool {
    id.split('/').next() == Some(FACTS)
}

/// A pane's status records, without its [`FACTS`]. An agent reports Working for as long as a
/// shell of it runs, also a dev server after its last word. Once it says its turn is over
/// ([`Rest`]), its Working records no longer count; those of another program in the pane do.
pub fn statuses(records: &BTreeMap<String, StatusRecord>) -> impl Iterator<Item = &StatusRecord> {
    let over = records.get(REST).map(|rest| rest.owner);
    records
        .iter()
        .filter(move |(id, record)| {
            let left = record.state == ProgramState::Working && over == Some(record.owner);
            !is_fact(id) && !left
        })
        .map(|(_, record)| record)
}

/// Whether the agent in a pane goes on working beside what it asks, such as with subagents after
/// a turn that ended with a question. It says of itself, in the record without an id, that it
/// works, and asks in a record of its own beside it. One that needs a permission or a sign-in is
/// stuck, whichever record says so.
///
/// TODO(revert: with the next change to `ios/bridge`): Only an older iPhone app reads this, as
/// `beside`. It kept such a question under Running.
pub fn asks_beside_work(records: &BTreeMap<String, StatusRecord>) -> bool {
    let own = records.get("").filter(|r| r.state == ProgramState::Working);
    let mut asks = statuses(records)
        .filter(|r| r.state == ProgramState::Blocked)
        .peekable();
    own.is_some_and(|own| statuses(records).any(|r| std::ptr::eq(own, r)))
        && asks.peek().is_some()
        && asks.all(|r| !matches!(r.kind, Some(BlockedKind::Permission | BlockedKind::Auth)))
}

/// What an agent whose turn is over says of it: `finished` when its reply is a result to read,
/// and `working` or `watching` for what it left running, separated by a space.
const REST: &str = "rex-rune/rest";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rest {
    pub finished: bool,
    pub left: Option<Left>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    Working,
    /// It only waits for something outside, such as a message.
    Watching,
}

impl Rest {
    fn parse(value: &str) -> Self {
        let says = |word| value.split(' ').any(|w| w == word);
        Self {
            finished: says("finished"),
            left: if says("working") {
                Some(Left::Working)
            } else {
                says("watching").then_some(Left::Watching)
            },
        }
    }
}

/// What the program in a pane says about itself ([`FACTS`]), for the list by state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// The model its agent runs on, as it should read: `opus`.
    pub model: Option<String>,
    /// The repository its folder belongs to, a worktree counted as its repository.
    pub repo: Option<String>,
    /// GitHub slug and optional branch and PR, reported together by the pane.
    pub github: Option<String>,
    /// The block of the agent that opened its terminal.
    pub opener: Option<String>,
    /// Its agent's own title for its work, such as a conversation's.
    pub title: Option<String>,
    /// He started it by voice, or as a typed task without choosing a project.
    pub voice: bool,
    /// He started it from his iPhone or his watch.
    pub phone: bool,
    /// Its agent's turn is over.
    pub rest: Option<Rest>,
}

impl Facts {
    /// The facts in a pane's `records`, from programs still running in it: a record reported
    /// while another process was in the pane's foreground speaks for a program that has ended
    /// when that process is gone from the foreground chain (`foreground`, foreground first).
    /// Without a chain, or a record without an owner, nothing says it ended.
    pub fn of(records: &BTreeMap<String, StatusRecord>, foreground: Option<&[u64]>) -> Self {
        let mut facts = Self::default();
        for (id, record) in records {
            let Some(name) = id.strip_prefix(FACTS).and_then(|n| n.strip_prefix('/')) else {
                continue;
            };
            let ended = record
                .owner
                .zip(foreground)
                .is_some_and(|(owner, chain)| !chain.contains(&owner));
            if ended {
                continue;
            }
            let slot = match name {
                "model" => &mut facts.model,
                "repo" => &mut facts.repo,
                "github" => &mut facts.github,
                "opener" => &mut facts.opener,
                "title" => &mut facts.title,
                "voice" => {
                    facts.voice = true;
                    continue;
                }
                "phone" => {
                    facts.phone = true;
                    continue;
                }
                "rest" => {
                    facts.rest = record.title.as_deref().map(Rest::parse);
                    continue;
                }
                _ => continue,
            };
            *slot = record.title.clone();
        }
        facts
    }
}

/// Whether a server `process` reply has the shell itself in the foreground, running no
/// program.
pub fn shell_in_foreground(process: &Value) -> bool {
    let pid = |p: &Value| p["pid"].as_u64();
    shell(process)
        .is_some_and(|shell| pid(shell).is_some() && pid(shell) == pid(&process["foreground"]))
}

/// The terminal's shell in a server `process` reply: its child. macOS wraps the shell in
/// login; use the process just below it only when the ancestry is available.
pub(super) fn shell(process: &Value) -> Option<&Value> {
    let child = &process["child"];
    if child["name"] != "login" {
        return Some(child);
    }
    let shell = match process["ancestors"].as_array().map(Vec::as_slice) {
        Some([.., below, _login]) => below,
        Some([_login]) => &process["foreground"],
        _ => return None,
    };
    (shell["name"] != "login").then_some(shell)
}

impl StatusRecord {
    pub fn reports_work(&self, id: &str) -> bool {
        self.live && self.state == ProgramState::Working && !is_fact(id)
    }
}

impl TerminalProgress {
    pub fn running(self) -> bool {
        matches!(self, Self::Set(_) | Self::Indeterminate)
    }
}

impl HostModel {
    /// What the program in `block` says about itself.
    pub fn facts(&self, block: &str) -> Facts {
        self.activity
            .get(block)
            .map_or_else(Default::default, |records| {
                Facts::of(records, self.foreground.get(block).map(Vec::as_slice))
            })
    }

    /// The report of the result that the agent in `block` leaves beside what still runs. Until the pane's processes are read, the agent may have ended since.
    pub fn result(&self, block: &str) -> Option<&StatusRecord> {
        self.foreground.get(block)?;
        self.facts(block).rest.filter(|rest| rest.finished)?;
        self.activity.get(block)?.get(REST)
    }

    /// The report of the agent or program in `block` that is done with everything.
    pub fn done(&self, block: &str) -> Option<&StatusRecord> {
        let records = self.activity.get(block)?;
        statuses(records)
            .max_by_key(|&r| (r.state, r.stamp.as_ref()))
            .filter(|r| r.state == ProgramState::Done)
    }
}
