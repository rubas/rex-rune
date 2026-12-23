//! A recording for the agent whose terminal was on screen when it began. It goes there from wherever
//! he presses the shortcut again. What can't be sent stays until he sends it to another agent.
use super::{
    integrations::AGENTS,
    platform::voice,
    workspace::{HostId, NoticeTone, Workspace},
};
use rex_rune::{
    connection::{
        HostCommand,
        activity::{BlockedKind, statuses},
    },
    upload::File,
};
use std::{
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
    /// Counts recordings, so what a cancelled one still brings is ignored.
    last: u64,
}

struct Capture {
    id: u64,
    target: Target,
    notice: u64,
    recorder: Option<voice::Recorder>,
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
    #[cfg(test)]
    pub fn recording(&self) -> bool {
        self.capture.is_some()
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
        let program = model.programs.get(block)?;
        let takes = model.connected
            && model.protocol.api_revision_at_least(35)
            && AGENTS.iter().any(|(id, _)| id == program)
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

    /// Esc cancels in the terminal that he records for. Anywhere else, and in copy mode, the key is
    /// not for this.
    pub(super) fn escape_voice_note(&mut self) -> bool {
        let here = self.focused_key().filter(|_| !self.in_copy_mode());
        let recorded = self.voice.capture.take_if(|r| {
            here.is_some_and(|(host, block)| {
                (host, block) == (r.target.host, r.target.block.clone())
            })
        });
        recorded.map(|r| self.dismiss_notice(r.notice)).is_some()
    }

    /// Closing the notice of a recording drops it.
    pub(super) fn close_notice(&mut self, id: u64) {
        self.voice.capture.take_if(|r| r.notice == id);
        self.voice.kept.take_if(|k| k.notice == id);
        self.dismiss_notice(id);
    }

    /// Keeps what a failed upload didn't send, and the notices that newer ones pushed out.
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
        if let Some(r) = self.voice.capture.take_if(|r| !shows(r.notice)) {
            let notice = self.recording_notice(&r.target);
            self.voice.capture = Some(Capture { notice, ..r });
            return true;
        }
        if let Some(kept) = self.voice.kept.take_if(|k| !shows(k.notice)) {
            self.keep_voice_note(kept.sound);
            return true;
        }
        false
    }

    fn recording_notice(&mut self, target: &Target) -> u64 {
        let tab = self.voice_tab(target);
        let bound = Some(self.shortcut_detail(ACTION, &serde_json::Value::Null));
        let keys = bound.filter(|keys| !keys.is_empty());
        let keys = keys.unwrap_or_else(|| "The same shortcut".into());
        let text = format!(
            "Recording for {tab}. {keys} sends from any Rex Rune tab. Esc cancels in the original tab."
        );
        self.push_sticky_notice(&text, NoticeTone::Info)
    }

    fn keep_voice_note(&mut self, sound: Arc<[u8]>) {
        let text = "Unsent note saved. Use the same shortcut in any agent tab to send or close this to delete.";
        let notice = self.push_sticky_notice(text, NoticeTone::Warning);
        self.voice.kept = Some(Kept { sound, notice });
    }

    /// Ends what he records for an agent, which then gets it. False when he records nothing.
    pub(super) fn finish_voice_note(&mut self) -> bool {
        let Some(r) = &mut self.voice.capture else {
            return false;
        };
        if let Some(recorder) = r.recorder.take() {
            recorder.finish();
        }
        true
    }

    pub(super) fn toggle_voice_note(&mut self, tx: &mut rune::Tx) {
        if let Some(reason) = super::compatibility::unsupported(ACTION) {
            self.inform(reason);
            return;
        }
        if self.finish_voice_note() {
            return;
        }
        if self.chooses_project() {
            self.toggle_spoken_task(tx);
            return;
        }
        if self.is_answer_stack_open() {
            if !self.types_in_answer_stack() {
                self.switch_recording(tx);
            }
            return;
        }
        if self.voice.sending.is_some() {
            self.inform("Sending your voice note…");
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
        let (id, handle) = (self.voice.last, self.handle.clone());
        let finished =
            Box::new(move |bytes| handle.update(move |s, _| s.voice_finished(id, bytes)));
        let program = self.spoken.recorder();
        match voice::start(program, finished) {
            Ok(recorder) => {
                let notice = self.recording_notice(&target);
                self.voice.capture = Some(Capture {
                    id,
                    target,
                    notice,
                    recorder: Some(recorder),
                })
            }
            Err(error) => self.notify(format!("Couldn’t start {program}. {error}")),
        }
    }

    fn voice_finished(&mut self, id: u64, bytes: Option<Vec<u8>>) {
        let Some(r) = self.voice.capture.take_if(|r| r.id == id) else {
            return;
        };
        self.dismiss_notice(r.notice);
        match bytes.filter(|_| r.recorder.is_none()) {
            Some(bytes) => self.send_voice_note(r.target, bytes.into()),
            None => self.notify("Couldn’t record your voice note. Check your microphone."),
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
