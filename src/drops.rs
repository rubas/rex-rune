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
        let taker: Self = serde_json::from_slice(&std::fs::read(config)?)?;
        match taker.command.first() {
            Some(_) => Ok(taker),
            None => Err(Error::other("no command")),
        }
    }

    pub fn take(&self, folder: &Path) -> Result<()> {
        let run = Command::new(&self.command[0])
            .args(&self.command[1..])
            .arg(folder)
            .output()?;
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
    dirs::private(drops)?;
    let folder = tempfile::Builder::new()
        .prefix("desktop-")
        .tempdir_in(drops)?;
    std::fs::write(folder.path().join("note.mp3"), sound)?;
    Ok(folder.keep())
}
