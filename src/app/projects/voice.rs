//! Voice notes as the task of a new agent, alone or with what he typed. Rex uploads a file only to
//! a terminal that runs, so the recordings go to the server first, and the task names their files.
use super::*;
use crate::app::spoken::{self, About};

/// What the agent reads: his words, then the files, and what to do with them. His words come
/// first, as they name the tab, and a path in front would look like a command to some agents.
pub(super) fn task(typed: &str, paths: &[String], told: &str) -> String {
    let files = paths.iter().enumerate();
    let files: Vec<_> = files
        .map(|(i, path)| format!("Voice note {}: {path}", i + 1))
        .collect();
    let parts = [typed.trim(), &files.join("\n"), told];
    let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    parts.join("\n\n")
}

impl Workspace {
    pub(in crate::app) fn chooses_project(&self) -> bool {
        self.browser().is_some()
    }

    pub(in crate::app) fn about_task(&self) -> Option<About> {
        self.browser()?.editing.clone().map(About::Task)
    }

    pub(in crate::app) fn task_text(&self) -> &str {
        let panel = self.panel.as_ref();
        panel.map_or("", |panel| &panel.inputs[1].text)
    }

    /// What the chosen agent is told about a voice note, or why it can't take one.
    pub(super) fn told_of_voice(&self, b: &Browser, catalog: &Catalog) -> Reply<String> {
        if !catalog.voice_notes {
            let index = b.host.and_then(|id| self.host_index(id)).unwrap();
            return Err(format!(
                "{} doesn’t accept voice notes. Choose another server.",
                self.settings.hosts[index].label
            ));
        }
        let model = b.model(self, b.agent);
        let program = match b.agent {
            Agent::Codex => "codex",
            Agent::Claude => "claude",
            Agent::Agy => "agy",
        };
        let tool = spoken::listens(program, model.map_or("", |m| &m.id));
        self.told(tool, spoken::LISTEN).ok_or_else(|| {
            let name = model.map_or(choices::agent_name(b.agent), |m| &m.name);
            format!("{name} can’t listen to voice notes. Choose another model.")
        })
    }

    /// Whether he can speak the task. The reason is empty while the server's list loads.
    pub(in crate::app) fn task_takes_sound(&self) -> Reply<()> {
        let b = self.browser().ok_or("")?;
        self.told_of_voice(b, b.catalog(self).ok_or("")?).map(drop)
    }

    /// Whether a recording is on its way with an agent that starts in the background, so the next
    /// task shows without it.
    pub(in crate::app) fn starts_with(&self, recording: u64) -> bool {
        let mut starting = self.background_projects.iter();
        starting.any(|pending| pending.spoken.contains(&recording))
    }

    pub(super) fn task_sounds(&self, target: &Target) -> Vec<(u64, Arc<[u8]>)> {
        let about = About::Task(target.clone());
        let sounds = self.spoken.sounds(&about);
        sounds
            .filter(|(id, _)| !self.starts_with(*id))
            .map(|(id, sound)| (id, sound.clone()))
            .collect()
    }

    /// Whether he said something about this project, or still does.
    pub(super) fn speaks_for(&self, target: &Target) -> bool {
        !self.task_sounds(target).is_empty() || self.spoken.speaks(&About::Task(target.clone()))
    }

    /// The shortcut of voice notes, from the search and with text in the task too.
    pub(in crate::app) fn toggle_spoken_task(&mut self, tx: &mut rune::Tx) {
        if self.project_launch.is_some() {
            return;
        }
        match self.task_takes_sound() {
            Err(reason) if !self.records() => {
                if !reason.is_empty() {
                    self.panel.as_mut().unwrap().error = Some(reason);
                }
            }
            _ => self.switch_recording(tx),
        }
    }

    /// The task has the keyboard while he speaks it, and stays with the project that he sees.
    pub(in crate::app) fn speak_task(&mut self, tx: &mut rune::Tx) {
        self.composing_project();
        self.panel.as_mut().unwrap().error = None;
        tx.focus(TASK, true);
    }

    /// A start while he speaks ends the recording and goes on once it's there.
    pub(super) fn waits_for_recording(&mut self, another: bool) -> bool {
        let waits = self
            .about_task()
            .is_some_and(|about| self.spoken.speaks(&about));
        if waits {
            self.end_recording();
            self.browser_mut().unwrap().waits = Some(another);
        }
        waits
    }

    pub(in crate::app) fn forget_start(&mut self) {
        if let Some(b) = self.browser_mut() {
            b.waits = None;
        }
    }

    pub(in crate::app) fn start_spoken_task(&mut self, tx: &mut rune::Tx) {
        if let Some(another) = self.browser_mut().and_then(|b| b.waits.take()) {
            self.start_project(another, tx);
        }
    }
}
