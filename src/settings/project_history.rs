//! Local project choices and unsubmitted text. Keep the text out of the
//! preferences file, which people copy between machines and share in reports.
use super::write_locked;
use crate::connection::projects::{Agent, Pick, Target};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{path::Path, time::SystemTime};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub target: Target,
    pub endpoint: String,
    pub agent: Agent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub choice: Choice,
    pub task: String,
}

#[derive(Default, Serialize, Deserialize)]
pub struct History {
    /// TODO(revert: 2027-03-01): Codex's efforts from before `picks`, only read.
    #[serde(default, skip_serializing)]
    efforts: Vec<(Target, String)>,
    #[serde(default)]
    picks: Vec<(Target, Agent, Pick)>,
    pub drafts: Vec<Draft>,
    pub recent: Vec<(SystemTime, Choice)>,
}

impl History {
    pub fn load(settings: &Path) -> Result<Self> {
        let folder = settings.with_added_extension("projects");
        if !folder.try_exists()? {
            return Ok(Self::default());
        }
        crate::platform::dirs::private(&folder)?;
        Self::read(&folder)
    }

    fn read(folder: &Path) -> Result<Self> {
        match std::fs::read(folder.join("history.json")) {
            Ok(bytes) => {
                let mut history: Self = serde_json::from_slice(&bytes)?;
                let efforts = std::mem::take(&mut history.efforts);
                history
                    .picks
                    .extend(efforts.into_iter().map(|(target, effort)| {
                        let pick = Pick {
                            model: None,
                            effort: Some(effort),
                        };
                        (target, Agent::Codex, pick)
                    }));
                Ok(history)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Merge only this edit under the same lock as the atomic replacement.
    /// Another window may have saved a new draft for this very project.
    pub fn update(&mut self, settings: &Path, edit: impl Fn(&mut Self)) -> Result<()> {
        edit(self);
        let folder = settings.with_added_extension("projects");
        crate::platform::dirs::private(&folder)?;
        write_locked(&folder.join("history.json"), || {
            let mut disk = Self::read(&folder)?;
            edit(&mut disk);
            Ok(serde_json::to_vec(&disk)?)
        })
    }

    pub fn pick(&self, target: &Target, agent: Agent) -> Pick {
        self.picks
            .iter()
            .find(|(t, a, _)| t == target && *a == agent)
            .map(|(_, _, pick)| pick.clone())
            .unwrap_or_default()
    }

    pub fn set_pick(&mut self, target: &Target, agent: Agent, pick: &Pick) {
        self.picks.retain(|(t, a, _)| t != target || *a != agent);
        if *pick != Pick::default() {
            self.picks.push((target.clone(), agent, pick.clone()));
        }
    }

    pub fn replace(&mut self, old: Option<&Draft>, next: Option<&Draft>) {
        self.drafts.retain(|d| Some(d) != old && Some(d) != next);
        if let Some(d) = next {
            self.drafts.push(d.clone());
        }
    }

    // The last launch wins even if an earlier worktree finishes later.
    pub fn remember(&mut self, started: SystemTime, choice: &Choice) {
        if self
            .recent
            .iter()
            .any(|(at, c)| c.target == choice.target && *at > started)
        {
            return;
        }
        self.recent.retain(|(_, c)| c.target != choice.target);
        let i = self.recent.partition_point(|(at, _)| *at > started);
        self.recent.insert(i, (started, choice.clone()));
    }
}
