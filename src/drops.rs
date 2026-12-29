//! What he said without choosing a project, from the phone, the watch or this app. `drop.json`
//! beside the settings names the command that takes a recording from there. It gets the folder
//! with the recording as its last argument and answers once the recording is in its hands.
use crate::platform::dirs;
use serde::Deserialize;
use std::{
    io::{Error, Result},
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Deserialize)]
pub struct Taker {
    command: Vec<String>,
}

impl Taker {
    /// Without the file nobody takes a recording.
    pub fn read(config: &Path) -> Result<Self> {
        Ok(serde_json::from_slice(&std::fs::read(config)?)?)
    }

    pub fn take(&self, folder: &Path) -> Result<()> {
        let (program, args) = self
            .command
            .split_first()
            .ok_or_else(|| Error::other("no command"))?;
        let run = Command::new(program).args(args).arg(folder).output()?;
        if run.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&run.stderr);
        Err(Error::other(said.trim().to_owned()))
    }
}

pub fn folder() -> PathBuf {
    dirs::state().join("drops")
}

/// Saves a recording of this computer in a folder of its own, which only this user can enter.
pub fn save(drops: &Path, sound: &[u8]) -> Result<PathBuf> {
    std::fs::create_dir_all(drops)?;
    let folder = tempfile::Builder::new()
        .prefix("desktop-")
        .tempdir_in(drops)?;
    std::fs::write(folder.path().join("note.mp3"), sound)?;
    Ok(folder.keep())
}
