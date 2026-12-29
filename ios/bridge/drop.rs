//! What he said without choosing a project. `drop.json` beside the settings names the command that
//! takes it from there. The phone keeps a drop until this says that the command has it, and a drop
//! that arrives twice starts nothing twice.
use super::{emit, note::Files};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drop {
    drop: String,
    at: String,
    #[serde(default)]
    text: String,
    files: Option<Files>,
}

#[derive(Deserialize)]
struct Config {
    command: Vec<String>,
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
        ensure!(
            self.drop.len() == 36
                && self
                    .drop
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() || b == b'-'),
            "invalid drop"
        );
        let folder = drops.join(self.drop.to_lowercase());
        let taken = folder.join("taken");
        if !taken.exists() {
            let config: Config = serde_json::from_slice(&fs::read(config)?)?;
            let (program, args) = config.command.split_first().context("no command")?;
            // An attempt that broke off starts over.
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder)?;
            fs::write(folder.join("at"), &self.at)?;
            fs::write(folder.join("text"), &self.text)?;
            if let Some(files) = self.files {
                files.keep(&folder)?;
            }
            let run = Command::new(program).args(args).arg(&folder).output()?;
            ensure!(
                run.status.success(),
                "{}",
                String::from_utf8_lossy(&run.stderr)
            );
            fs::write(taken, "")?;
        }
        emit(json!({"dropped": self.drop}))
    }
}
