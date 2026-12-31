//! What he said or typed without choosing a project, from the phone, the watch or this app.
//! `drop.json` beside the settings names the command that takes it from there. It gets the folder
//! with the recording, the [`Task`] or both as its last argument and answers once it has them. The
//! pictures that go along are in [`IMAGES`].
use crate::{connection::projects::Agent, platform::dirs};
use serde::{Deserialize, Serialize};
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

/// `task.json` beside the recording: what he typed, and what he wants it to run with. The phone
/// sends none.
#[derive(Debug, Default, Serialize)]
pub struct Task {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<Agent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Whether he picked them himself, so they count more than what he says.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub changed: bool,
    /// The name that this app has for the server. Without one, the command picks it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
}

pub const NOTE: &str = "note.mp3";
/// The folder with his pictures, `1.png` and so on in the order that he added them.
pub const IMAGES: &str = "images";

/// What goes along with the text of a task.
#[derive(Default)]
pub struct Files<'a> {
    pub sound: Option<&'a [u8]>,
    /// Each with its file extension.
    pub images: Vec<(&'static str, &'a [u8])>,
}

pub fn folder() -> PathBuf {
    dirs::state().join("drops")
}

/// Saves a task of this computer in a folder of its own, which only this user can enter.
pub fn save(drops: &Path, task: &Task, files: &Files) -> Result<PathBuf> {
    dirs::private(drops)?;
    let folder = tempfile::Builder::new()
        .prefix("desktop-")
        .tempdir_in(drops)?;
    std::fs::write(folder.path().join("task.json"), serde_json::to_vec(task)?)?;
    if let Some(sound) = files.sound {
        std::fs::write(folder.path().join(NOTE), sound)?;
    }
    if !files.images.is_empty() {
        let images = folder.path().join(IMAGES);
        std::fs::create_dir(&images)?;
        for (i, (extension, bytes)) in files.images.iter().enumerate() {
            std::fs::write(images.join(format!("{}.{extension}", i + 1)), bytes)?;
        }
    }
    Ok(folder.keep())
}
