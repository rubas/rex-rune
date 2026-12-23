//! Speech as text in Answer Stack: what he says goes into the reply, or into the comment that he
//! writes, for every agent. The recording goes to a command of his own, which prints the words.
//!
//! Off unless `voice.json` beside the settings names that command.
use super::{input, overlay::look, platform::voice, theme::*, workspace::Workspace};
use rune::{El, Key, KeyEvent, Mods, Tx, text};
use serde::Deserialize;
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

#[derive(Deserialize)]
struct Config {
    /// Reads an MP3 from its input and prints what is said in it.
    command: Vec<String>,
}

#[derive(Default)]
pub struct Dictation {
    command: Vec<String>,
    now: Now,
    /// Which recording this is: what an earlier one still brings is dropped.
    run: u64,
}

#[derive(Default)]
enum Now {
    #[default]
    Quiet,
    Listens(voice::Recorder),
    Writes,
}

impl Dictation {
    pub fn is_quiet(&self) -> bool {
        matches!(self.now, Now::Quiet)
    }

    pub fn start(settings: &Path) -> Self {
        let config = std::fs::read(settings.with_file_name("voice.json")).ok();
        let config = config.and_then(|text| serde_json::from_slice::<Config>(&text).ok());
        Self {
            command: config.map_or_else(Vec::new, |config| config.command),
            ..Self::default()
        }
    }
}

fn words(command: &[String], sound: &[u8]) -> Option<String> {
    let mut child = Command::new(command.first()?)
        .args(&command[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(sound).ok()?;
    let output = child.wait_with_output().ok()?;
    let words = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| words.trim().to_owned())
}

impl Workspace {
    fn listens(&self) -> bool {
        matches!(self.dictation.now, Now::Listens(_))
    }

    /// Drops what is recorded or written down. False when there is nothing.
    pub(super) fn cancel_dictation(&mut self) -> bool {
        self.dictation.run += 1;
        !matches!(std::mem::take(&mut self.dictation.now), Now::Quiet)
    }

    fn switch_dictation(&mut self) {
        match std::mem::take(&mut self.dictation.now) {
            Now::Listens(recorder) => {
                recorder.finish();
                self.dictation.now = Now::Writes;
            }
            Now::Writes => self.dictation.now = Now::Writes,
            Now::Quiet => self.start_dictation(),
        }
    }

    fn start_dictation(&mut self) {
        self.dictation.run += 1;
        let (run, handle) = (self.dictation.run, self.handle.clone());
        let command = self.dictation.command.clone();
        // It runs on the recorder's own thread, so nothing here waits for the words.
        let finished = Box::new(move |sound: Option<Vec<u8>>| {
            let said = sound.and_then(|sound| words(&command, &sound));
            handle.update(move |s: &mut Self, _| s.said(run, said));
        });
        match voice::start(finished) {
            Ok(recorder) => self.dictation.now = Now::Listens(recorder),
            Err(error) => self.notify(format!("Couldn’t start FFmpeg. {error}")),
        }
    }

    fn said(&mut self, run: u64, said: Option<String>) {
        if self.dictation.run != run {
            return;
        }
        self.dictation.now = Now::Quiet;
        match said {
            Some(words) if words.is_empty() => {}
            Some(words) => {
                self.say(&words);
            }
            None => self.notify("Couldn’t turn your voice into text. Try again."),
        }
    }
}

/// Ctrl+Shift+M begins and ends, Enter ends and Esc drops it.
pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.dictation.command.is_empty() {
        return false;
    }
    let bare = ev.mods == Mods::default();
    let toggles = ev.key == Key::Command('m') && ev.mods.ctrl && ev.mods.shift;
    let active = !matches!(s.dictation.now, Now::Quiet);
    match ev.key {
        _ if toggles && tx.key_repeat() => {}
        _ if toggles => s.switch_dictation(),
        Key::Enter if bare && s.listens() => s.switch_dictation(),
        // The words aren't there yet.
        Key::Enter if bare && active => {}
        Key::Escape if bare && active => {
            s.cancel_dictation();
        }
        _ => return false,
    }
    input::consume_key(s, ev, tx);
    true
}

/// Records, and says that it does.
pub(super) fn button(s: &Workspace, key: &'static str) -> Option<El> {
    if s.dictation.command.is_empty() {
        return None;
    }
    let (label, says) = match s.dictation.now {
        Now::Quiet => ("Speak", None),
        Now::Listens(_) => ("Stop", Some("Listening…")),
        Now::Writes => ("Speak", Some("Writing…")),
    };
    let listens = s.listens();
    let button = look::icon_action(key, &look::MIC, label, "Ctrl Shift M", |s, _| {
        s.switch_dictation();
    });
    let button = button.children(says.map(|says| {
        text(says)
            .key("dictation-status")
            .role("status")
            .font(look::body())
            .color(rgb(look::tone(0.94)))
    }));
    Some(if listens {
        button.fill(rgb(accent()).alpha(0.28))
    } else {
        button
    })
}
