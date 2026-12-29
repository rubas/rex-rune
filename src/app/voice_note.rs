//! A recording for the agent whose terminal was on screen when it began. It goes there from wherever
//! he presses the shortcut again. What can't be sent stays until he sends it to another agent.
use super::{
    platform::voice,
    voice_level::{self, Level},
    workspace::{HostId, NoticeTone, Workspace},
};
use rex_rune::{
    connection::{
        HostCommand,
        activity::{BlockedKind, statuses},
        agents::agent_in,
    },
    upload::File,
};
use std::{
    cell::Cell,
    sync::{Arc, Weak},
    time::Instant,
};

pub(super) const ACTION: &str = "pane.voice_note";
const LISTEN: &str =
    "Listen to this voice note with {tool}. Follow it directly without transcribing.";

#[derive(PartialEq)]
struct Target {
    host: HostId,
    session: String,
    block: String,
    pid: u64,
}

#[derive(Default)]
pub(super) struct VoiceNote {
    capture: Option<Capture>,
    sending: Option<Sending>,
    kept: Option<Kept>,
    /// The recording that failed last, until he closes the words about it or records again.
    lost: Option<(Target, String)>,
    /// Where the pane of the recording is in this frame, and the middle of its prompt.
    pane: Cell<Option<([f32; 4], Option<f32>)>>,
    /// Counts recordings, so what a cancelled one still brings is ignored.
    last: u64,
}

/// Where a terminal is, and how many columns and rows it has.
type Grid = ([f32; 4], Option<(u16, u16)>);

struct Capture {
    id: u64,
    target: Target,
    level: Level,
    recorder: Option<voice::Recorder>,
    /// The middle of the prompt, for the place and the size that its terminal had then. The bar
    /// stays there while the agent writes on, which may move the cursor.
    prompt: Cell<Option<(Grid, Option<f32>)>>,
}

/// The upload owns the target until Rex confirms the paste. A failed transfer drops it without
/// the callback that submits.
struct Sending {
    target: Weak<Target>,
    sound: Arc<[u8]>,
}

struct Kept {
    sound: Arc<[u8]>,
    notice: u64,
}

impl VoiceNote {
    /// Also until the recorder has handed over what he sent.
    pub fn recording(&self) -> bool {
        self.capture.is_some()
    }

    /// The recording that he can still send or cancel.
    fn open(&self) -> Option<&Capture> {
        self.capture.as_ref().filter(|r| r.recorder.is_some())
    }
    #[cfg(test)]
    pub fn keeps(&self) -> bool {
        self.kept.is_some()
    }
}

impl Workspace {
    /// The host of a pane whose agent takes a voice note now, and the agent's process.
    fn takes_voice_note(&self, host: HostId, block: &str) -> Option<(usize, u64)> {
        let index = self.host_index(host)?;
        let model = &self.hosts[index].model;
        let takes = model.connected
            && model.protocol.api_revision_at_least(35)
            && agent_in(model, block).is_some()
            && self.takes_recordings(host, block)
            && !model.activity.get(block).is_some_and(|records| {
                statuses(records)
                    .any(|r| matches!(r.kind, Some(BlockedKind::Permission | BlockedKind::Auth)))
            });
        takes.then_some((index, *model.foreground.get(block)?.first()?))
    }

    /// The host of the agent that a recording is for, while that agent takes it.
    fn voice_host(&self, target: &Target) -> Option<usize> {
        let (host, pid) = self.takes_voice_note(target.host, &target.block)?;
        (pid == target.pid).then_some(host)
    }

    /// The agent on screen.
    fn voice_target(&self) -> Option<Target> {
        if !self.window_focused
            || self.panel.is_some()
            || self.overlay.is_some()
            || self.awaiting_pane()
            || self.in_copy_mode()
        {
            return None;
        }
        let (host, block) = self.focused_key()?;
        let pane = self.active_terminal()?;
        let (_, pid) = self.takes_voice_note(host, &block)?;
        let live = pane.connection.model.lock().ok()?;
        (pane.search.is_none() && live.connected && live.control_connected).then_some(Target {
            host,
            session: self.model().selected.clone()?,
            block,
            pid,
        })
    }

    fn voice_tab(&self, target: &Target) -> String {
        let terminals = self
            .host_index(target.host)
            .map(|host| self.terminals(host, Instant::now()));
        let tab = terminals
            .into_iter()
            .flatten()
            .find(|t| t.blocks.contains(&target.block));
        tab.map_or_else(|| "the agent’s tab".into(), |t| t.name)
    }

    /// How well he is heard, and the tab that he records for.
    pub(super) fn recorded_for(&self) -> Option<(&Level, String)> {
        let Some(r) = self.voice.open() else {
            return self.recorded_task();
        };
        let tab = self.voice_tab(&r.target);
        Some((&r.level, tab))
    }

    pub(super) fn lost_voice_note(&self) -> Option<&str> {
        self.voice.lost.as_ref().map(|(_, text)| text.as_str())
    }

    pub(super) fn forget_lost_voice_note(&mut self) {
        self.voice.lost = None;
    }

    /// The panes say where they are as they are drawn.
    pub(super) fn place_voice_pane(&self, (host, block): &(HostId, String), rect: [f32; 4]) {
        let recorded = self.voice.capture.as_ref().map(|r| &r.target);
        let target = recorded.or(self.voice.lost.as_ref().map(|(target, _)| target));
        if target.is_some_and(|t| (&t.host, &t.block) == (host, block)) {
            let prompt = self.voice.capture.as_ref().and_then(|r| {
                let term = self.terminals.get(&(*host, block.clone()))?;
                let grid = (term.rect, term.frame.as_ref().map(|f| (f.cols, f.rows)));
                let kept = r.prompt.get().filter(|(at, _)| *at == grid);
                let (_, prompt) =
                    kept.unwrap_or_else(|| (grid, term.cursor_middle(self.metrics().cell)));
                r.prompt.set(Some((grid, prompt)));
                prompt
            });
            self.voice.pane.set(Some((rect, prompt)));
        }
    }

    pub(super) fn take_voice_pane(&self) -> Option<([f32; 4], Option<f32>)> {
        self.voice.pane.take()
    }

    /// Esc cancels in the terminal that he records for. Anywhere else, over that terminal and in copy
    /// mode, the key is not for this.
    fn escapes_voice_note(&self) -> bool {
        let covered = self.panel.is_some() || self.overlay.is_some() || self.page.is_shown();
        let here = self
            .focused_key()
            .filter(|_| !covered && !self.in_copy_mode());
        let target = self.voice.open().map(|r| &r.target);
        here.zip(target)
            .is_some_and(|((host, block), target)| (host, &block) == (target.host, &target.block))
    }

    pub(super) fn escape_voice_note(&mut self) -> bool {
        let escapes = self.escapes_voice_note();
        if escapes {
            self.cancel_voice_note();
        }
        escapes
    }

    pub(super) fn cancel_voice_note(&mut self) {
        self.voice.capture.take_if(|r| r.recorder.is_some());
    }

    /// Keeps the wave, the time and the words about silence right while he speaks.
    pub(super) fn tick_voice_note(&self, tx: &mut rune::Tx) -> bool {
        self.voice.open().is_some_and(|r| r.level.tick(tx))
    }

    /// Closing the notice of a recording that wasn't sent drops it.
    pub(super) fn close_notice(&mut self, id: u64) {
        self.voice.kept.take_if(|k| k.notice == id);
        self.close_voice_task_notice(id);
        self.dismiss_notice(id);
    }

    /// Keeps what a failed upload didn't send, and the notice that newer ones pushed out.
    pub(super) fn check_voice_note(&mut self) -> bool {
        let failed = self
            .voice
            .sending
            .take_if(|sending| sending.target.strong_count() == 0);
        if let Some(sending) = failed {
            self.keep_voice_note(sending.sound);
            return true;
        }
        let shows = |id: u64| self.notices.iter().any(|n| n.id == id);
        if let Some(kept) = self.voice.kept.take_if(|k| !shows(k.notice)) {
            self.keep_voice_note(kept.sound);
            return true;
        }
        false
    }

    fn keep_voice_note(&mut self, sound: Arc<[u8]>) {
        let text = "Unsent note saved. Use the same shortcut in any agent tab to send or close this to delete.";
        let notice = self.push_sticky_notice(text, NoticeTone::Warning);
        self.voice.kept = Some(Kept { sound, notice });
    }

    /// Ends what he records for an agent, which then gets it. False when he records nothing.
    pub(super) fn finish_voice_note(&mut self) -> bool {
        let capture = self.voice.capture.as_mut();
        let Some(recorder) = capture.and_then(|r| r.recorder.take()) else {
            return false;
        };
        recorder.finish();
        true
    }

    pub(super) fn toggle_voice_note(&mut self, tx: &mut rune::Tx) {
        if let Some(reason) = super::compatibility::unsupported(ACTION) {
            self.inform(reason);
            return;
        }
        if self.microphone_has_shortcut() {
            if self.chooses_project() {
                self.toggle_spoken_task(tx);
            } else {
                self.switch_recording(tx);
            }
            return;
        }
        if self.finish_voice_note() {
            return;
        }
        if let Some((_, task)) = self.recorded_task() {
            self.still_records(&task);
            return;
        }
        if self.voice.recording() || self.voice.sending.is_some() {
            self.inform("Sending your voice note…");
            return;
        }
        if self.in_copy_mode() || super::input::switching(self) {
            return;
        }
        let Some(target) = self.voice_target() else {
            self.inform(if self.voice.kept.is_some() {
                "No agent here. Use the same shortcut in an agent’s terminal to send your saved note."
            } else {
                "Open a pane with an agent that accepts voice notes."
            });
            return;
        };
        if let Some(kept) = self.voice.kept.take() {
            self.dismiss_notice(kept.notice);
            self.send_voice_note(target, kept.sound);
            return;
        }
        self.voice.last += 1;
        let id = self.voice.last;
        let recorder = self.record(
            move |s, bytes, _| s.voice_finished(id, bytes),
            move |s| {
                let r = s.voice.capture.as_mut().filter(|r| r.id == id)?;
                Some(&mut r.level)
            },
        );
        self.voice.capture = recorder.map(|recorder| Capture {
            id,
            target,
            level: Level::start(),
            recorder: Some(recorder),
            prompt: Cell::new(None),
        });
    }

    fn voice_finished(&mut self, id: u64, bytes: Option<Vec<u8>>) {
        let Some(r) = self.voice.capture.take_if(|r| r.id == id) else {
            return;
        };
        match bytes.filter(|_| r.recorder.is_none()) {
            Some(bytes) => self.send_voice_note(r.target, bytes.into()),
            None => {
                let text = voice_level::lost(Some(&self.voice_tab(&r.target)));
                self.say_in_project(text.clone());
                self.voice.lost = Some((r.target, text));
            }
        }
    }

    fn send_voice_note(&mut self, target: Target, sound: Arc<[u8]>) {
        let Some(host) = self.voice_host(&target) else {
            self.keep_voice_note(sound);
            return;
        };
        let target = Arc::new(target);
        self.voice.sending = Some(Sending {
            target: Arc::downgrade(&target),
            sound: sound.clone(),
        });
        let handle = self.handle.clone();
        let upload = HostCommand::Upload {
            session: target.session.clone(),
            block: target.block.clone(),
            files: vec![File::bytes("voice-note.mp3", sound)],
            on_paste: Some(Box::new(move || {
                handle.update(move |s, _| s.voice_pasted(&target))
            })),
        };
        self.send(host, upload);
    }

    fn voice_pasted(&mut self, target: &Target) {
        let sending = self.voice.sending.take();
        let Some(host) = self.voice_host(target) else {
            let tab = self.voice_tab(target);
            let text =
                format!("Nothing was submitted. Check the prompt in {tab} for the MP3 path.");
            self.push_sticky_notice(&text, NoticeTone::Warning);
            if let Some(sending) = sending {
                self.keep_voice_note(sending.sound);
            }
            return;
        };
        // It goes behind the path and the space that Rex typed.
        let note = self.takes_sound(target.host, &target.block, LISTEN);
        let note = note.unwrap_or_default();
        let input = HostCommand::Request {
            method: "com.superlogical.terminal.input".into(),
            payload: serde_json::json!({
                "session_id": target.session, "block_id": target.block,
                "args": {"parts": [{"paste": note}, {"key": "enter"}]}
            }),
        };
        self.send(host, input);
        if self.focused_key() == Some((target.host, target.block.clone())) {
            self.typed_into_terminal();
        }
    }
}
