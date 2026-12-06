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
    activity::{PaneProgram, TabActivity, focused_block, tab_activity, tab_name, tab_word},
    workspace::Workspace,
};
use rex_rune::connection::{
    HostModel,
    activity::{BlockedKind, ProgramState, TerminalProgress, time::Age},
};
use std::{
    borrow::Cow,
    time::{Duration, Instant},
};

/// How long a terminal that stopped running stays in Running: an agent can end one run
/// moments before it starts the next, and the row shouldn't jump away and back.
pub const RUNNING_HOLD: Duration = Duration::from_secs(2);

/// How many Done terminals the list shows before Show more.
pub const DONE_SHOWN: usize = 3;

/// The label of the session that holds a host's background work, such as agents a job starts
/// and long-running watchers. Move to Background creates it when the host has none.
pub const BACKGROUND: &str = "background";

/// Whether `session` on this host is labelled [`BACKGROUND`].
pub fn in_background(model: &HostModel, session: &str) -> bool {
    model
        .sessions
        .iter()
        .any(|s| s.session_id == session && s.label == BACKGROUND)
}

/// The host's first session labelled [`BACKGROUND`], where Move to Background sends a tab.
pub fn background_session(model: &HostModel) -> Option<&str> {
    model
        .sessions
        .iter()
        .find(|s| s.label == BACKGROUND)
        .map(|s| s.session_id.as_str())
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

/// The list's sections, in the order it shows them: what waits for the person first, and the
/// background work last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    NeedsYou,
    Idle,
    Running,
    Paused,
    Done,
    /// Every terminal of a session labelled [`BACKGROUND`] that doesn't need the person.
    Background,
}

impl Section {
    pub const ALL: [Self; 6] = [
        Self::NeedsYou,
        Self::Idle,
        Self::Running,
        Self::Paused,
        Self::Done,
        Self::Background,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Idle => "Idle",
            Self::Running => "Running",
            Self::Paused => "Paused",
            Self::Done => "Done",
            Self::Background => "Background",
        }
    }

    /// The sections whose terminals wait for the person are drawn bright; Running, Done and
    /// Background are quiet.
    pub fn bright(self) -> bool {
        !matches!(self, Self::Running | Self::Done | Self::Background)
    }

    /// Where a terminal goes: a background terminal sits in Background unless it needs the
    /// person, so nothing that waits on them hides there; any other goes by its activity.
    pub fn of(terminal: &Terminal, held: bool) -> Self {
        match Self::by_activity(terminal, held) {
            Self::NeedsYou => Self::NeedsYou,
            _ if terminal.background => Self::Background,
            section => section,
        }
    }

    /// Trouble, a question or an unseen bell needs the person, a paused or failed progress bar
    /// says so, and one that stopped running less than [`RUNNING_HOLD`] ago (`held`) stays
    /// in Running. A terminal whose activity isn't shown (muted, or Activity in tabs off) is
    /// Idle, whatever its programs do.
    fn by_activity(terminal: &Terminal, held: bool) -> Self {
        use TerminalProgress::{Error, Paused};
        if !terminal.shown {
            return Self::Idle;
        }
        match terminal.state {
            State::NeedsYou(_) | State::Error => Self::NeedsYou,
            _ if terminal.bell || matches!(terminal.progress, Some(Error(_))) => Self::NeedsYou,
            _ if matches!(terminal.progress, Some(Paused(_))) => Self::Paused,
            State::Working => Self::Running,
            _ if terminal.running || held => Self::Running,
            State::Done { .. } => Self::Done,
            State::Idle => Self::Idle,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Terminal {
    pub session: String,
    pub window: String,
    /// Its name of its own, else its pane's title ([`tab_name`]).
    pub name: String,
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
    /// Its session is labelled [`BACKGROUND`].
    pub background: bool,
    /// The word its tab shows after its name, and its colour ([`tab_word`]).
    pub word: Option<(Cow<'static, str>, u32)>,
    /// Where the list by state puts it now.
    pub section: Section,
}

/// A terminal on host `host`, as the list by state shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub host: usize,
    pub terminal: Terminal,
}

/// The list's sections in order, without empty ones: in each, the newest change first by the
/// age Rex Rune shows; a terminal without one (a plain shell) goes last, in Rex's own order.
pub fn by_state(terminals: Vec<Listed>, now: Instant) -> Vec<(Section, Vec<Listed>)> {
    let mut sections = Section::ALL.map(|section| (section, Vec::new()));
    for listed in terminals {
        // ALL is in declaration order.
        sections[listed.terminal.section as usize].1.push(listed);
    }
    sections
        .into_iter()
        .filter(|(_, rows)| !rows.is_empty())
        .map(|(section, mut rows)| {
            // Stable, so equal ages and unknown ones keep the server's order.
            rows.sort_by_key(|l| l.terminal.age.map_or(Duration::MAX, |a| a.elapsed(now)));
            (section, rows)
        })
        .collect()
}

/// The Done terminals a folded list shows: the newest [`DONE_SHOWN`], the one on screen
/// wherever it is, so the list never loses the terminal in front, and every unseen one, whose
/// word is news. Returns them with how many stay behind Show more.
pub fn fold_done(rows: &[Listed], on_screen: impl Fn(&Listed) -> bool) -> (Vec<&Listed>, usize) {
    let shown: Vec<&Listed> = rows
        .iter()
        .enumerate()
        .filter(|(i, l)| {
            *i < DONE_SHOWN
                || on_screen(l)
                || matches!(l.terminal.state, State::Done { unseen: true })
        })
        .map(|(_, l)| l)
        .collect();
    let folded = rows.len() - shown.len();
    (shown, folded)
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
                let mut terminal = Terminal {
                    session: session.session_id.clone(),
                    window: id.to_owned(),
                    name: tab_name(model, window, generated),
                    folder: focused_block(window).and_then(|b| model.directory_of(b)),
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
                    background: session.label == BACKGROUND,
                    section: Section::Idle,
                };
                terminal.section = Section::of(&terminal, self.running_held(index, id, now));
                terminals.push(terminal);
            }
        }
        terminals
    }

    /// Every terminal of every connected host, by state ([`by_state`]). What a host said
    /// before its connection dropped is not news, so an offline host's terminals are left
    /// out; its machine row says it is offline.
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
