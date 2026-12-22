use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

pub fn agent(host: &HostConnection, id: &str) -> Option<u64> {
    let m = host.model.lock().ok()?;
    if m.programs.get(id)? != "codex" || m.facts(id).model.as_deref() != Some("astra") {
        return None;
    }
    m.foreground.get(id)?.first().copied()
}

fn save(root: &std::path::Path, audio: &str) -> Result<String> {
    let bytes = STANDARD.decode(audio)?;
    ensure!(bytes.get(4..8) == Some(b"ftyp"), "expected M4A");
    let folder = root.join(".cache/tasks/rex-voice");
    std::fs::create_dir_all(&folder)?;
    let mut file = tempfile::Builder::new()
        .prefix("note-")
        .suffix(".m4a")
        .tempfile_in(folder)?;
    file.write_all(&bytes)?;
    let (_, path) = file.keep()?;
    let name = path.file_name().unwrap().to_string_lossy();
    Ok(format!(
        "Listen to my voice note at ~/.cache/tasks/rex-voice/{name} with functions.exec audio() (audio/mp4, base64 without whitespace). Follow it directly without transcribing."
    ))
}

pub fn message(audio: &str) -> Result<Vec<Part>> {
    let home = std::env::home_dir().context("no home directory")?;
    Ok(vec![
        Part::new().paste(save(&home, audio)?),
        Part::new().key("enter"),
    ])
}

#[test]
fn only_the_generated_filename_reaches_the_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let data = b"\0\0\0\x18ftypM4A secret";
    let prompt = save(dir.path(), &STANDARD.encode(data)).unwrap();
    assert!(!prompt.contains("secret"));
    let path = prompt
        .split_whitespace()
        .find_map(|w| w.strip_prefix("~/"))
        .unwrap();
    assert_eq!(std::fs::read(dir.path().join(path)).unwrap(), data);
    assert!(save(dir.path(), "bad data").is_err());
    assert!(save(dir.path(), "Zm9v").is_err());
}
