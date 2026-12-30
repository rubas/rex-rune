//! What he said without choosing a project, for [`rex_rune::drops`]. The phone keeps a drop until
//! this says that the command has it, and a drop that arrives twice starts nothing twice.
use super::{
    emit, note, phone,
    upload::{Content, Part},
};
use anyhow::{Result, ensure};
use rex_rune::drops::Taker;
use serde::Deserialize;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drop {
    drop: String,
    audio: Content,
}

/// The recording comes in parts, then the drop that names it.
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Message {
    Drop(Drop),
    Part(Part),
}

/// Without this file the server takes no drops.
pub fn config() -> PathBuf {
    rex_rune::platform::dirs::config().join("drop.json")
}

/// Whether this connection is for a drop. The phone asks for it with the key of its terminals. The
/// forced command of its other key, which also works on a locked phone, allows nothing else.
pub fn asked() -> bool {
    std::env::var("SSH_ORIGINAL_COMMAND").is_ok_and(|c| c == "rex-rune-mobile drop")
        || std::env::args().nth(1).is_some_and(|arg| arg == "drop")
}

impl Drop {
    pub fn take(self, drops: &Path, config: &Path) -> Result<()> {
        ensure!(phone::is_id(&self.drop), "invalid drop");
        let taker = Taker::read(config)?;
        let folder = drops.join(self.drop.to_lowercase());
        rex_rune::platform::dirs::private(drops)?;
        fs::create_dir_all(&folder)?;
        // The phone can try again while its last attempt still runs here.
        let lock = fs::File::open(&folder)?;
        lock.lock()?;
        let taken = folder.join("taken");
        if !taken.exists() {
            let audio = note::save_audio(&folder, &self.audio)?;
            fs::rename(audio, folder.join("note.m4a"))?;
            taker.take(&folder)?;
            fs::write(taken, "")?;
        }
        emit(json!({"dropped": self.drop}))
    }
}
