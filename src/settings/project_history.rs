//! Local project choices and unsubmitted text. Keep the text out of the
//! preferences file, which people copy between machines and share in reports.
use super::write_locked;
use crate::connection::projects::{Agent, Effort, Target};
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
    #[serde(default)]
    efforts: Vec<(Target, Effort)>,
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
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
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

    pub fn effort(&self, target: &Target) -> Effort {
        self.efforts
            .iter()
            .find(|(t, _)| t == target)
            .map(|(_, level)| *level)
            .unwrap_or_default()
    }

    pub fn set_effort(&mut self, target: &Target, effort: Effort) {
        self.efforts.retain(|(t, _)| t != target);
        if effort != Effort::default() {
            self.efforts.push((target.clone(), effort));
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
