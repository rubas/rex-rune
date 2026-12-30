//! Every terminal (Rex tab) of every session on a host, as a terminal row tells it: what
//! it is called, the folder and the program of the pane it goes by ([`naming_block`]: its
//! agent, else the pane in front), what its programs say and for how long. Sessions this client never opened are included: the connection reads their
//! layouts, statuses, titles and processes once and live reports keep them current. Built
//! only from what the connection and this window already know; it asks the server for
//! nothing and marks nothing seen.
//!
//! The sidebar's list by state (By state tab position) sorts them into [`Section`]s. A host's
//! background work runs in its session labelled [`BACKGROUND`] and follows the same sections.
use super::{
    activity::{
        PaneProgram, TabActivity, default_title, naming_block, own_name, tab_activity, tab_facts,
        tab_word, works_on,
    },
    workspace::Workspace,
};
pub(super) use rex_rune::connection::titles::stands_in;
use rex_rune::connection::{
    HostModel,
    activity::{BlockedKind, Facts, Left, ProgramState, TerminalProgress, time::Age},
    titles::{row_name, without_spinner},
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
        Some(p) => p.running(),
        None => activity.state == ProgramState::Working,
    }
}

/// Whether a tab's programs ran when last seen, and since when they don't.
#[derive(Clone, Copy)]
pub struct Run {
    running: bool,
    pub(super) stopped: Option<Instant>,
}

impl Run {
    pub fn update(
        previous: Option<Self>,
        activity: &TabActivity,
        bell: bool,
        now: Instant,
    ) -> Self {
        let running = running(activity);
        // The hold covers only the moment right after running: a pause, a question, trouble
        // or a bell out of sight shows at once, and ends it.
        let elsewhere = matches!(activity.state, ProgramState::Blocked | ProgramState::Error)
            || matches!(
                activity.progress,
                Some(TerminalProgress::Paused(_) | TerminalProgress::Error(_))
            )
            || bell;
        let stopped = match previous {
            _ if running || elsewhere => None,
            Some(p) if p.running => Some(now),
            Some(p) => p.stopped,
            None => None,
        };
        Self { running, stopped }
    }
}

/// An age as a row's corner shows it: `now`, `4m`, `2h`, `3d`.
pub(super) fn short_elapsed(age: Age, now: Instant) -> String {
    let seconds = age.elapsed(now).as_secs();
    match seconds {
        0..60 => "now".into(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}

/// What the person still has to do comes first: answer (Needs you) and read (Ready).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    NeedsYou,
    Ready,
    /// Tabs with only file browsers, viewers and plugin panes, where no program runs.
    Tools,
    Running,
    /// Agents that only wait for something outside, such as a message ([`Left::Watching`]), and
    /// the running tabs that the person set aside ([`Workspace::tab_watched`]).
    Watching,
    /// Results that were read, and shells where nothing runs.
    Idle,
    Snoozed,
}

impl Section {
    pub const ALL: [Self; 7] = [
        Self::NeedsYou,
        Self::Ready,
        Self::Tools,
        Self::Running,
        Self::Watching,
        Self::Idle,
        Self::Snoozed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Ready => "Ready",
            Self::Running => "Running",
            Self::Tools => "Tools",
            Self::Watching => "Watching",
            Self::Idle => "Idle",
            Self::Snoozed => "Snoozed",
        }
    }

    /// Trouble, a question or an unseen bell needs the person, a paused or failed progress bar
    /// says so, and one that stopped running less than [`RUNNING_HOLD`] ago (`held`) stays
    /// in Running. A terminal whose activity isn't shown (muted, or Activity in tabs off) is
    /// Ready, whatever its programs do. A question that an agent asks beside its work waits in
    /// Running until the work is over.
    pub fn of(terminal: &Terminal, held: bool) -> Self {
        use TerminalProgress::{Error, Paused};
        if terminal.tools {
            return Self::Tools;
        }
        if !terminal.shown {
            return Self::Ready;
        }
        match terminal.state {
            State::NeedsYou(_)
                if terminal.works
                    && !terminal.bell
                    && !matches!(terminal.progress, Some(Error(_))) =>
            {
                Self::Running
            }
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
    /// What the program in the pane it goes by says about itself.
    pub facts: Facts,
    /// Its panes, for the terminals their agents opened ([`Facts::opener`]).
    pub blocks: Vec<String>,
    /// The folder of that pane, short: `~/src/app`, `…/deep/folder`.
    pub folder: Option<String>,
    /// What runs in that pane, for the icon.
    pub program: PaneProgram,
    pub state: State,
    /// How long it has been in `state`, when this client knows.
    pub age: Option<Age>,
    /// What its program says: the deciding record's message, else its title.
    pub message: Option<String>,
    /// A live pane title behind a tab the user named.
    pub pane_title: Option<String>,
    /// Its OSC 9;4 progress across its panes.
    pub progress: Option<TerminalProgress>,
    /// Its programs run ([`running`]).
    pub running: bool,
    /// Its agent goes on working beside the question it asks ([`works_on`]).
    pub works: bool,
    /// Its bell rang while it was out of sight.
    pub bell: bool,
    /// It shows its activity: Activity in tabs is on and it isn't muted.
    pub shown: bool,
    pub muted: bool,
    /// The person highlighted it: it stays in its section and place, and stands out there.
    pub highlighted: bool,
    /// No program runs in any of its panes ([`only_tools`](super::block_panes::only_tools)).
    pub tools: bool,
    /// Its session is labelled [`BACKGROUND`].
    pub background: bool,
    /// The word its tab shows after its name, and its colour ([`tab_word`]).
    pub word: Option<(Cow<'static, str>, u32)>,
    /// When this tab will leave Snoozed. Children can follow a snoozed parent
    /// without having a snooze of their own.
    pub wake: Option<Cow<'static, str>>,
    /// Where the list by state puts it now.
    pub section: Section,
}

impl Terminal {
    /// The text below a task name and in Find. A question or result takes precedence.
    pub fn description(&self) -> Option<&str> {
        [
            self.message.as_deref(),
            self.facts.title.as_deref(),
            self.pane_title.as_deref(),
        ]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|v| !v.is_empty() && !v.eq_ignore_ascii_case(&self.name))
    }

    pub fn show_snooze_clock(&self) -> bool {
        (self.section == Section::Ready || self.stuck()) && self.facts.opener.is_none()
    }

    /// Its agent asks the person something: a question, a permission or a sign-in. Trouble, a
    /// bell or a failed progress bar wait for no answer, and a snoozed question for none yet.
    pub fn waiting(&self) -> bool {
        self.shown && self.wake.is_none() && matches!(self.state, State::NeedsYou(_))
    }

    /// It asks, and nothing goes on until the person answers.
    pub fn stuck(&self) -> bool {
        self.waiting() && !self.works
    }

    /// Another agent opened it, so it stays with that agent.
    fn helper(&self) -> bool {
        self.facts.opener.is_some()
    }
}

/// A terminal on host `host`, as the list by state shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub host: usize,
    pub terminal: Terminal,
}

pub fn age(terminal: &Terminal, now: Instant) -> Duration {
    terminal.age.map_or(Duration::MAX, |a| a.elapsed(now))
}

/// The age of the oldest question in each family that keeps an agent from working, at the index
/// of its root.
pub fn asked<'a>(
    rows: impl ExactSizeIterator<Item = &'a Listed>,
    roots: &[usize],
    now: Instant,
) -> Vec<Option<Duration>> {
    let mut asked = vec![None; rows.len()];
    for (l, &root) in rows.zip(roots) {
        if l.terminal.stuck() {
            let age = age(&l.terminal, now);
            asked[root] = Some(asked[root].map_or(age, |other| age.max(other)));
        }
    }
    asked
}

/// Each family stays together in its root's section, or in Needs you while any of it waits for
/// the person. One whose root is done runs as long as a child does. Under Needs you the oldest
/// question comes first, so an agent that asks again after an answer goes to the end, and
/// trouble follows the questions. The other families sort newest first by their root, with equal
/// ages and unknown ones in the server's order. A child that asks comes right after the root,
/// then the others, newest first.
pub fn by_state(terminals: Vec<Listed>, now: Instant) -> Vec<(Section, Vec<Listed>)> {
    let age = |t: &Terminal| age(t, now);
    // Resolve families before splitting the list. Only a question brings up the parent. An
    // error doesn't, as the parent's agent gets it.
    let roots = super::terminal_rows::roots(&terminals);
    let asked = asked(terminals.iter(), &roots, now);
    let mut child_runs = vec![false; terminals.len()];
    for (l, &root) in terminals.iter().zip(&roots) {
        child_runs[root] |= l.terminal.section == Section::Running;
    }
    let families: Vec<_> = (terminals.iter().zip(&asked).zip(child_runs))
        .map(|((l, &asked), child_runs)| {
            let section = if asked.is_some() {
                Section::NeedsYou
            } else if l.terminal.helper() {
                Section::Ready
            } else if child_runs && l.terminal.section == Section::Idle {
                Section::Running
            } else {
                l.terminal.section
            };
            // A short-lived viewer must not move its caller up the list.
            let place = (
                l.terminal.helper(),
                asked.is_none(),
                asked.map_or(age(&l.terminal), |asked| Duration::MAX - asked),
            );
            (section, place)
        })
        .collect();
    let mut sections = Section::ALL.map(|section| (section, Vec::new()));
    for (i, (mut l, root)) in terminals.into_iter().zip(roots).enumerate() {
        let (section, family) = families[root];
        l.terminal.section = section;
        let own = (i != root, !l.terminal.waiting(), age(&l.terminal));
        // ALL is in declaration order.
        sections[section as usize].1.push(((family, root, own), l));
    }
    sections
        .into_iter()
        .filter(|(_, rows)| !rows.is_empty())
        .map(|(section, mut rows)| {
            rows.sort_by_key(|(place, _)| *place);
            (section, rows.into_iter().map(|(_, l)| l).collect())
        })
        .collect()
}

fn pane_topic<'a>(title: &'a str, facts: &Facts, folder: Option<&str>) -> Option<&'a str> {
    let mut title = without_spinner(title).unwrap_or(title).trim();
    if let Some((text, suffix)) = title.rsplit_once(" | ")
        && [facts.repo.as_deref(), folder]
            .into_iter()
            .flatten()
            .any(|path| super::project_icons::basename(path).eq_ignore_ascii_case(suffix))
    {
        title = text.trim_end();
    }
    (!title.is_empty() && !stands_in(title, true, facts.model.as_deref())).then_some(title)
}

impl Workspace {
    pub(super) fn tab_has_focus(&self, host: usize, session: &str, id: &str) -> bool {
        if self.slots.in_workspace() {
            self.slot_ctx(Some(self.slots.focused)).is_some_and(|cx| {
                cx.host == host
                    && cx.session == Some(session)
                    && cx.window.and_then(|w| w.window_id.as_deref()) == Some(id)
            })
        } else {
            self.tab_in_front(host, session, id)
        }
    }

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
                let front = naming_block(model, window);
                let facts = tab_facts(model, window);
                let titled = default_title(window);
                let name = row_name(
                    own_name(model, window, generated),
                    titled,
                    &facts,
                    &session.label,
                );
                let folder = front.and_then(|b| model.directory_of(b));
                let tool = front.and_then(|b| model.tool_title(b));
                let title = tool.as_deref().or_else(|| model.title(front?));
                let pane_title = title
                    .filter(|_| shown && !titled && !front.is_some_and(|b| model.shell_titled(b)))
                    .and_then(|title| pane_topic(title, &facts, folder.as_deref()))
                    .map(str::to_owned);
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
                    facts,
                    folder,
                    pane_title,
                    word: shown.then(|| tab_word(&activity, unseen, bell)).flatten(),
                    // Of the pane it goes by, as the tab's activity has it.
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
                    works: matches!(state, State::NeedsYou(_)) && works_on(model, window),
                    message: activity.msg.filter(|_| shown),
                    progress: activity.progress,
                    bell,
                    shown,
                    muted: self.tab_muted(index, id),
                    highlighted: self.tab_highlighted(index, id),
                    tools: super::block_panes::only_tools(window),
                    background: session.label == BACKGROUND,
                    wake: None,
                    section: Section::Ready,
                };
                terminal.section = Section::of(&terminal, self.running_held(index, id, now));
                // Running already shows the activity. Hide only a leading spinner
                // from a program title, keeping custom labels and the title itself intact.
                if terminal.section == Section::Running
                    && titled
                    && let Some(rest) = without_spinner(&terminal.name)
                    && !rest.is_empty()
                    && title == Some(terminal.name.as_str())
                {
                    terminal.name.drain(..terminal.name.len() - rest.len());
                }
                // A result stays in Ready until it was seen and another terminal is on screen,
                // then what goes on decides.
                let read_here = self
                    .terminal_list
                    .read_here
                    .as_ref()
                    .is_some_and(|row| row.host == self.hosts[index].id && row.window == id);
                if terminal.section == Section::Ready && shown && !unseen && !read_here {
                    match terminal.facts.rest.and_then(|rest| rest.left) {
                        Some(Left::Watching) => terminal.section = Section::Watching,
                        Some(Left::Working) => terminal.section = Section::Running,
                        None if !matches!(terminal.progress, Some(TerminalProgress::Paused(_))) => {
                            terminal.section = Section::Idle;
                        }
                        None => {}
                    }
                }
                if terminal.section == Section::Running && self.tab_watched(index, id) {
                    terminal.section = Section::Watching;
                }
                if (terminal.section != Section::NeedsYou || terminal.waiting())
                    && let Some(wake) = self.snooze_label(index, id)
                {
                    terminal.wake = Some(wake);
                    terminal.section = Section::Snoozed;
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
