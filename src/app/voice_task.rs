//! A new task without a project. He speaks it, types it or both over the dimmed window, and the
//! command of `drop.json` ([`rex_rune::drops`]) works out where it goes and starts the agents. He
//! can choose the server, the agent, its model and the effort himself ([`choice`]) and add pictures
//! ([`images`]). The microphone in the bottom right corner opens it too.
use super::{
    activity::tab_facts,
    overlay::look,
    panel::PanelKind,
    platform::voice,
    projects::control,
    theme::*,
    voice_level::{self, Level},
    widgets::glyph,
    workspace::{HostId, NoticeTone, Workspace},
};
use rex_rune::drops::{self, Taker};
use rune::{El, Tx};
use std::{
    cell::Cell,
    collections::HashSet,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

mod choice;
mod images;
mod view;
use choice::{Choice, Menu};
use images::Image;
pub(super) use view::view;

pub(super) const ACTION: &str = "client.voice_task";
pub(super) const NAME: &str = "New task";
const BUTTON: &str = "voice-task";
/// The field with what he types.
const TEXT: &str = "task-text";
/// How high the microphone is, and the buttons of the card.
pub(super) const SIZE: f32 = 36.;
const SORTING_NOTE: &str = "Got your note. Sorting it out…";
const SORTING_TEXT: &str = "Got your task. Sorting it out…";
const KEPT: &str =
    "We couldn’t send your task, so we saved it. Click the microphone to send it again.";
/// The first agent usually runs within half a minute.
const PATIENCE: Duration = Duration::from_secs(90);

#[derive(Default)]
pub struct VoiceTask {
    taker: Option<Taker>,
    /// While the panel for it is open.
    composer: Option<Composer>,
    /// Sent, but the recorder still has to hand over the sound.
    sending: Vec<(u64, Draft)>,
    /// What he typed and pasted for a recording that got lost. The next one starts with it.
    unsent: Option<Draft>,
    sorting: Option<Sorting>,
    /// The folders that the command didn't take, and the notice about them.
    kept: Option<(Vec<PathBuf>, u64)>,
    /// Counts recordings, so what a cancelled one still brings is ignored.
    last: u64,
    /// Counts pastes and drops, for the same reason.
    reads: u64,
    /// Whether a search field is in the corner in this frame.
    pub(super) searched: Cell<bool>,
}

#[derive(Default)]
struct Composer {
    listens: Option<Listens>,
    /// Goes along with the text.
    recording: Option<Recording>,
    images: Vec<Image>,
    /// Pastes and files that aren't there yet.
    reads: Vec<u64>,
    /// Goes out once they are.
    sends: bool,
    choice: Choice,
    menu: Option<Menu>,
    /// The highlighted row of the open menu.
    row: usize,
    /// The field that gets the keyboard back.
    from: Option<String>,
}

struct Listens {
    id: u64,
    level: Level,
    recorder: voice::Recorder,
}

struct Recording {
    id: u64,
    length: Duration,
    /// None until the recorder has handed it over.
    sound: Option<Vec<u8>>,
}

#[derive(Default)]
struct Draft {
    text: String,
    images: Vec<Image>,
    choice: Choice,
}

/// The command reads a task and starts its agents.
struct Sorting {
    since: Instant,
    notice: u64,
    /// The tasks from here that ran before.
    before: HashSet<(HostId, String)>,
}

impl Composer {
    /// Ends the recording and keeps it in place of an earlier one.
    fn keep(&mut self) {
        if let Some(Listens {
            id,
            level,
            recorder,
        }) = self.listens.take()
        {
            recorder.finish();
            self.recording = Some(Recording {
                id,
                length: level.length(),
                sound: None,
            });
        }
    }

    fn speaks(&self) -> bool {
        self.listens.as_ref().is_some_and(|l| l.level.spoke())
    }
}

impl VoiceTask {
    /// Without `drop.json` beside the settings, or a recorder, there is no button.
    pub fn start(settings: &Path) -> Self {
        if !voice::SUPPORTED {
            return Self::default();
        }
        let path = settings.with_file_name("drop.json");
        let taker = Taker::read(&path)
            .inspect_err(|error| {
                if error.kind() != std::io::ErrorKind::NotFound {
                    eprintln!("{} is ignored: {error}", path.display());
                }
            })
            .ok();
        Self {
            taker,
            ..Self::default()
        }
    }

    fn hears(&mut self, id: u64) -> Option<&mut Level> {
        let listens = self.composer.as_mut()?.listens.as_mut();
        listens.filter(|l| l.id == id).map(|l| &mut l.level)
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn level(&mut self) -> Option<&mut Level> {
        self.hears(self.last)
    }

    /// A panel that closes drops what he didn't send, and its recorder.
    pub(super) fn leave(&mut self) {
        self.composer = None;
    }
}

impl Workspace {
    pub(super) fn composes_task(&self) -> bool {
        self.voice_task.composer.is_some()
    }

    /// Opens the field and listens at once. The same key then sends, or goes on to the projects
    /// while there is nothing to send.
    pub(super) fn new_task(&mut self, tx: &mut Tx) {
        if let Some(c) = &self.voice_task.composer {
            if self.has_task(c) {
                self.take_task_row();
                self.send_task(tx);
            } else {
                self.open_projects();
            }
            return;
        }
        if self.voice_task.taker.is_none() {
            self.open_projects();
            return;
        }
        if let Some((_, tab)) = self.recorded_for() {
            self.still_records(&tab);
            return;
        }
        if self.records() {
            self.still_records("your answer");
            return;
        }
        self.resend_tasks();
        let Draft {
            text,
            images,
            choice,
        } = self.voice_task.unsent.take().unwrap_or_default();
        self.open_panel(PanelKind::NewTask, NAME, &[("Task", "", &text)]);
        self.read_projects(true);
        self.voice_task.composer = Some(Composer {
            images,
            choice,
            from: tx.focused().map(str::to_owned),
            ..Composer::default()
        });
        self.listen_to_task();
    }

    fn close_task(&mut self, tx: &mut Tx) {
        let composer = self.voice_task.composer.take();
        self.close_panel(tx);
        if let Some(field) = composer.and_then(|c| c.from) {
            tx.focus(field, false);
        }
    }

    fn typed_task(&self) -> &str {
        let panel = self.panel.as_ref();
        panel.map_or("", |panel| panel.inputs[0].text.trim())
    }

    /// Whether there is more than silence to send.
    fn has_task(&self, c: &Composer) -> bool {
        c.speaks()
            || c.recording.is_some()
            || !c.images.is_empty()
            || !c.reads.is_empty()
            || !self.typed_task().is_empty()
    }

    /// Another recording replaces the one before once he is heard in it.
    fn listen_to_task(&mut self) {
        if let Some(panel) = &mut self.panel {
            panel.error = None;
        }
        self.voice_task.last += 1;
        let id = self.voice_task.last;
        let recorder = self.record(
            move |s, sound, _| s.task_recorded(id, sound),
            move |s| s.voice_task.hears(id),
        );
        if let Some(c) = &mut self.voice_task.composer {
            c.sends = false;
            c.listens = recorder.map(|recorder| Listens {
                id,
                level: Level::start().fills_from_left(),
                recorder,
            });
        }
    }

    /// The first letter ends the recording, which stays if he said something.
    pub(super) fn typed_into_task(&mut self) {
        let Some(c) = &mut self.voice_task.composer else {
            return;
        };
        if c.speaks() {
            c.keep();
        }
        c.listens = None;
    }

    fn send_task(&mut self, tx: &mut Tx) {
        let text = self.typed_task().to_owned();
        let Some(c) = &mut self.voice_task.composer else {
            return;
        };
        if !c.reads.is_empty() {
            c.sends = true;
            // He is done speaking.
            self.typed_into_task();
            return;
        }
        // On its own a recording goes out even if he was hardly heard.
        let alone = text.is_empty() && c.images.is_empty();
        if c.speaks() || alone && c.recording.is_none() {
            c.keep();
        }
        let recording = c.recording.take();
        if alone && recording.is_none() {
            return;
        }
        let draft = Draft {
            text,
            images: std::mem::take(&mut c.images),
            choice: std::mem::take(&mut c.choice),
        };
        self.close_task(tx);
        match recording {
            Some(Recording {
                id, sound: None, ..
            }) => self.voice_task.sending.push((id, draft)),
            Some(Recording { sound, .. }) => self.save_task(draft, sound),
            None => self.save_task(draft, None),
        }
    }

    fn task_recorded(&mut self, id: u64, sound: Option<Vec<u8>>) {
        let sending = &mut self.voice_task.sending;
        if let Some(i) = sending.iter().position(|(sent, _)| *sent == id) {
            let (_, draft) = sending.remove(i);
            if sound.is_some() {
                self.save_task(draft, sound);
                return;
            }
            self.lost_recording();
            self.voice_task.unsent =
                Some(draft).filter(|draft| !draft.text.is_empty() || !draft.images.is_empty());
            return;
        }
        let Some(c) = &mut self.voice_task.composer else {
            return;
        };
        if let Some(recording) = c.recording.as_mut().filter(|r| r.id == id)
            && sound.is_some()
        {
            recording.sound = sound;
        } else if c.listens.take_if(|l| l.id == id).is_some()
            || c.recording.take_if(|r| r.id == id).is_some()
        {
            c.sends = false;
            self.say_in_dialog(voice_level::lost(None));
        }
    }

    fn save_task(&mut self, draft: Draft, sound: Option<Vec<u8>>) {
        let task = self.task_of(&draft);
        let files = drops::Files {
            sound: sound.as_deref(),
            images: draft.images.iter().map(Image::file).collect(),
        };
        match drops::save(&self.drops, &task, &files) {
            Ok(folder) => self.give_task(folder),
            Err(error) => {
                self.notify(format!("Couldn’t save your task. {error}"));
                self.voice_task.unsent = Some(draft);
            }
        }
    }

    fn give_task(&mut self, folder: PathBuf) {
        let Some(taker) = self.voice_task.taker.clone() else {
            return;
        };
        self.end_sorting();
        let words = if folder.join(drops::NOTE).exists() {
            SORTING_NOTE
        } else {
            SORTING_TEXT
        };
        self.voice_task.sorting = Some(Sorting {
            since: Instant::now(),
            notice: self.push_sticky_notice(words, NoticeTone::Info),
            before: self.spoken_tasks(),
        });
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            if let Err(error) = taker.take(&folder) {
                eprintln!("{}: {error}", folder.display());
                handle.update(move |s, _| s.keep_tasks(vec![folder]));
            }
        });
    }

    pub(super) fn keep_tasks(&mut self, mut folders: Vec<PathBuf>) {
        self.end_sorting();
        if let Some((before, _)) = self.voice_task.kept.take() {
            folders.extend(before);
        }
        // The same words again only move their notice.
        let notice = self.push_sticky_notice(KEPT, NoticeTone::Warning);
        self.voice_task.kept = Some((folders, notice));
    }

    fn resend_tasks(&mut self) -> bool {
        let Some((folders, notice)) = self.voice_task.kept.take() else {
            return false;
        };
        self.dismiss_notice(notice);
        for folder in folders {
            self.give_task(folder);
        }
        true
    }

    fn end_sorting(&mut self) -> bool {
        let sorting = self.voice_task.sorting.take();
        if let Some(sorting) = &sorting {
            self.dismiss_notice(sorting.notice);
        }
        sorting.is_some()
    }

    /// The files stay, as those of a task that went out do.
    pub(super) fn close_voice_task_notice(&mut self, id: u64) {
        self.voice_task.kept.take_if(|(_, notice)| *notice == id);
    }

    fn spoken_tasks(&self) -> HashSet<(HostId, String)> {
        let hosts = self.hosts.iter();
        hosts
            .flat_map(|host| {
                let windows = host.model.views.values().flat_map(|view| &view.windows);
                let spoken = windows.filter(|w| tab_facts(&host.model, w).voice);
                spoken.filter_map(|w| Some((host.id, w.window_id.clone()?)))
            })
            .collect()
    }

    /// The field keeps the keyboard. The words about sorting go once a new task is in the list.
    pub(super) fn poll_voice_task(&mut self, tx: &mut Tx) -> bool {
        let composer = self.voice_task.composer.as_ref();
        if composer.is_some() && !tx.focus_within(TEXT) {
            tx.focus(TEXT, false);
        }
        let listens = composer.and_then(|c| c.listens.as_ref());
        let moved = listens.is_some_and(|l| l.level.tick(tx));
        // Newer notices can push out the one that a saved task needs.
        let shows = |id: u64| self.notices.iter().any(|n| n.id == id);
        if let Some((folders, _)) = self.voice_task.kept.take_if(|(_, id)| !shows(*id)) {
            self.keep_tasks(folders);
            return true;
        }
        let Some(sorting) = &self.voice_task.sorting else {
            return moved;
        };
        let left = PATIENCE.saturating_sub(sorting.since.elapsed());
        if left.is_zero() || !self.spoken_tasks().is_subset(&sorting.before) {
            return self.end_sorting();
        }
        tx.wake_after(left);
        moved
    }
}

/// Opens the field, in the bottom right corner of the panes. Only where a command takes a task.
pub(super) fn button(s: &Workspace) -> Option<El> {
    s.voice_task.taker.as_ref().filter(|_| !s.composes_task())?;
    let button = control(BUTTON, NAME, |s, tx| {
        if !s.resend_tasks() {
            s.new_task(tx);
        }
    })
    .tab_index(-1)
    .size(SIZE, SIZE)
    .center()
    .radius(SIZE / 2.)
    .fill(rgb(popover()))
    .border(1., border_strong())
    .hover(rgb(mix(ink(), popover(), 0.1)))
    .help(s.shortcut_help(NAME, ACTION))
    .child(glyph(&look::MIC, 17., rgb(list_inks().sec)));
    Some(button)
}
