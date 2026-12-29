//! His reply with the voice note and the photos that go along. They stay on this machine, and the
//! agent gets their paths and what to do with a recording.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use rex_rune::connection::{activity::BlockedKind, agents::Ear};
use std::{path::Path, sync::LazyLock};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Files {
    audio: Option<String>,
    #[serde(default)]
    photos: Vec<String>,
}

/// `voice.json` beside the settings of the desktop app: what any agent that can't listen gets told.
static TOLD: LazyLock<Option<String>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct Config {
        note: String,
    }
    let path = rex_rune::platform::dirs::config().join("voice.json");
    let config: Config = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some(config.note)
});

/// What an agent does with a recording, if it can do anything with one.
pub fn instruction(program: &str, model: &str) -> Option<String> {
    match Ear::of(program, model) {
        Some(ear) => Some(format!(
            "Listen to my voice note with {}. Follow it directly without transcribing.",
            ear.tool("audio/mp4")
        )),
        None => TOLD.clone(),
    }
}

/// Nothing while a dialog of the agent would take the text.
pub fn voice(m: &HostModel, id: &str) -> Option<String> {
    let dialog = m.activity.get(id).is_some_and(|records| {
        statuses(records)
            .any(|r| matches!(r.kind, Some(BlockedKind::Permission | BlockedKind::Auth)))
    });
    let agent = agent_in(m, id).filter(|_| !dialog)?;
    instruction(agent, m.facts(id).model.as_deref().unwrap_or_default())
}

pub fn message(
    host: &HostConnection,
    id: &str,
    text: String,
    files: Option<Files>,
) -> Result<String> {
    let instruction = {
        let m = host.model.lock().expect("host");
        ensure!(
            files.is_none() || agent_in(&m, id).is_some(),
            "a shell can't take files"
        );
        let speaks = files.as_ref().is_some_and(|f| f.audio.is_some());
        speaks.then(|| voice(&m, id)).flatten()
    };
    with_files(text, files, instruction)
}

pub fn with_files(
    text: String,
    files: Option<Files>,
    instruction: Option<String>,
) -> Result<String> {
    let text = match files {
        Some(files) => {
            let home = std::env::home_dir().context("no home directory")?;
            files.join(&home.join(".cache/tasks/rex-phone"), &text, instruction)?
        }
        None => text,
    };
    ensure!(!text.trim().is_empty(), "empty input");
    Ok(text)
}

impl Files {
    /// His words come first: they name the tab of a new agent, and some agents take a path in
    /// front for a command.
    fn join(&self, folder: &Path, text: &str, instruction: Option<String>) -> Result<String> {
        let mut lines = vec![];
        for (i, photo) in self.photos.iter().enumerate() {
            let path = save(folder, photo, "photo-", ".jpg", |b| {
                b.starts_with(&[0xff, 0xd8, 0xff])
            })?;
            lines.push(format!("Photo {}: {path}", i + 1));
        }
        if let Some(audio) = &self.audio {
            let instruction = instruction.context("the agent can't take a voice note")?;
            let path = save(folder, audio, "note-", ".m4a", |b| {
                b.get(4..8) == Some(b"ftyp")
            })?;
            lines.push(format!("Voice note: {path}\n{instruction}"));
        }
        let parts = [text.trim().to_owned(), lines.join("\n")];
        Ok(parts
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"))
    }
}

impl Files {
    /// For a drop, under names that its command knows.
    pub fn keep(&self, folder: &Path) -> Result<()> {
        if let Some(audio) = &self.audio {
            let path = save(folder, audio, "note-", ".m4a", |b| {
                b.get(4..8) == Some(b"ftyp")
            })?;
            std::fs::rename(path, folder.join("note.m4a"))?;
        }
        for (i, photo) in self.photos.iter().enumerate() {
            let path = save(folder, photo, "photo-", ".jpg", |b| {
                b.starts_with(&[0xff, 0xd8, 0xff])
            })?;
            std::fs::rename(path, folder.join(format!("photo-{}.jpg", i + 1)))?;
        }
        Ok(())
    }
}

fn save(
    folder: &Path,
    data: &str,
    prefix: &str,
    suffix: &str,
    expected: impl Fn(&[u8]) -> bool,
) -> Result<String> {
    let bytes = STANDARD.decode(data)?;
    ensure!(expected(&bytes), "unexpected file");
    std::fs::create_dir_all(folder)?;
    let mut file = tempfile::Builder::new()
        .prefix(prefix)
        .suffix(suffix)
        .tempfile_in(folder)?;
    file.write_all(&bytes)?;
    let (_, path) = file.keep()?;
    Ok(path.to_str().context("folder name")?.to_owned())
}

#[test]
fn only_the_generated_filenames_reach_the_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let audio = b"\0\0\0\x18ftypM4A secret";
    let photo = b"\xff\xd8\xff secret";
    let files = |audio: &[u8], photo: &[u8]| Files {
        audio: Some(STANDARD.encode(audio)),
        photos: vec![STANDARD.encode(photo)],
    };
    let told = || Some("Listen.".to_owned());
    let good = files(audio, photo);
    let prompt = good.join(dir.path(), " Look ", told()).unwrap();
    assert!(!prompt.contains("secret"));
    let lines: Vec<_> = prompt.lines().collect();
    let ["Look", "", photo_line, note_line, "Listen."] = lines[..] else {
        panic!("{prompt}");
    };
    let saved = |line: &str, name: &str| std::fs::read(line.strip_prefix(name).unwrap()).unwrap();
    assert_eq!(saved(photo_line, "Photo 1: "), photo);
    assert_eq!(saved(note_line, "Voice note: "), audio);
    assert!(good.join(dir.path(), "", None).is_err(), "nobody listens");
    for bad in [files(b"no", photo), files(audio, b"no")] {
        assert!(bad.join(dir.path(), "", told()).is_err());
    }
}
