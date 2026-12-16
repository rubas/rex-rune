//! Every terminal (Rex tab) of every session on a host, as a terminal row tells it: what
//! it is called, the folder and the program of its pane in front, what its programs say and
//! for how long. Sessions this client never opened are included: the connection reads their
//! layouts, statuses, titles and processes once and live reports keep them current. Built
//! only from what the connection and this window already know; it asks the server for
//! nothing and marks nothing seen.
use super::{
    activity::{PaneProgram, TabActivity, focused_block, tab_activity, tab_name},
    workspace::Workspace,
};
use rex_rune::connection::activity::{BlockedKind, ProgramState, time::Age};
use std::time::Instant;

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
    fn timed(self) -> ProgramState {
        match self {
            Self::NeedsYou(_) => ProgramState::Blocked,
            Self::Error => ProgramState::Error,
            Self::Working => ProgramState::Working,
            Self::Done { .. } => ProgramState::Done,
            Self::Idle => ProgramState::Idle,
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
}

impl Workspace {
    /// Host `index`'s terminals in server order: each session, then each of its tabs. A
    /// session whose layout is not known yet has none to show.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the sidebar's terminal rows are its first reader")
    )]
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
                let state = State::of(&activity, self.unseen_on(index, id));
                terminals.push(Terminal {
                    session: session.session_id.clone(),
                    window: id.to_owned(),
                    name: tab_name(model, window, generated),
                    folder: focused_block(window).and_then(|b| model.directory_of(b)),
                    // The focused pane's, as the tab's activity has it.
                    program: PaneProgram {
                        name: activity.program,
                        executable: activity.executable,
                        script: activity.script,
                    },
                    state,
                    age: self.tab_clock(index, &session.session_id, id, state.timed(), now),
                });
            }
        }
        terminals
    }
}
