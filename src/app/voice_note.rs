//! A local recording follows a single foreground agent, including across the upload.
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
use std::sync::{Arc, Weak};

pub(super) const ACTION: &str = "pane.voice_note";
const LISTEN: &str =
    "Listen to this voice note with {tool}. Follow it directly without transcribing.";

#[derive(PartialEq)]
struct Target {
    host: HostId,
    epoch: u64,
    session: String,
    block: String,
    pid: u64,
    stream: u64,
}

#[derive(Default)]
pub(super) struct VoiceNote {
    capture: Option<Capture>,
    // The upload owns the target until Rex confirms the paste. A failed transfer
    // drops it without triggering the submit callback.
    upload: Weak<Target>,
}

struct Capture {
    target: Target,
    notice: u64,
    recorder: Option<voice::Recorder>,
}

impl VoiceNote {
    #[cfg(test)]
    pub fn recording(&self) -> bool {
        self.capture.is_some()
    }
}

impl Workspace {
    fn voice_target(&self) -> Option<Target> {
        if !self.window_focused
            || self.panel.is_some()
            || self.overlay.is_some()
            || self.awaiting_pane()
            || self.in_copy_mode()
        {
            return None;
        }
        let model = self.model();
        let (host, block) = self.focused_key()?;
        let pane = self.active_terminal()?;
        let agent = model.protocol.api_revision_at_least(35)
            && model
                .programs
                .get(&block)
                .is_some_and(|p| AGENTS.iter().any(|(id, _)| id == p));
        if !agent
            || !self.takes_recordings(host, &block)
            || !model.connected
            || model.activity.get(&block).is_some_and(|records| {
                statuses(records)
                    .any(|r| matches!(r.kind, Some(BlockedKind::Permission | BlockedKind::Auth)))
            })
            || pane.search.is_some()
        {
            return None;
        }
        let live = pane.connection.model.lock().ok()?;
        (live.connected && live.control_connected).then_some(Target {
            host,
            epoch: model.connection_epoch,
            session: model.selected.clone()?,
            pid: *model.foreground.get(&block)?.first()?,
            block,
            stream: live.stream_epoch,
        })
    }

    pub(super) fn cancel_voice_note(&mut self, message: Option<&str>) -> bool {
        let pending = self.voice.upload.strong_count() != 0;
        self.voice.upload = Weak::new();
        if let Some(r) = self.voice.capture.take() {
            self.dismiss_notice(r.notice);
            if let Some(message) = message {
                self.push_sticky_notice(message, NoticeTone::Warning);
            }
            return true;
        }
        pending
    }

    pub(super) fn check_voice_note(&mut self) -> bool {
        let changed = if let Some(r) = &self.voice.capture {
            if !self.notices.iter().any(|n| n.id == r.notice) {
                return self.cancel_voice_note(None);
            }
            self.voice_target().as_ref() != Some(&r.target)
        } else {
            self.voice
                .upload
                .upgrade()
                .is_some_and(|target| self.voice_target().as_ref() != Some(&target))
        };
        changed
            && self.cancel_voice_note(Some(
                "Recording cancelled. Return to the agent’s prompt to try again.",
            ))
    }

    pub(super) fn toggle_voice_note(&mut self) {
        if let Some(reason) = super::compatibility::unsupported(ACTION) {
            self.inform(reason);
            return;
        }
        if self.is_answer_stack_open() {
            if !self.types_in_answer_stack() {
                self.switch_recording();
            }
            return;
        }
        if let Some(r) = &mut self.voice.capture {
            if let Some(recorder) = r.recorder.take() {
                recorder.finish();
            }
            return;
        }
        if self.voice.upload.strong_count() != 0 {
            self.inform("Sending your voice note…");
            return;
        }
        let Some(target) = self.voice_target() else {
            self.inform("Open a pane with an agent that accepts voice notes.");
            return;
        };
        let text = "Recording. Press the same shortcut to send. Esc cancels.";
        let id = self.push_sticky_notice(text, NoticeTone::Info);
        let handle = self.handle.clone();
        let finished =
            Box::new(move |bytes| handle.update(move |s, _| s.voice_finished(id, bytes)));
        let program = self.spoken.recorder();
        match voice::start(program, finished) {
            Ok(recorder) => {
                self.voice.capture = Some(Capture {
                    target,
                    notice: id,
                    recorder: Some(recorder),
                })
            }
            Err(error) => {
                let text = format!("Couldn’t start {program}. {error}");
                self.dismiss_notice(id);
                self.notify(text);
            }
        }
    }

    fn voice_finished(&mut self, id: u64, bytes: Option<Vec<u8>>) {
        self.check_voice_note();
        let Some(r) = self.voice.capture.take_if(|r| r.notice == id) else {
            return;
        };
        self.dismiss_notice(id);
        let Some(bytes) = bytes.filter(|_| r.recorder.is_none()) else {
            self.notify("Couldn’t record your voice note. Check your microphone.");
            return;
        };
        let target = Arc::new(r.target);
        self.voice.upload = Arc::downgrade(&target);
        let handle = self.handle.clone();
        self.send(
            self.active,
            HostCommand::Upload {
                session: target.session.clone(),
                block: target.block.clone(),
                files: vec![File::bytes("voice-note.mp3", bytes)],
                on_paste: Some(Box::new(move || {
                    handle.update(move |s, _| s.voice_pasted(target))
                })),
            },
        );
    }

    fn voice_pasted(&mut self, target: Arc<Target>) {
        if !self.voice.upload.ptr_eq(&Arc::downgrade(&target))
            || self.voice_target().as_ref() != Some(&target)
        {
            self.push_sticky_notice(
                "Voice note uploaded but not sent. Check the original tab.",
                NoticeTone::Warning,
            );
            return;
        }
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
        let host = &self.hosts[self.active].connection;
        let stopped = host.commands.is_disconnected();
        self.send(self.active, input);
        if !stopped {
            self.typed_into_terminal();
        }
    }
}
