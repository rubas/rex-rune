//! A new task that he only speaks. He chooses neither server nor project: the command of
//! `drop.json` ([`rex_rune::drops`]) listens to the recording and starts the agents. The button is
//! in the bottom right corner, where the bar of [`voice_level`] then shows how he is heard.
use super::{
    activity::tab_facts,
    find::Corner,
    overlay::look,
    platform::voice,
    projects::control,
    theme::*,
    voice_level::Level,
    widgets::glyph,
    workspace::{HostId, NoticeTone, Workspace},
};
use rex_rune::drops::{self, Taker};
use rune::{El, Tx, text};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) const ACTION: &str = "client.voice_task";
pub(super) const NAME: &str = "New task by voice";
const SEND: &str = "Send";
const BUTTON: &str = "voice-task";
/// How high the microphone is, and the button that sends.
pub(super) const SIZE: f32 = 36.;
/// What the recording is for, where the name of a tab stands for others.
const ABOUT: &str = "New task";
const SORTING: &str = "Got your note. Sorting it out…";
const KEPT: &str =
    "Your voice note didn’t go through, so we saved it. Click the microphone to send it again.";
/// The first agent usually runs within half a minute.
const PATIENCE: Duration = Duration::from_secs(90);

#[derive(Default)]
pub struct VoiceTask {
    taker: Option<Taker>,
    capture: Option<Capture>,
    sorting: Option<Sorting>,
    /// The folders of the recordings that the command didn't take, and the notice about them.
    kept: Option<(Vec<PathBuf>, u64)>,
    /// Counts recordings, so what a cancelled one still brings is ignored.
    last: u64,
}

struct Capture {
    id: u64,
    level: Level,
    /// None once he sent it, until the recorder has handed it over.
    recorder: Option<voice::Recorder>,
}

/// The command listens to a recording and starts its agents.
struct Sorting {
    since: Instant,
    notice: u64,
    /// The spoken tasks that ran before.
    before: HashSet<(HostId, String)>,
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

    pub(super) fn hears(&mut self, id: u64) -> Option<&mut Level> {
        let capture = self.capture.as_mut().filter(|r| r.id == id)?;
        Some(&mut capture.level)
    }

    pub(super) fn level(&self) -> Option<&Level> {
        let open = self.capture.as_ref().filter(|r| r.recorder.is_some());
        open.map(|r| &r.level)
    }
}

impl Workspace {
    /// Why he can't speak a task here.
    pub(super) fn voice_task_blocked(&self) -> Option<&'static str> {
        super::compatibility::unsupported(ACTION).or_else(|| {
            let none = self.voice_task.taker.is_none();
            none.then_some("Name a command for spoken tasks in drop.json first.")
        })
    }

    pub(super) fn toggle_voice_task(&mut self) {
        if let Some(reason) = self.voice_task_blocked() {
            self.inform(reason);
            return;
        }
        if let Some(capture) = &mut self.voice_task.capture {
            if let Some(recorder) = capture.recorder.take() {
                recorder.finish();
            }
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
        if let Some((folders, notice)) = self.voice_task.kept.take() {
            self.dismiss_notice(notice);
            for folder in folders {
                self.give_voice_task(folder);
            }
            return;
        }
        self.voice_task.last += 1;
        let id = self.voice_task.last;
        let recorder = self.record(
            move |s, sound, _| s.voice_task_ended(id, sound),
            move |s| s.voice_task.hears(id),
        );
        self.voice_task.capture = recorder.map(|recorder| Capture {
            id,
            level: Level::start(),
            recorder: Some(recorder),
        });
    }

    pub(super) fn recorded_task(&self) -> Option<(&Level, String)> {
        Some((self.voice_task.level()?, ABOUT.into()))
    }

    pub(super) fn cancel_voice_task(&mut self) {
        self.voice_task.capture.take_if(|r| r.recorder.is_some());
    }

    /// Esc cancels while the terminals have the keyboard. Copy mode needs the key itself.
    pub(super) fn escape_voice_task(&mut self) -> bool {
        let covered = self.panel.is_some() || self.overlay.is_some() || self.page.is_shown();
        let escapes = self.voice_task.level().is_some() && !covered && !self.in_copy_mode();
        if escapes {
            self.cancel_voice_task();
        }
        escapes
    }

    fn voice_task_ended(&mut self, id: u64, sound: Option<Vec<u8>>) {
        let Some(r) = self.voice_task.capture.take_if(|r| r.id == id) else {
            return;
        };
        let Some(sound) = sound.filter(|_| r.recorder.is_none()) else {
            self.lost_recording();
            return;
        };
        match drops::save(&self.drops, &sound) {
            Ok(folder) => self.give_voice_task(folder),
            Err(error) => self.notify(format!("Couldn’t save your voice note. {error}")),
        }
    }

    fn give_voice_task(&mut self, folder: PathBuf) {
        let Some(taker) = self.voice_task.taker.clone() else {
            return;
        };
        self.end_sorting();
        self.voice_task.sorting = Some(Sorting {
            since: Instant::now(),
            notice: self.push_sticky_notice(SORTING, NoticeTone::Info),
            before: self.spoken_tasks(),
        });
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            if let Err(error) = taker.take(&folder) {
                eprintln!("{}: {error}", folder.display());
                handle.update(move |s, _| s.keep_voice_task(vec![folder]));
            }
        });
    }

    pub(super) fn keep_voice_task(&mut self, mut folders: Vec<PathBuf>) {
        self.end_sorting();
        if let Some((before, _)) = self.voice_task.kept.take() {
            folders.extend(before);
        }
        // The same words again only move their notice.
        let notice = self.push_sticky_notice(KEPT, NoticeTone::Warning);
        self.voice_task.kept = Some((folders, notice));
    }

    fn end_sorting(&mut self) -> bool {
        let sorting = self.voice_task.sorting.take();
        if let Some(sorting) = &sorting {
            self.dismiss_notice(sorting.notice);
        }
        sorting.is_some()
    }

    /// The next click then records again. The files stay, as those of a recording that went out do.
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

    /// The words about sorting go once a new spoken task is in the list.
    pub(super) fn poll_voice_task(&mut self, tx: &mut Tx) -> bool {
        let moved = self.voice_task.level().is_some_and(|level| level.tick(tx));
        // Newer notices can push out the one that a saved recording needs.
        let shows = |id: u64| self.notices.iter().any(|n| n.id == id);
        if let Some((folders, _)) = self.voice_task.kept.take_if(|(_, id)| !shows(*id)) {
            self.keep_voice_task(folders);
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

/// Records, in the bottom right corner of the panes. Only where a command takes it, and not over a
/// search field that went there.
pub(super) fn button(s: &Workspace) -> Option<El> {
    s.voice_task.taker.as_ref()?;
    let terminal = s.active_terminal();
    if terminal.is_some_and(|t| t.search.is_some() && t.find.corner == Corner::BottomRight) {
        return None;
    }
    let button = control(BUTTON, NAME, |s, _| s.toggle_voice_task())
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

/// Stands where the microphone was, so a second click there sends.
pub(super) fn send(s: &Workspace, [ink, on]: [u32; 2]) -> (El, f32) {
    let words = medium(14.).lh(20.);
    let width = rune::text::measure(SEND, &[], words, None).0.ceil() + 32.;
    let button = control(BUTTON, "Send voice note", |s, _| s.toggle_voice_task())
        .size(width, SIZE)
        .center()
        .radius(SIZE / 2.)
        .fill(rgb(ink))
        .hover(rgb(mix(on, ink, 0.12)))
        .help(s.shortcut_help("Send voice note", ACTION))
        .child(text(SEND).font(words).color(rgb(on)));
    (button, width)
}
