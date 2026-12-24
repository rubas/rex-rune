//! A file that a path in a pane of another machine names. Rex copies it here, into a folder of
//! our own, and the copy opens in the app this computer has for it.
use super::*;
use crate::app::downloads::{failure_text, progress_text};
use crate::app::workspace::NoticeTone;
use rex_rune::{
    connection::{HostCommand, downloads::Request},
    download::{self, Failure, Reason, State, Transfer, name, size_text},
    links::{Media, RemotePath},
    platform::dirs,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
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
}

impl Default for RemoteFiles {
    fn default() -> Self {
        Self {
            folder: dirs::cache().join("opened"),
            loading: Vec::new(),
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
    cancelled: bool,
}

/// What the content is, by its start. `xdg-open` picks the app by what `file` says of the content,
/// so each start here is one that `file` gives the same kind or doesn't know, whatever follows it:
/// `BM<html>` is a web page to it, and `MZ..free` a program.
fn content(head: &[u8]) -> Option<Media> {
    let at = |i: usize, text: &[u8]| head.get(i..).is_some_and(|rest| rest.starts_with(text));
    let any = |i: usize, texts: &[&[u8]]| texts.iter().any(|text| at(i, text));
    let start = &head[..head.len().min(64)];
    let holds = |text: &[u8]| start.windows(text.len()).any(|part| part == text);
    const PICTURES: [&[u8]; 8] = [
        b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR",
        b"\xff\xd8\xff",
        b"GIF87a",
        b"GIF89a",
        b"II*\0",
        b"MM\0*",
        b"\xff\x0a",
        b"\0\0\0\x0cJXL \r\n\x87\n",
    ];
    const PLAYABLES: [&[u8]; 9] = [
        b"fLaC",
        b"FLV\x01",
        b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\x00\xaa\x00\x62\xce\x6c",
        b"\0\0\x01\xba",
        b"\0\0\x01\xb3",
        b"\xff\xf0",
        b"\xff\xf1",
        b"\xff\xf8",
        b"\xff\xf9",
    ];
    const PICTURE_BRANDS: [&[u8]; 13] = [
        b"heic", b"heix", b"heim", b"heis", b"hevc", b"mif1", b"msf1", b"avif", b"avis", b"jp2 ",
        b"jpx ", b"jpm ", b"crx ",
    ];
    const OGG: [&[u8]; 6] = [
        b"\x01vorbis",
        b"\x80theora",
        b"OpusHead",
        b"\x7fFLAC",
        b"Speex   ",
        b"fishead\0",
    ];
    let bitmap = at(0, b"BM")
        && at(6, &[0; 4])
        && matches!(
            head.get(14..18),
            Some([12 | 40 | 52 | 56 | 64 | 108 | 124, 0, 0, 0])
        );
    let boxed = at(0, b"\0") && any(4, &[b"ftyp", b"moov", b"mdat", b"wide"]);
    // MP3 without a tag: a real MPEG version, layer III, a bitrate and a sample rate.
    let mp3 = matches!(head, [0xff, b, c, ..] if b & 0xe6 == 0xe2 && b & 0x18 != 0x08
        && !matches!(c >> 4, 0 | 15) && c & 0x0c != 0x0c);
    if any(0, &PICTURES)
        || bitmap
        || at(0, b"RIFF") && at(8, b"WEBP")
        || boxed && at(4, b"ftyp") && any(8, &PICTURE_BRANDS)
    {
        Some(Media::Picture)
    } else if any(0, &PLAYABLES)
        || boxed
        || mp3
        || at(0, b"RIFF") && any(8, &[b"WAVE", b"AVI "])
        || at(0, b"FORM") && any(8, &[b"AIFF", b"AIFC"])
        || at(0, b"\x1a\x45\xdf\xa3")
            && (holds(b"\x42\x82\x88matroska") || holds(b"\x42\x82\x84webm"))
        || at(0, b"OggS\0") && any(28, &OGG)
        || matches!(head, [b'I', b'D', b'3', 2..=4, 0, ..])
    {
        Some(Media::Playable)
    } else {
        at(0, b"%PDF-").then_some(Media::Pdf)
    }
}

/// Whether this computer could run the content. Rex doesn't say if the file has an execute bit
/// on its own machine, so what it holds has to.
fn runs(head: &[u8]) -> bool {
    const STARTS: [&[u8]; 7] = [
        b"#!",
        b"\x7fELF",
        b"MZ",
        b"\xcf\xfa\xed\xfe",
        b"\xce\xfa\xed\xfe",
        b"\xca\xfe\xba\xbe",
        b"!<arch>\n",
    ];
    if STARTS.iter().any(|start| head.starts_with(start)) {
        return true;
    }
    // A launcher can start with a byte order mark, blank lines and comments.
    let text = head.strip_prefix(b"\xef\xbb\xbf").unwrap_or(head);
    let mut lines = text.split(|b| *b == b'\n').map(<[u8]>::trim_ascii);
    match lines.find(|line| !line.is_empty() && !line.starts_with(b"#")) {
        Some(line) => line.starts_with(b"[Desktop Entry]"),
        // What comes after that many of them isn't known.
        None => head.len() == HEAD,
    }
}

const HEAD: usize = 64 * 1024;

fn head(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut head = Vec::new();
    let file = std::fs::File::open(path)?;
    file.take(HEAD as u64).read_to_end(&mut head)?;
    Ok(head)
}

/// A new folder for one copy, named for the second it was made in. Its real path, because neither
/// a download nor the desktop portal goes through a symbolic link.
fn folder_in(root: &Path) -> std::io::Result<PathBuf> {
    dirs::private(root)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let folder = tempfile::Builder::new()
        .prefix(&format!("file-{}-", now.unwrap_or_default().as_secs()))
        .tempdir_in(root.canonicalize()?)?;
    Ok(folder.keep())
}

/// The time in the name of a copy's folder.
fn made(folder: &Path) -> Option<SystemTime> {
    let name = folder.file_name()?.to_str()?.strip_prefix("file-")?;
    let (seconds, _) = name.split_once('-')?;
    Some(UNIX_EPOCH + Duration::from_secs(seconds.parse().ok()?))
}

/// Gives the copy the time of its folder. A file with another one is his: he changed the copy, or
/// saved something beside it.
fn mark(copy: &Path) -> std::io::Result<()> {
    let made = copy.parent().and_then(made).unwrap_or(UNIX_EPOCH);
    std::fs::File::open(copy)?.set_modified(made)
}

/// Deletes the copies in `root` that are older than [`KEPT`], and nothing of his.
fn clean_up(root: &Path) {
    // Where a link leads to, or a folder with no fixed place, is not ours.
    let ours = std::fs::symlink_metadata(root).is_ok_and(|meta| meta.is_dir());
    if !root.is_absolute() || !ours {
        return;
    }
    let entries = |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in entries(root) {
        let folder = entry.path();
        let Some(made) = made(&folder).filter(|at| at.elapsed().is_ok_and(|age| age > KEPT)) else {
            continue;
        };
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        for file in entries(&folder) {
            let ours = |meta: std::fs::Metadata| {
                meta.is_file() && meta.modified().is_ok_and(|at| at == made)
            };
            if file.metadata().is_ok_and(ours)
                && let Err(error) = std::fs::remove_file(file.path())
            {
                log::warn!("an old copy of a file was not deleted: {error}");
            }
        }
        // It stays while a file of his is in it.
        let _ = std::fs::remove_dir(&folder);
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

fn ending(name: &Path) -> Option<String> {
    Some(name.extension()?.to_string_lossy().to_ascii_lowercase())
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

    fn host_label(&self, id: HostId) -> &str {
        let index = self.host_index(id);
        index.map_or("", |i| &self.settings.hosts[i].label)
    }

    pub(super) fn remote_heading(&self, id: HostId) -> String {
        format!("Open this file from {}?", self.host_label(id))
    }

    /// Loads a file that needs no question. False leaves it to the dialog.
    pub(super) fn load_media(&mut self, key: &(HostId, String), target: &Target) -> bool {
        let Target::RemotePath(file) = target else {
            return false;
        };
        if self.link_epochs(key, target).is_none() {
            self.notify(super::CHANGED);
            return true;
        }
        let media = Media::of_name(target.as_str()).is_some();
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
        // Two files of one name have the same text, but each needs a notice of its own.
        let notice = self.push_sticky_notice(&folder.to_string_lossy(), NoticeTone::Info);
        let text = self.loading_text(index, &file.names()[0], None);
        self.update_loading(notice, text);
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
            cancelled: false,
        });
    }

    fn update_loading(&mut self, notice: u64, text: String) {
        if let Some(notice) = self.notices.iter_mut().find(|n| n.id == notice) {
            notice.text = text;
        }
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
        let mut request = Request::new(
            loading.transfer,
            &loading.session,
            &loading.block,
            &loading.file.names()[loading.tried],
            &loading.folder,
        );
        request.temporary = true;
        self.remote_files.loading.push(loading);
        self.send(index, HostCommand::Download(Box::new(request)));
    }

    /// Follows a transfer that a click on a path started. False for any other.
    pub(in crate::app) fn follow_remote_file(&mut self, index: usize, transfer: &Transfer) -> bool {
        if !transfer.temporary {
            return false;
        }
        let key = (self.hosts[index].id, transfer.id);
        let mut loading = self.remote_files.loading.iter();
        let Some(at) = loading.position(|l| (l.host, l.transfer) == key) else {
            return true;
        };
        if let State::Receiving { received, hint } = transfer.state {
            let text = progress_text(received, hint);
            let text = self.loading_text(index, &transfer.display_name(), Some(text));
            self.update_loading(self.remote_files.loading[at].notice, text);
            return true;
        }
        if transfer.state == State::Requested {
            return true;
        }
        let mut loading = self.remote_files.loading.remove(at);
        let (host, name) = (
            self.settings.hosts[index].label.clone(),
            transfer.display_name(),
        );
        let failed = match &transfer.state {
            State::Saved { path, .. } if loading.cancelled => {
                let _ = std::fs::remove_file(path);
                None
            }
            _ if loading.cancelled => None,
            State::Saved {
                path,
                bytes,
                short_of: Some(size),
            } => {
                let _ = std::fs::remove_file(path);
                let (received, size) = (size_text(*bytes), size_text(*size));
                Some(format!(
                    "{name} on {host} shrank while Rex Rune copied it. Only {received} of {size} \
                     arrived. Nothing opened. The partial copy was deleted. Click the link again."
                ))
            }
            State::Saved { path, .. } => {
                self.dismiss_notice(loading.notice);
                if let Err(error) = mark(path) {
                    log::warn!("the copy of a file will stay: {error}");
                }
                // Rex can call the file something else than the path he clicked does.
                if ending(path) != ending(Path::new(&name::sanitize(&transfer.requested))) {
                    let asked = download::display_text(&transfer.requested);
                    self.warn(format!(
                        "{asked} on {host} arrived as {name}. The file extension doesn't match. \
                         Rex Rune is showing the copy in its folder instead of opening it."
                    ));
                    self.use_copy(path, true);
                } else if let Some(reveal) = loading.reveal {
                    self.use_copy(path, reveal);
                } else {
                    self.open_or_ask(key.0, &transfer.requested, path);
                }
                return true;
            }
            State::Failed(failure) => {
                let (text, elsewhere) = refusal(&host, &transfer.requested, failure);
                let first = loading.refused.get_or_insert_with(|| text.clone()).clone();
                let next = loading.file.after(loading.tried).filter(|_| elsewhere);
                if let Some(next) = next {
                    if Media::of_name(&next.names()[0]).is_some() {
                        loading.tried += 1;
                        self.ask_for_file(loading);
                        return true;
                    }
                    self.dismiss_notice(loading.notice);
                    let _ = std::fs::remove_dir(&loading.folder);
                    self.ask_about(&(loading.host, loading.block), next);
                    return true;
                }
                // Another reason than that it isn't there says more about the file that is.
                Some(if elsewhere { first } else { text })
            }
            State::AwaitingConfirmation(question) => {
                self.send(index, HostCommand::DownloadCancel(transfer.id));
                let size = size_text(question.hint);
                Some(match question.reason {
                    Reason::Large => format!(
                        "{name} on {host} is {size}. That's too large to open directly. \
                         Use \"Download file…\" in the pane's menu."
                    ),
                    Reason::LowSpace => disk_full(&name),
                })
            }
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

    /// Cancel in Downloads means the file he clicked, so no other meaning of the text is tried.
    pub(in crate::app) fn cancel_remote_file(&mut self, host: HostId, transfer: u64) {
        let mut loading = self.remote_files.loading.iter_mut();
        if let Some(loading) = loading.find(|l| (l.host, l.transfer) == (host, transfer)) {
            loading.cancelled = true;
        }
    }

    /// Asks about the next file that the text can mean, by its own name, before it is copied.
    fn ask_about(&mut self, key: &(HostId, String), file: RemotePath) {
        if self.panel.is_some() {
            let name = name::sanitize(&file.names()[0]);
            let host = self.host_label(key.0);
            self.notify(format!(
                "Rex Rune can't ask whether to copy and open {name} from {host} while another \
                 dialog is open. Nothing was copied or opened. Click the link again once that \
                 dialog is closed."
            ));
            return;
        }
        self.activate_link(key, Target::RemotePath(file));
    }

    /// Opens a copy that he was not asked about if it is what its name says, and asks otherwise.
    fn open_or_ask(&mut self, id: HostId, there: &str, copy: &Path) {
        let head = head(copy).unwrap_or_default();
        let name = copy.file_name().unwrap_or_default().to_string_lossy();
        if content(&head).is_some_and(|kind| Media::of_name(&name) == Some(kind)) && !runs(&head) {
            self.open_in_app(copy);
            return;
        }
        if self.panel.is_some() {
            let host = self.host_label(id);
            self.notify(format!(
                "{name} arrived from {host}. Nothing opened. Rex Rune can't ask how to open it \
                 while another dialog is open. Click the link again once that dialog is closed."
            ));
            return;
        }
        self.warn(format!(
            "{name} is empty or isn't what its name says. Rex Rune is asking before opening it."
        ));
        let link = PendingLink {
            target: Target::RemotePath(RemotePath::exact(there)),
            key: (id, String::new()),
            terminal: Weak::new(),
            epochs: (0, 0, 0),
            copy: Some(copy.to_owned()),
        };
        self.open_panel(PanelKind::OpenLink(link), &self.remote_heading(id), &[]);
    }

    /// Does with a copy what he chose in the dialog. One that can't be read may be anything.
    pub(super) fn use_copy(&mut self, copy: &Path, reveal: bool) {
        let opens = !reveal && head(copy).is_ok_and(|head| !runs(&head));
        let copy = Target::LocalPath(copy.to_string_lossy().into_owned());
        self.send_to_portal(copy, !opens);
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
    fn only_our_copies_go_after_a_day() {
        let scratch = Folder::new("copies");
        let root = scratch.path().join("opened");
        let new = folder_in(&root).unwrap();
        assert!(made(&new).unwrap().elapsed().unwrap() < Duration::from_secs(60));
        let mode = std::fs::metadata(&root).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);

        let long_ago = SystemTime::now().duration_since(UNIX_EPOCH).unwrap() - KEPT;
        let folder = |name: &str| {
            let folder = root.join(format!("file-{}-{name}", long_ago.as_secs() - 60));
            std::fs::create_dir(&folder).unwrap();
            folder
        };
        let copy = |folder: &Path| {
            let copy = folder.join("a.pdf");
            std::fs::write(&copy, "theirs").unwrap();
            mark(&copy).unwrap();
            copy
        };
        let (alone, beside, changed) = (folder("alone"), folder("beside"), folder("changed"));
        copy(&alone);
        let gone = copy(&beside);
        // His notes on the PDF, saved beside it and in it.
        std::fs::write(beside.join("a with notes.pdf"), "his").unwrap();
        std::fs::write(copy(&changed), "his").unwrap();
        let fresh = copy(&new);
        // Neither what a link in there leads to nor a folder of another name is ours.
        let other = scratch.path().join("other");
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join("a.pdf"), "his").unwrap();
        let link = root.join(format!("file-{}-link", long_ago.as_secs() - 60));
        std::os::unix::fs::symlink(&other, &link).unwrap();
        mark(&link.join("a.pdf")).unwrap();
        std::fs::create_dir(root.join("1000-notes")).unwrap();

        clean_up(&root);
        assert!(!alone.exists() && !gone.exists());
        for kept in [
            beside.join("a with notes.pdf"),
            changed.join("a.pdf"),
            fresh,
            other.join("a.pdf"),
            root.join("1000-notes"),
        ] {
            assert!(kept.exists(), "{kept:?}");
        }
    }

    #[test]
    fn a_launcher_is_one_behind_its_comments() {
        for text in [
            "[Desktop Entry]\nType=Application",
            "\u{feff}[Desktop Entry]\n",
            "\n\r\n# Notes\n  # more\n[Desktop Entry]\n",
            "\u{feff}\n#\n[Desktop Entry]",
        ] {
            assert!(runs(text.as_bytes()), "{text:?}");
        }
        for text in ["", "# Notes\n", "Notes\n[Desktop Entry]\n", "\n\n"] {
            assert!(!runs(text.as_bytes()), "{text:?}");
        }
        // Nobody reads on to where the comments end.
        assert!(runs("# a\n".repeat(HEAD / 4).as_bytes()));
    }

    #[test]
    fn clean_up_stays_out_of_a_linked_or_relative_folder() {
        let scratch = Folder::new("linked");
        let real = scratch.path().join("real");
        let old = real.join("file-1000-old");
        std::fs::create_dir_all(&old).unwrap();
        let link = scratch.path().join("opened");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        clean_up(&link);
        clean_up(Path::new("target"));
        assert!(old.exists());
        clean_up(&real);
        assert!(!old.exists());
    }

    #[test]
    fn only_content_of_the_kind_in_the_name_opens_without_a_question() {
        // Each of the first kind is media to `file --mime-type`, too, and none of the second is.
        for (kind, head) in [
            (Media::Picture, &b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR"[..]),
            (Media::Picture, b"\xff\xd8\xff\xe0"),
            (Media::Picture, b"BM\x46\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0"),
            (Media::Playable, b"\0\0\0\x20ftypisom"),
            (Media::Picture, b"RIFF\x10\0\0\0WEBPVP8 "),
            (Media::Playable, b"FORM\0\0\0\x10AIFF"),
            (
                Media::Playable,
                b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01\x42\x82\x84webm",
            ),
            (
                Media::Playable,
                b"OggS\0\x02\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x01\x13OpusHead",
            ),
            (Media::Playable, b"ID3\x04\0\0"),
            (Media::Playable, b"\xff\xfb\x90\x64"),
            (Media::Picture, b"\0\0\0\x18ftypavif"),
            (Media::Pdf, b"%PDF-1.7"),
        ] {
            assert_eq!(content(head), Some(kind), "{head:?}");
            assert!(!runs(head), "{head:?}");
        }
        for head in [
            &b""[..],
            b"<svg onload=",
            b"<!doctype html>",
            b"#!/bin/sh",
            b"\x7fELF\x02",
            b"MZ\x90\0",
            b"MZ\0\0free",
            b"MZ\0\0ftypisom",
            b"<h1>free</h1><script>",
            b"BM<html><script>",
            b"\x89PNG\r\n\x1a\n<html>",
            b"\x1a\x45\xdf\xa3<html>",
            b"OggS<html>",
            b"ID3<html>",
            b"FORM<html>",
            b"PK\x03\x04",
            b"\xff\xfe<\0h\0",
            b"\xff\xea\x90\x64",
        ] {
            assert_eq!(content(head), None, "{head:?}");
        }
        for name in ["/a/b.PNG", "/a/b.c.mp4", "/a/b.pdf"] {
            assert!(Media::of_name(name).is_some(), "{name}");
        }
        for name in [
            "/a/b.svg",
            "/a/b.m3u",
            "/a/.pdf",
            ".png",
            "/a/b.html",
            "/a/png",
            "/a.png/b",
            "/a/b.sh",
            "/a/b.ts",
        ] {
            assert!(Media::of_name(name).is_none(), "{name}");
        }
    }
}
