//! Every terminal (Rex tab) of every session on a host, as a terminal row tells it: what
//! it is called, the folder and the program of its pane in front, what its programs say and
//! for how long. Sessions this client never opened are included: the connection reads their
//! layouts, statuses, titles and processes once and live reports keep them current. Built
//! only from what the connection and this window already know; it asks the server for
//! nothing and marks nothing seen.
//!
//! The sidebar's list by state (By state tab position) sorts them into [`Section`]s. A host's
//! background work runs in its session labelled [`BACKGROUND`]: its terminals sit in their own
//! section at the bottom, unless they need the person.
use super::{
    activity::{
        PaneProgram, TabActivity, default_title, focused_block, own_name, tab_activity, tab_word,
    },
    workspace::Workspace,
};
use rex_rune::connection::{
    HostModel,
    activity::{BlockedKind, Facts, ProgramState, TerminalProgress, time::Age},
};
use std::{
    borrow::Cow,
    time::{Duration, Instant},
};

/// How long a terminal that stopped running stays in Running: an agent can end one run
/// moments before it starts the next, and the row shouldn't jump away and back.
pub const RUNNING_HOLD: Duration = Duration::from_secs(2);

/// The label of the session that holds a host's background work, such as agents a job starts
/// and long-running watchers. Move to Background sends a tab to the first such session, and
/// creates it when the host has none.
pub const BACKGROUND: &str = "background";

/// Whether `session` on this host is labelled [`BACKGROUND`].
pub fn in_background(model: &HostModel, session: &str) -> bool {
    model
        .sessions
        .iter()
        .any(|s| s.session_id == session && s.label == BACKGROUND)
}

/// What a terminal's programs say, folded over its panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// A program waits for the person, and says for what when it can.
    NeedsYou(Option<BlockedKind>),
    Error,
    Working,
    /// A program finished. Unseen while it finished out of sight and the terminal has not
    /// been in front since; a Done read back on connecting is not news, so not unseen.
    Done {
        unseen: bool,
    },
    Idle,
}

impl State {
    /// A tab's folded activity, and whether its finish is unseen ([`Workspace::unseen_on`]).
    pub fn of(activity: &TabActivity, unseen: bool) -> Self {
        match activity.state {
            ProgramState::Blocked => Self::NeedsYou(activity.kind),
            ProgramState::Error => Self::Error,
            ProgramState::Working => Self::Working,
            // A program that finished leaves a Done record or none at all: both latch.
            _ if unseen => Self::Done { unseen: true },
            ProgramState::Done => Self::Done { unseen: false },
            ProgramState::Idle => Self::Idle,
        }
    }

    /// The state the tab's clock times ([`Workspace::tab_clock`]).
    pub(super) fn timed(self) -> ProgramState {
        match self {
            Self::NeedsYou(_) => ProgramState::Blocked,
            Self::Error => ProgramState::Error,
            Self::Working => ProgramState::Working,
            Self::Done { .. } => ProgramState::Done,
            Self::Idle => ProgramState::Idle,
        }
    }
}

/// Whether a tab's programs run: a progress bar that isn't paused or failed, or without
/// one, a program that reports Working. A paused bar wins over Working, as the tab's word
/// says Paused then.
pub fn running(activity: &TabActivity) -> bool {
    match activity.progress {
        Some(TerminalProgress::Set(_) | TerminalProgress::Indeterminate) => true,
        Some(TerminalProgress::Paused(_) | TerminalProgress::Error(_)) => false,
        None => activity.state == ProgramState::Working,
    }
}

/// Ready collects quiet terminals, new results and paused work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    NeedsYou,
    Ready,
    Running,
    Background,
}

impl Section {
    pub const ALL: [Self; 4] = [Self::NeedsYou, Self::Ready, Self::Running, Self::Background];

    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Ready => "Ready",
            Self::Running => "Running",
            Self::Background => "Background",
        }
    }

    /// Where a terminal goes: a background terminal sits in Background unless it needs the
    /// person. Automated viewers stay in Background until their caller is known.
    pub fn of(terminal: &Terminal, held: bool) -> Self {
        match Self::by_activity(terminal, held) {
            _ if terminal.automated => Self::Background,
            Self::NeedsYou => Self::NeedsYou,
            _ if terminal.background => Self::Background,
            section => section,
        }
    }

    /// Trouble, a question or an unseen bell needs the person, a paused or failed progress bar
    /// says so, and one that stopped running less than [`RUNNING_HOLD`] ago (`held`) stays
    /// in Running. A terminal whose activity isn't shown (muted, or Activity in tabs off) is
    /// Ready, whatever its programs do.
    fn by_activity(terminal: &Terminal, held: bool) -> Self {
        use TerminalProgress::{Error, Paused};
        if !terminal.shown {
            return Self::Ready;
        }
        match terminal.state {
            State::NeedsYou(_) | State::Error => Self::NeedsYou,
            _ if terminal.bell || matches!(terminal.progress, Some(Error(_))) => Self::NeedsYou,
            _ if matches!(terminal.progress, Some(Paused(_))) => Self::Ready,
            State::Working => Self::Running,
            _ if terminal.running || held => Self::Running,
            State::Done { .. } | State::Idle => Self::Ready,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Terminal {
    pub session: String,
    pub window: String,
    /// What it is called: its name of its own, else its pane's title ([`tab_name`]); where that
    /// says only where a shell runs (`me@laptop:~`) or names only the model, its agent's own
    /// title for its work.
    pub name: String,
    /// What the program in its pane in front says about itself.
    pub facts: Facts,
    /// An automated viewer whose result goes back to the invoking agent.
    pub automated: bool,
    /// Its panes, for the terminals their agents opened ([`Facts::opener`]).
    pub blocks: Vec<String>,
    /// The folder of its pane in front, short: `~/src/app`, `…/deep/folder`.
    pub folder: Option<String>,
    /// What runs in its pane in front, for the icon.
    pub program: PaneProgram,
    pub state: State,
    /// How long it has been in `state`, when this client knows.
    pub age: Option<Age>,
    /// What its program says: the deciding record's message, else its title.
    pub message: Option<String>,
    /// Its OSC 9;4 progress across its panes.
    pub progress: Option<TerminalProgress>,
    /// Its programs run ([`running`]).
    pub running: bool,
    /// Its bell rang while it was out of sight.
    pub bell: bool,
    /// It shows its activity: Activity in tabs is on and it isn't muted.
    pub shown: bool,
    pub muted: bool,
    /// The person highlighted it: it stays in its section and place, and stands out there.
    pub highlighted: bool,
    /// Its session is labelled [`BACKGROUND`].
    pub background: bool,
    /// The word its tab shows after its name, and its colour ([`tab_word`]).
    pub word: Option<(Cow<'static, str>, u32)>,
    /// Where the list by state puts it now.
    pub section: Section,
}

impl Terminal {
    /// Its agent waits for the person: a question, a permission or a sign-in, listed under
    /// Needs you. Trouble, a bell or a failed progress bar there wait for no answer.
    pub fn waiting(&self) -> bool {
        self.section == Section::NeedsYou && matches!(self.state, State::NeedsYou(_))
    }
}

/// A terminal on host `host`, as the list by state shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub host: usize,
    pub terminal: Terminal,
}

/// The list's sections in order, without empty ones: in each, the newest change first by its
/// last update, the age the find field and the Activity list show; a terminal without one (a
/// plain shell) goes last, in Rex's own order.
pub fn by_state(mut terminals: Vec<Listed>, now: Instant) -> Vec<(Section, Vec<Listed>)> {
    // The caller handles a delegated run's result. Keep the actual status for
    // inspection, but group the viewer with its caller even after an error.
    if terminals.iter().any(|l| l.terminal.automated) {
        let roots = super::terminal_rows::roots(&terminals, |t| t.automated);
        for (i, root) in roots.into_iter().enumerate() {
            if i != root {
                terminals[i].terminal.section = terminals[root].terminal.section;
            }
        }
    }
    let mut sections = Section::ALL.map(|section| (section, Vec::new()));
    for listed in terminals {
        // ALL is in declaration order.
        sections[listed.terminal.section as usize].1.push(listed);
    }
    sections
        .into_iter()
        .filter(|(_, rows)| !rows.is_empty())
        .map(|(section, mut rows)| {
            // A short-lived viewer must not move its caller up the list.
            rows.sort_by_key(|l| {
                (
                    l.terminal.automated,
                    l.terminal.age.map_or(Duration::MAX, |a| a.elapsed(now)),
                )
            });
            (section, rows)
        })
        .collect()
}

/// Whether a tab's name only stands in for a title: the name of the model its agent runs on,
/// or, while the name is its pane's terminal title (`titled`) and not a label someone chose, a
/// shell's title, which says who runs it where (`me@pc:~/src`).
pub(super) fn stands_in(name: &str, titled: bool, model: Option<&str>) -> bool {
    let shell = titled
        && name.split_once('@').is_some_and(|(user, place)| {
            !user.is_empty()
                && !user.contains(char::is_whitespace)
                && place.split_once(':').is_some_and(|(host, _)| {
                    !host.is_empty() && !host.contains(char::is_whitespace)
                })
        });
    shell || model.is_some_and(|m| name.eq_ignore_ascii_case(m))
}

/// What a terminal's row is called: the tab's own name (`own`, a name someone chose or, under
/// a default label, its program's terminal title: `titled`), unless that only stands in for a
/// title ([`stands_in`]) and its agent gave one; while the tab has nothing but a default
/// label, its agent's title, else its session's name. A default label, such as the "Window
/// 6ec4a0f6" the server makes from the window's ID, never names a row: it tells terminals
/// apart by nothing a person knows them by.
pub(super) fn row_name(own: Option<String>, titled: bool, facts: &Facts, session: &str) -> String {
    match (own, &facts.title) {
        (Some(own), Some(title)) if stands_in(&own, titled, facts.model.as_deref()) => {
            title.clone()
        }
        (Some(own), _) => own,
        (None, Some(title)) => title.clone(),
        (None, None) if !session.is_empty() => session.to_owned(),
        (None, None) => "Terminal".to_owned(),
    }
}

impl Workspace {
    /// Host `index`'s terminals in server order: each session, then each of its tabs. A
    /// session whose layout is not known yet has none to show.
    pub fn terminals(&self, index: usize, now: Instant) -> Vec<Terminal> {
        let model = &self.hosts[index].model;
        let generated = self.generated_titles();
        let mut terminals = Vec::new();
        for session in &model.sessions {
            let Some(view) = model.views.get(&session.session_id) else {
                continue;
            };
            for window in &view.windows {
                let Some(id) = window.window_id.as_deref() else {
                    continue;
                };
                let activity = tab_activity(model, window);
                let unseen = self.unseen_on(index, id);
                let bell = self.bell_on(index, id);
                let state = State::of(&activity, unseen);
                let shown = self.tab_activity_shown(index, id);
                let front = focused_block(window);
                let facts = front.map(|b| model.facts(b)).unwrap_or_default();
                let titled = default_title(window);
                let name = row_name(
                    own_name(model, window, generated),
                    titled,
                    &facts,
                    &session.label,
                );
                let mut terminal = Terminal {
                    session: session.session_id.clone(),
                    window: id.to_owned(),
                    name,
                    blocks: window
                        .layers
                        .iter()
                        .flat_map(|l| &l.blocks)
                        .filter_map(|b| b.block_id.clone())
                        .collect(),
                    automated: activity.source.as_deref() == Some("delegate")
                        && !matches!(state, State::NeedsYou(_))
                        && facts.opener.is_some(),
                    facts,
                    folder: front.and_then(|b| model.directory_of(b)),
                    word: shown.then(|| tab_word(&activity, unseen, bell)).flatten(),
                    // The focused pane's, as the tab's activity has it.
                    program: PaneProgram {
                        name: activity.program.clone(),
                        executable: activity.executable.clone(),
                        script: activity.script.clone(),
                    },
                    state,
                    // A muted terminal, or any while Activity in tabs is off, says nothing: no
                    // message and no age, which would also order it among the others.
                    age: shown
                        .then(|| self.tab_clock(index, &session.session_id, id, state.timed(), now))
                        .flatten(),
                    running: running(&activity),
                    message: activity.msg.filter(|_| shown),
                    progress: activity.progress,
                    bell,
                    shown,
                    muted: self.tab_muted(index, id),
                    highlighted: self.tab_highlighted(index, id),
                    background: session.label == BACKGROUND,
                    section: Section::Ready,
                };
                // An opener in another pane of this tab is not a parent tab.
                if terminal
                    .facts
                    .opener
                    .as_ref()
                    .is_some_and(|b| terminal.blocks.contains(b))
                {
                    terminal.facts.opener = None;
                    terminal.automated = false;
                }
                terminal.section = Section::of(&terminal, self.running_held(index, id, now));
                // Running already shows the activity. Hide only a leading spinner
                // from a program title, keeping custom labels and the title itself intact.
                if terminal.section == Section::Running
                    && titled
                    && let Some(rest) = terminal
                        .name
                        .strip_prefix(['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'])
                        .and_then(|s| s.strip_prefix(' '))
                    && !rest.is_empty()
                    && front.and_then(|b| model.title(b)) == Some(terminal.name.as_str())
                {
                    terminal.name.drain(..terminal.name.len() - rest.len());
                }
                terminals.push(terminal);
            }
        }
        terminals
    }

    /// Every terminal of every connected host, by state ([`by_state`]). What a host said
    /// before its connection dropped is not news, so an offline host's terminals are left
    /// out.
    pub fn terminals_by_state(&self, now: Instant) -> Vec<(Section, Vec<Listed>)> {
        let listed = (0..self.hosts.len())
            .filter(|&host| self.hosts[host].model.connected)
            .flat_map(|host| {
                self.terminals(host, now)
                    .into_iter()
                    .map(move |terminal| Listed { host, terminal })
            })
            .collect();
        by_state(listed, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(title: Option<&str>, model: Option<&str>) -> Facts {
        Facts {
            title: title.map(Into::into),
            model: model.map(Into::into),
            ..Facts::default()
        }
    }

    #[test]
    fn a_row_takes_a_real_name_never_a_default_label() {
        // Only the server's "Window 6ec4a0f6", and no title yet or a stale one: the session's
        // name, else the agent's title.
        assert_eq!(
            row_name(None, true, &facts(None, None), "harbor-12-glare"),
            "harbor-12-glare"
        );
        assert_eq!(
            row_name(
                None,
                true,
                &facts(Some("Fix the glare"), None),
                "harbor-12-glare"
            ),
            "Fix the glare"
        );
        // A program's title, or a name someone chose, is the row's.
        assert_eq!(
            row_name(Some("cargo test".into()), true, &facts(None, None), "s"),
            "cargo test"
        );
        assert_eq!(
            row_name(Some("Build".into()), false, &facts(Some("Fix"), None), "s"),
            "Build"
        );
        // A shell's prompt or the model's name gives way to the agent's title.
        assert_eq!(
            row_name(
                Some("me@pc:~/src".into()),
                true,
                &facts(Some("Fix"), None),
                "s"
            ),
            "Fix"
        );
        assert_eq!(
            row_name(
                Some("opus".into()),
                false,
                &facts(Some("Fix"), Some("opus")),
                "s"
            ),
            "Fix"
        );
        assert_eq!(
            row_name(Some("me@pc:~/src".into()), true, &facts(None, None), "s"),
            "me@pc:~/src"
        );
    }
}
