//! A file that a path in a pane of another machine names. Rex copies it here, into a folder of
//! our own, and the copy opens in the app this computer has for it.
use super::*;
use crate::app::downloads::{failure_text, progress_text};
use crate::app::workspace::NoticeTone;
use rex_rune::{
    connection::{HostCommand, downloads::Request},
    download::{self, Failure, Reason, State, Transfer, name, size_text},
    links::{RemotePath, is_media},
    platform::dirs,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

/// How long a copy stays, for an app that still reads it.
const KEPT: Duration = Duration::from_secs(24 * 60 * 60);

pub const COPY_WARNING: &str = "Rex Rune copies the file to this computer and deletes the copy after a day. Trust both the file and the app. Launchers, installers, scripts and programs are only shown in their folder.";

/// The tooltip of a path.
pub fn remote_help(key: &str, file: &RemotePath, host: &str) -> String {
    let path = &file.names()[0];
    format!("{key}+click to open {path} from {host}")
}

pub struct RemoteFiles {
    /// Holds a folder for each copy, so two files of one name never meet.
    pub(in crate::app) folder: PathBuf,
    loading: Vec<Loading>,
    /// Transfers that are over. They are no downloads of his, so the list there leaves them out.
    over: HashSet<(HostId, u64)>,
}

impl Default for RemoteFiles {
    fn default() -> Self {
        Self {
            folder: dirs::cache().join("opened"),
            loading: Vec::new(),
            over: HashSet::new(),
        }
    }
}

struct Loading {
    host: HostId,
    session: String,
    block: String,
    file: RemotePath,
    /// Which of its names Rex is asked for now.
    tried: usize,
    /// Why the first one, the text's likeliest meaning, didn't open.
    refused: Option<String>,
    transfer: u64,
    /// His answer in the dialog: to see the copy in its folder, or to pick an app. None for a
    /// file that opens without a question.
    reveal: Option<bool>,
    folder: PathBuf,
    notice: u64,
}

/// Whether the content starts as a picture, video, sound or PDF does. The desktop can pick the
/// app by the content, so the name alone doesn't say what opens it.
fn holds_media(head: &[u8]) -> bool {
    const STARTS: [&[u8]; 21] = [
        b"\x89PNG\r\n\x1a\n",
        b"\xff\xd8\xff",
        b"GIF8",
        b"BM",
        b"II*\0",
        b"MM\0*",
        b"\0\0\x01\0",
        b"\xff\x0a",
        b"\0\0\0\x0cJXL ",
        b"\x1a\x45\xdf\xa3",
        b"OggS",
        b"fLaC",
        b"ID3",
        b"FORM",
        b"FLV\x01",
        b"\x30\x26\xb2\x75\x8e\x66\xcf\x11",
        b"\0\0\x01\xba",
        b"\0\0\x01\xb3",
        b"%PDF-",
        b"\xff\xf1",
        b"\xff\xf9",
    ];
    let boxed = |kind: &[u8]| head.get(4..8) == Some(kind);
    let riff = |kind: &[u8]| head.starts_with(b"RIFF") && head.get(8..12) == Some(kind);
    STARTS.iter().any(|start| head.starts_with(start))
        || [&b"ftyp"[..], b"moov", b"mdat", b"wide", b"free", b"skip"]
            .into_iter()
            .any(boxed)
        || [&b"WEBP"[..], b"WAVE", b"AVI "].into_iter().any(riff)
        // MP3 without a tag: eleven bits set, then layer III. UTF-16 text starts with ff fe.
        || matches!(head, [0xff, b, ..] if b & 0xe6 == 0xe2)
}

/// Whether this computer could run the content. Rex doesn't say if the file has an execute bit
/// on its own machine, so what it holds has to.
fn runs(head: &[u8]) -> bool {
    const STARTS: [&[u8]; 8] = [
        b"#!",
        b"\x7fELF",
        b"MZ",
        b"\xcf\xfa\xed\xfe",
        b"\xce\xfa\xed\xfe",
        b"\xca\xfe\xba\xbe",
        b"!<arch>\n",
        b"[Desktop Entry]",
    ];
    STARTS.iter().any(|start| head.starts_with(start))
}

fn head(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path)?.take(64).read_to_end(&mut head)?;
    Ok(head)
}

/// A new folder for one copy. Its real path, because neither a download nor the desktop portal
/// goes through a symbolic link.
fn folder_in(root: &Path) -> std::io::Result<PathBuf> {
    dirs::private(root)?;
    let folder = tempfile::Builder::new()
        .prefix("file-")
        .tempdir_in(root.canonicalize()?)?;
    Ok(folder.keep())
}

/// Deletes the copies in `root` that are older than [`KEPT`].
fn clean_up(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry.metadata().is_ok_and(|meta| {
            let age = meta.modified().ok().and_then(|at| at.elapsed().ok());
            meta.is_dir() && age.is_some_and(|age| age > KEPT)
        });
        if old && let Err(error) = std::fs::remove_dir_all(entry.path()) {
            log::warn!("an old copy of a file was not deleted: {error}");
        }
    }
}

/// Why nothing opened, and whether another meaning of the text can still be right.
fn refusal(host: &str, path: &str, failure: &Failure) -> (String, bool) {
    let name = name::sanitize(path);
    let path = download::display_text(path);
    match failure {
        Failure::Server(said)
            if said.starts_with("not found:") || said.ends_with(": not a directory") =>
        {
            (format!("Couldn't find {path} on {host}."), true)
        }
        Failure::Server(said) if said.ends_with("is a directory") => (
            format!("{path} on {host} is a folder. Rex Rune only opens files."),
            true,
        ),
        Failure::Server(said) if said.ends_with("permission denied") => (
            format!("Rex on {host} doesn't have permission to read {path}."),
            false,
        ),
        Failure::Server(said) if said.starts_with("not a regular file:") => (
            format!("Rex Rune can't open {path} on {host}. It isn't a regular file."),
            false,
        ),
        Failure::LowSpace { .. } => (disk_full(&name), false),
        Failure::ServerTooOld => (crate::app::downloads::too_old(host), false),
        Failure::Disconnected
        | Failure::ConnectionLost
        | Failure::Connection(_)
        | Failure::Closed { code: None, .. } => (
            format!(
                "The connection to {host} dropped while copying {name}. Nothing opened. \
                 Click the link again."
            ),
            false,
        ),
        other => (failed(&name, host, &failure_text(host, other)), false),
    }
}

fn failed(name: &str, host: &str, reason: &str) -> String {
    format!("Couldn't copy {name} from {host}: {reason}")
}

fn disk_full(name: &str) -> String {
    format!("This computer doesn't have enough free space for a copy of {name}.")
}

impl Workspace {
    /// The host of a pane whose files are on another machine, or behind a socket that isn't this
    /// computer's own. A path there is never one here.
    pub(super) fn remote_file_host(&self, id: HostId) -> Option<&HostState> {
        let host = self.hosts.get(self.host_index(id)?)?;
        (PORTAL_SUPPORTED && host.model.connected && self.local_file_host(id).is_none())
            .then_some(host)
    }

    /// The name of the machine that a link in this pane leads to, when it isn't this one.
    pub(in crate::app) fn link_machine(&self, id: HostId) -> Option<String> {
        self.remote_file_host(id)?;
        Some(self.settings.hosts[self.host_index(id)?].label.clone())
    }

    pub(super) fn remote_heading(&self, id: HostId) -> String {
        let host = self.link_machine(id).unwrap_or_default();
        format!("Open this file from {host}?")
    }

    /// Opens a file that needs no question. False leaves it to the dialog.
    pub(super) fn open_media(&mut self, key: &(HostId, String), target: &Target) -> bool {
        let Target::RemotePath(file) = target else {
            return false;
        };
        if self.link_epochs(key, target).is_none() {
            self.notify(super::CHANGED);
            return true;
        }
        let media = is_media(target.as_str());
        if media {
            self.load_remote_file(key, file.clone(), None);
        }
        media
    }

    pub(super) fn load_remote_file(
        &mut self,
        key: &(HostId, String),
        file: RemotePath,
        reveal: Option<bool>,
    ) {
        let (host, block) = key.clone();
        let place = self.input_session(&block);
        let Some((index, session)) = place.filter(|(i, _)| self.hosts[*i].id == host) else {
            self.notify(super::CHANGED);
            return;
        };
        let mut known = self.remote_files.loading.iter_mut();
        if let Some(known) = known.find(|l| l.host == host && l.file == file) {
            known.reveal = reveal;
            return;
        }
        let folder = match folder_in(&self.remote_files.folder) {
            Ok(folder) => folder,
            Err(error) => {
                let name = name::sanitize(&file.names()[0]);
                let host = &self.settings.hosts[index].label;
                self.notify(failed(&name, host, &error.to_string()));
                return;
            }
        };
        let text = self.loading_text(index, &file.names()[0], None);
        let notice = self.push_sticky_notice(&text, NoticeTone::Info);
        self.ask_for_file(Loading {
            host,
            session,
            block,
            file,
            tried: 0,
            refused: None,
            transfer: 0,
            reveal,
            folder,
            notice,
        });
    }

    fn loading_text(&self, index: usize, path: &str, progress: Option<String>) -> String {
        let (name, host) = (name::sanitize(path), &self.settings.hosts[index].label);
        match progress {
            None => format!("Copying {name} from {host}…"),
            Some(progress) => format!("Copying {name} from {host} · {progress}"),
        }
    }

    fn ask_for_file(&mut self, mut loading: Loading) {
        let Some(index) = self.host_index(loading.host) else {
            return;
        };
        loading.transfer = download::next_id();
        let request = Request::new(
            loading.transfer,
            &loading.session,
            &loading.block,
            &loading.file.names()[loading.tried],
            &loading.folder,
        );
        self.remote_files.loading.push(loading);
        self.send(index, HostCommand::Download(Box::new(request)));
    }

    /// Follows a transfer that a click on a path started. False for any other.
    pub(in crate::app) fn follow_remote_file(&mut self, index: usize, transfer: &Transfer) -> bool {
        let key = (self.hosts[index].id, transfer.id);
        if self.remote_files.over.contains(&key) {
            return true;
        }
        let mut loading = self.remote_files.loading.iter();
        let Some(at) = loading.position(|l| (l.host, l.transfer) == key) else {
            return false;
        };
        if let State::Receiving { received, hint } = transfer.state {
            let text = progress_text(received, hint);
            let text = self.loading_text(index, &transfer.display_name(), Some(text));
            let id = self.remote_files.loading[at].notice;
            if let Some(notice) = self.notices.iter_mut().find(|n| n.id == id) {
                notice.text = text;
            }
            return true;
        }
        if transfer.state == State::Requested {
            return true;
        }
        self.remote_files.over.insert(key);
        let mut loading = self.remote_files.loading.remove(at);
        let host = self.settings.hosts[index].label.clone();
        let failed = match &transfer.state {
            State::Saved { path, .. } => {
                self.dismiss_notice(loading.notice);
                self.open_copy(path, loading.reveal);
                return true;
            }
            State::Failed(failure) => {
                let (text, elsewhere) = refusal(&host, &transfer.requested, failure);
                let first = loading.refused.get_or_insert_with(|| text.clone()).clone();
                if elsewhere && loading.tried + 1 < loading.file.names().len() {
                    loading.tried += 1;
                    self.ask_for_file(loading);
                    return true;
                }
                // Another reason than that it isn't there says more about the file that is.
                Some(if elsewhere { first } else { text })
            }
            State::AwaitingConfirmation(question) => {
                self.send(index, HostCommand::DownloadCancel(transfer.id));
                let (name, size) = (transfer.display_name(), size_text(question.hint));
                Some(match question.reason {
                    Reason::Large => format!(
                        "{name} on {host} is {size}. That's too large to open directly. \
                         Use \"Download file…\" in the pane's menu."
                    ),
                    Reason::LowSpace => disk_full(&name),
                })
            }
            // He cancelled it himself, in Downloads.
            _ => None,
        };
        self.dismiss_notice(loading.notice);
        // A part that Rex Rune still deletes keeps the folder here until the next clean-up.
        let _ = std::fs::remove_dir(&loading.folder);
        if let Some(text) = failed {
            self.notify(text);
        }
        true
    }

    fn open_copy(&mut self, path: &Path, reveal: Option<bool>) {
        let head = head(path).unwrap_or_default();
        let copy = Target::LocalPath(path.to_string_lossy().into_owned());
        match reveal {
            Some(reveal) => self.send_to_portal(copy, reveal || runs(&head)),
            // A link there can lead to a file of another name.
            None if is_media(&path.to_string_lossy()) && holds_media(&head) => {
                self.open_in_app(path);
            }
            None => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if is_media(&name) {
                    self.warn(format!(
                        "{name} is empty or isn't what its name says. Rex Rune is showing it in its \
                         folder instead."
                    ));
                }
                self.send_to_portal(copy, true);
            }
        }
    }

    #[cfg(test)]
    fn open_in_app(&mut self, path: &Path) {
        self.opened_links.push(path.to_string_lossy().into_owned());
    }

    #[cfg(not(test))]
    fn open_in_app(&mut self, path: &Path) {
        use crate::app::platform::open;
        let opener = open::command(path);
        self.on_desktop("open the file", move || open::run(opener));
    }

    /// Whether the transfer is one of these, done with.
    pub(in crate::app) fn is_opened_file(&self, host: HostId, transfer: u64) -> bool {
        self.remote_files.over.contains(&(host, transfer))
    }

    pub(in crate::app) fn forget_remote_files(&mut self, host: HostId) {
        let files = &mut self.remote_files.loading;
        let gone: Vec<_> = files.extract_if(.., |l| l.host == host).collect();
        for loading in gone {
            self.dismiss_notice(loading.notice);
        }
    }

    /// From launch on, deletes copies once their day is over.
    pub(in crate::app) fn clean_up_remote_files(&self) {
        let root = self.remote_files.folder.clone();
        let _ = std::thread::Builder::new()
            .name("rex-old-copies".into())
            .spawn(move || {
                loop {
                    clean_up(&root);
                    std::thread::sleep(KEPT / 24);
                }
            });
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::app::scratch::Folder;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn copies_have_private_folders_that_go_after_a_day() {
        let scratch = Folder::new("copies");
        let root = scratch.path().join("opened");
        let [old, new] = [(); 2].map(|()| folder_in(&root).unwrap());
        assert_ne!(old, new);
        let mode = std::fs::metadata(&root).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        std::fs::write(old.join("a.png"), "old").unwrap();
        let yesterday = std::time::SystemTime::now() - KEPT - Duration::from_secs(60);
        let folder = std::fs::File::open(&old).unwrap();
        folder.set_modified(yesterday).unwrap();
        // What a link in there leads to is not ours.
        let other = scratch.path().join("other");
        std::fs::create_dir(&other).unwrap();
        std::os::unix::fs::symlink(&other, root.join("link")).unwrap();
        std::fs::File::open(&other)
            .unwrap()
            .set_modified(yesterday)
            .unwrap();
        clean_up(&root);
        assert!(!old.exists() && new.exists() && other.exists());
    }

    #[test]
    fn only_content_that_is_media_opens_without_a_question() {
        for head in [
            &b"\x89PNG\r\n\x1a\n"[..],
            b"\xff\xd8\xff\xe0",
            b"\0\0\0\x20ftypisom",
            b"RIFF\x10\0\0\0WEBPVP8 ",
            b"\x1a\x45\xdf\xa3",
            b"\xff\xfb\x90\x64",
            b"%PDF-1.7",
        ] {
            assert!(holds_media(head) && !runs(head), "{head:?}");
        }
        for head in [
            &b""[..],
            b"<svg onload=",
            b"<!doctype html>",
            b"#!/bin/sh",
            b"\x7fELF\x02",
            b"MZ\x90\0",
            b"PK\x03\x04",
            b"\xff\xfe<\0h\0",
        ] {
            assert!(!holds_media(head), "{head:?}");
        }
        for name in ["/a/b.PNG", "/a/b.c.mp4", "/a/.pdf"] {
            assert!(is_media(name), "{name}");
        }
        for name in [
            "/a/b.svg",
            "/a/b.html",
            "/a/png",
            "/a.png/b",
            "/a/b.sh",
            "/a/b.ts",
        ] {
            assert!(!is_media(name), "{name}");
        }
    }
}
