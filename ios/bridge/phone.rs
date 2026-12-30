//! The phone at the other end, which loses its connection often. A new connection takes over from
//! the one it lost, and what it sends again happens once.
use super::sync;
use anyhow::{Result, ensure};
use rex_rune::platform::dirs;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

/// How long a phone may say nothing. It asks after 10 seconds without news whether we are there.
pub const QUIET: Duration = Duration::from_secs(40);
/// How long the last connection may take to finish what it does and give the terminal back.
const HANDOVER: Duration = Duration::from_secs(5);

/// How the app started us: `rex-rune-mobile sync DEVICE TASKS`. An older app says nothing.
#[derive(Default)]
pub struct Phone {
    /// It keeps a copy and says what it took.
    pub sync: bool,
    /// Its name for itself, so that we know its last connection.
    pub device: Option<String>,
    /// The tags of the tasks that it has from its last connection.
    pub tasks: Vec<String>,
}

impl Phone {
    pub fn asked() -> Self {
        let words: Vec<String> = match std::env::var("SSH_ORIGINAL_COMMAND") {
            Ok(command) => command.split_whitespace().map(str::to_owned).collect(),
            Err(_) => std::env::args().collect(),
        };
        let sync = words.get(1).is_some_and(|word| word == "sync");
        let device = words.get(2).filter(|name| sync && is_id(name)).cloned();
        let tags = words.get(3).map_or(&[][..], |tags| tags.as_bytes());
        let tasks = tags
            .chunks(sync::TAG)
            .map(|tag| String::from_utf8_lossy(tag).into())
            .collect();
        Self {
            sync,
            device,
            tasks,
        }
    }
}

/// A UUID, so that it can name a file.
pub fn is_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// Ends the last connection of this phone, which can hang on for minutes and holds the size of the
/// open terminal. The phone has its place until the file closes.
pub fn take_place(folder: &Path, device: &str) -> Result<File> {
    dirs::private(folder)?;
    let mut place = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.join(device))?;
    let start = Instant::now();
    let mut asked = false;
    while place.try_lock().is_err() {
        let late = start.elapsed() > HANDOVER;
        ensure!(start.elapsed() < HANDOVER * 2, "the last connection stays");
        let mut pid = String::new();
        place.rewind()?;
        place.read_to_string(&mut pid)?;
        // Only who holds the lock writes its number, so it can't be that of another program.
        if (!asked || late)
            && let Ok(pid) = pid.parse::<i32>()
            && pid > 1
        {
            // SAFETY: kill takes plain numbers.
            unsafe { libc::kill(pid, if late { libc::SIGKILL } else { libc::SIGTERM }) };
            asked = true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    place.set_len(0)?;
    place.rewind()?;
    write!(place, "{}", std::process::id())?;
    Ok(place)
}

/// Tells when the next connection of this phone wants the place. Has to come before any other
/// thread, because each one takes over which signals it leaves alone.
pub fn replaced() -> Result<flume::Receiver<()>> {
    let (tx, rx) = flume::bounded(1);
    // SAFETY: the set is initialised before it is used, and belongs to the thread that waits.
    let set = unsafe {
        let mut set = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGTERM);
        let status = libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        ensure!(status == 0, "can't wait for a signal");
        set
    };
    std::thread::spawn(move || {
        let mut signal = 0;
        // SAFETY: as above.
        unsafe { libc::sigwait(&set, &mut signal) };
        let _ = tx.send(());
    });
    Ok(rx)
}

/// Does what he sent, unless an earlier connection has done it, and gives its answer then. It
/// happens never twice: without an answer from the earlier one, the phone hears that we don't know.
pub fn once(
    folder: &Path,
    ticket: Option<&str>,
    id: &str,
    act: impl FnOnce() -> Value,
) -> Result<Value> {
    let Some(ticket) = ticket else {
        return Ok(act());
    };
    ensure!(is_id(ticket), "invalid ticket");
    fs::create_dir_all(folder)?;
    let mut file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.join(ticket.to_lowercase()))?;
    file.lock()?;
    let mut before = String::new();
    file.read_to_string(&mut before)?;
    let mut answer = if before.is_empty() {
        file.write_all(b"begun")?;
        file.sync_all()?;
        let answer = act();
        write!(file, "{answer}")?;
        answer
    } else {
        before
            .strip_prefix("begun")
            .and_then(|answer| serde_json::from_str(answer).ok())
            .unwrap_or_else(|| json!({"accepted": false, "id": id}))
    };
    answer["ticket"] = json!(ticket);
    Ok(answer)
}

/// Forgets the tickets and files that no phone sends again.
pub fn clean(folder: &Path) {
    let old = SystemTime::now() - Duration::from_secs(24 * 60 * 60);
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        if file
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|at| at < old)
        {
            let _ = fs::remove_file(file.path());
        }
    }
}

/// Notes when the phone last sent anything, also in the middle of a large message.
pub struct Heard<R>(pub R, pub Arc<Mutex<Instant>>);

impl<R: Read> Read for Heard<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let count = self.0.read(buffer)?;
        *self.1.lock().expect("heard") = Instant::now();
        Ok(count)
    }
}

#[test]
fn what_the_phone_sends_again_happens_once() {
    let dir = tempfile::tempdir().unwrap();
    let ticket = Some("0A1B2C3D-0000-4000-8000-000000000001");
    let mut count = 0;
    for _ in 0..2 {
        let answer = once(dir.path(), ticket, "b", || {
            count += 1;
            json!({"accepted": true})
        });
        assert_eq!(answer.unwrap(), json!({"accepted": true, "ticket": ticket}));
    }
    assert_eq!(count, 1);

    // The connection ended in the middle, so nobody knows.
    let ticket = "0a1b2c3d-0000-4000-8000-000000000002";
    fs::write(dir.path().join(ticket), "begun").unwrap();
    let answer = once(dir.path(), Some(ticket), "b", || panic!("never again")).unwrap();
    assert_eq!(
        answer,
        json!({"accepted": false, "id": "b", "ticket": ticket})
    );

    assert!(
        once(
            dir.path(),
            Some("../../0000-4000-8000-000000000001aa"),
            "b",
            || json!({})
        )
        .is_err()
    );
    assert!(once(dir.path(), None, "b", || json!({"accepted": true})).is_ok());
}
