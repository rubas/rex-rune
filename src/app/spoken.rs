//! Voice notes in an answer: he records one as his reply or as a comment, and it goes along with
//! what he typed. An agent that can listen gets the recording. For any other, a command of his own
//! turns it into words, which he never sees or edits.
//!
//! `voice.json` beside the settings names that command. The recordings stay in memory until their
//! answer has arrived.
use super::{
    input,
    overlay::look,
    platform::voice,
    question_card::Asked,
    theme::*,
    voice_note,
    workspace::{HostId, Workspace},
};
use rex_rune::{settings::PageComment, upload::File};
use rune::{Cursor, El, Key, KeyEvent, Mods, Tx, row, text};
use serde::Deserialize;
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

/// How many recordings stay at most, as many as drafts of a reply.
const KEPT: usize = 32;
const TICK: Duration = Duration::from_millis(250);
const LISTEN: &str = "The voice notes are the MP3 files named above, in that order. Listen to each with functions.exec audio() (audio/mpeg, base64 without whitespace). Follow them directly without transcribing.";
/// Stands in the empty field that he speaks for.
pub(super) const STOP: &str = "Space to stop, Esc to discard";
const WRITTEN: &str = "I spoke some of this, so a word may be misheard.";

#[derive(Deserialize)]
struct Config {
    /// Reads an MP3 from its input and prints what is said in it.
    command: Vec<String>,
}

/// What a recording is about, in the pane that asked.
#[derive(Clone, PartialEq)]
pub(super) struct About {
    pub host: HostId,
    pub block: String,
    pub on: On,
}

#[derive(Clone, PartialEq)]
pub(super) enum On {
    /// The question with these words, as a draft of its reply is.
    Question(String),
    /// A part of its page or a spot on a picture: the comment there, without its text.
    Part(PageComment),
}

struct Recording {
    id: u64,
    about: About,
    length: Duration,
    sound: Arc<[u8]>,
    /// None until the command said them, for an agent that can't listen.
    words: Option<String>,
    coming: bool,
}

/// What he pressed while a voice note wasn't ready.
#[derive(Clone, Copy)]
pub(super) enum Press {
    Choice(usize),
    Reply,
}

#[derive(Default)]
enum Now {
    #[default]
    Quiet,
    Listens(voice::Recorder, Instant, About),
    /// Until the recorder hands over its last bytes.
    Ends(Duration, About),
}

#[derive(Default)]
pub struct Spoken {
    command: Vec<String>,
    now: Now,
    kept: Vec<Recording>,
    /// Counts recordings, so what a dropped one still brings is ignored.
    last: u64,
    waits: Option<Waits>,
}

/// An answer that goes out by itself once its voice notes are ready, unless he changes it.
struct Waits {
    asked: Asked,
    typed: Typed,
    press: Press,
}

/// His reply, his comments, and the one that he writes now.
type Typed = (String, Vec<PageComment>, Option<(HostId, PageComment)>);

/// What goes out with an answer.
pub(super) struct Along {
    pub text: String,
    pub comments: Vec<PageComment>,
    pub recordings: Vec<u64>,
    pub files: Vec<File>,
}

impl Spoken {
    pub fn start(settings: &Path) -> Self {
        let path = settings.with_file_name("voice.json");
        let Ok(text) = std::fs::read(&path) else {
            return Self::default();
        };
        let config = serde_json::from_slice::<Config>(&text);
        if let Err(error) = &config {
            eprintln!("{} is ignored: {error}", path.display());
        }
        Self {
            command: config.map_or_else(|_| Vec::new(), |config| config.command),
            ..Self::default()
        }
    }

    /// The parts of pages and pictures that a recording is about.
    pub(super) fn parts(&self) -> impl Iterator<Item = &PageComment> {
        self.kept.iter().filter_map(|r| match &r.about.on {
            On::Part(part) => Some(part),
            On::Question(_) => None,
        })
    }

    pub(super) fn keep_parts(&mut self, parts: &[PageComment]) {
        self.kept.retain(|r| match &r.about.on {
            On::Part(part) => parts.contains(part),
            On::Question(_) => true,
        });
    }

    pub(super) fn drop_sent(&mut self, sent: &[u64]) {
        self.kept.retain(|r| !sent.contains(&r.id));
    }
}

/// Runs the command, whatever its machine takes.
fn words(command: &[String], sound: &[u8]) -> Option<String> {
    let mut child = Command::new(command.first()?)
        .args(&command[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .ok()?;
    let fed = child.stdin.take()?.write_all(sound);
    let output = child.wait_with_output().ok()?;
    fed.ok().filter(|()| output.status.success())?;
    Some(String::from_utf8(output.stdout).ok()?.trim().to_owned())
}

fn joined(typed: &str, said: &str, by: &str) -> String {
    let parts = [typed.trim(), said].into_iter().filter(|p| !p.is_empty());
    parts.collect::<Vec<_>>().join(by)
}

impl Workspace {
    /// Codex with Astra takes sound. No other agent does.
    pub(super) fn hears(&self, host: HostId, block: &str) -> bool {
        let Some(host) = self.host_index(host) else {
            return false;
        };
        let model = &self.hosts[host].model;
        model.protocol.api_revision_at_least(35)
            && model.programs.get(block).is_some_and(|p| p == "codex")
            && model.facts(block).model.as_deref() == Some("astra")
    }

    fn about_reply(&self) -> Option<About> {
        let asked = self.question_card.asked()?;
        Some(About {
            host: asked.place.host,
            block: asked.place.block.clone(),
            on: On::Question(asked.question.text.clone()),
        })
    }

    /// Where a recording would go now: to the comment that is written, or to the reply.
    fn about_now(&self) -> Option<About> {
        self.about_comment().or_else(|| self.about_reply())
    }

    fn can_record(&self, about: &About) -> bool {
        voice::SUPPORTED
            && (!self.spoken.command.is_empty() || self.hears(about.host, &about.block))
    }

    pub(super) fn records(&self) -> bool {
        matches!(self.spoken.now, Now::Listens(..))
    }

    /// Whether he could record here and typed nothing yet, so the space bar is free for it.
    fn offers_voice(&self, about: &About) -> bool {
        let empty = match about.on {
            On::Question(_) => self.question_card.reply_text().is_empty(),
            On::Part(_) => self.page.comment.text.is_empty(),
        };
        empty && self.can_record(about)
    }

    /// Not while the terminal of Answer Stack has the keyboard.
    pub(super) fn reply_offers_voice(&self) -> bool {
        let about = self.about_reply();
        !self.types_in_answer_stack() && about.is_some_and(|about| self.offers_voice(&about))
    }

    pub(super) fn comment_offers_voice(&self) -> bool {
        self.about_comment()
            .is_some_and(|about| self.offers_voice(&about))
    }

    fn space_records(&mut self, tx: &mut Tx) -> bool {
        let Some(about) = self.about_now().filter(|about| self.offers_voice(about)) else {
            return false;
        };
        let free = matches!(about.on, On::Part(_)) || !self.page.takes_typing(tx);
        // A shortcut of several keys may end with it.
        free && self.bindings.sequence.depth == 0 && self.answer_stack_takes_keys(tx)
    }

    fn drop_recording(&mut self) {
        self.spoken.last += 1;
        self.spoken.now = Now::Quiet;
    }

    /// Ends the recording and keeps it.
    pub(super) fn end_recording(&mut self) {
        self.spoken.now = match std::mem::take(&mut self.spoken.now) {
            Now::Listens(recorder, since, about) => {
                recorder.finish();
                Now::Ends(since.elapsed(), about)
            }
            other => other,
        };
    }

    pub(super) fn switch_recording(&mut self) {
        match &self.spoken.now {
            Now::Listens(..) => self.end_recording(),
            Now::Ends(..) => {}
            Now::Quiet => self.start_recording(),
        }
    }

    fn start_recording(&mut self) {
        let Some(about) = self.about_now().filter(|about| self.can_record(about)) else {
            return;
        };
        self.forget_press();
        self.spoken.last += 1;
        let (id, handle) = (self.spoken.last, self.handle.clone());
        let finished = Box::new(move |sound: Option<Vec<u8>>| {
            handle.update(move |s: &mut Self, tx| s.recorded(id, sound, tx));
        });
        match voice::start(finished) {
            Ok(recorder) => self.spoken.now = Now::Listens(recorder, Instant::now(), about),
            Err(error) => self.notify(format!("Couldn’t start FFmpeg. {error}")),
        }
    }

    fn recorded(&mut self, id: u64, sound: Option<Vec<u8>>, tx: &mut Tx) {
        if self.spoken.last != id {
            return;
        }
        let (length, about) = match std::mem::take(&mut self.spoken.now) {
            Now::Listens(_, since, about) => (since.elapsed(), about),
            Now::Ends(length, about) => (length, about),
            Now::Quiet => return,
        };
        let Some(sound) = sound else {
            if self.waits_on(&about) {
                self.forget_press();
            }
            self.notify("We couldn’t record your voice note. Check your microphone.");
            return;
        };
        let hears = self.hears(about.host, &about.block);
        self.spoken.kept.push(Recording {
            id,
            about,
            length,
            sound: sound.into(),
            words: None,
            coming: false,
        });
        let extra = self.spoken.kept.len().saturating_sub(KEPT);
        self.spoken.kept.drain(..extra);
        if hears {
            self.press_again(tx);
        } else {
            self.write_down(id);
        }
    }

    fn typed(&self, asked: &Asked) -> Typed {
        let comments = self.comments_for(asked).cloned().collect();
        let reply = self.question_card.reply_text().to_owned();
        (reply, comments, self.comment_written())
    }

    /// What he pressed, as long as the question and all he typed are the same.
    fn waiting_press(&self) -> Option<Press> {
        let waits = self.spoken.waits.as_ref()?;
        let same = self.question_card.asked() == Some(&waits.asked)
            && self.typed(&waits.asked) == waits.typed;
        same.then_some(waits.press)
    }

    fn waits_on(&self, about: &About) -> bool {
        let waits = self.spoken.waits.as_ref();
        waits.is_some_and(|waits| self.is_about(&waits.asked, about))
    }

    /// Sends the answer that waited for a voice note.
    fn press_again(&mut self, tx: &mut Tx) {
        if let Some(press) = self.waiting_press() {
            self.forget_press();
            self.press_answer(press, tx);
        }
    }

    /// Asks for the words of a recording, beside the window.
    fn write_down(&mut self, id: u64) {
        let command = self.spoken.command.clone();
        let Some(recording) = self.spoken.kept.iter_mut().find(|r| r.id == id) else {
            return;
        };
        if std::mem::replace(&mut recording.coming, true) {
            return;
        }
        let (sound, handle) = (recording.sound.clone(), self.handle.clone());
        std::thread::spawn(move || {
            let words = words(&command, &sound);
            handle.update(move |s: &mut Self, tx| s.written_down(id, words, tx));
        });
    }

    fn written_down(&mut self, id: u64, words: Option<String>, tx: &mut Tx) {
        let Some(at) = self.spoken.kept.iter().position(|r| r.id == id) else {
            return;
        };
        self.spoken.kept[at].coming = false;
        let waited = self.waits_on(&self.spoken.kept[at].about);
        match words {
            Some(words) if words.is_empty() => {
                self.spoken.kept.remove(at);
                if waited {
                    self.forget_press();
                }
                self.notify("We couldn’t make out any words, so we removed your voice note.");
            }
            Some(words) => {
                self.spoken.kept[at].words = Some(words);
                self.press_again(tx);
            }
            // Enter tries again.
            None if waited => {
                self.forget_press();
                self.notify(
                    "We couldn’t transcribe your voice note. Nothing was sent. Press the same key again.",
                );
            }
            None => {}
        }
    }

    fn recordings_for(&self, asked: &Asked) -> impl Iterator<Item = &Recording> {
        let kept = self.spoken.kept.iter();
        kept.filter(|r| self.is_about(asked, &r.about))
    }

    fn is_about(&self, asked: &Asked, about: &About) -> bool {
        (about.host, &about.block) == (asked.place.host, &asked.place.block)
            && match &about.on {
                On::Question(text) => *text == asked.question.text,
                On::Part(part) => self.is_on(asked, part),
            }
    }

    /// Whether a recording is his reply, or a part of it.
    pub(super) fn reply_is_spoken(&self) -> bool {
        let about = self.about_reply();
        let mut kept = self.spoken.kept.iter();
        about.is_some_and(|about| kept.any(|r| r.about == about))
    }

    /// Whether the answer goes out by itself once all he says is there. An answer ends what he still
    /// records.
    pub(super) fn waits_for_voice(&mut self, press: Press) -> bool {
        let Some(asked) = self.question_card.asked().cloned() else {
            return false;
        };
        self.end_recording();
        self.save_comment();
        let hears = self.hears(asked.place.host, &asked.place.block);
        let missing = self.recordings_for(&asked);
        let missing = missing.filter(|r| !hears && r.words.is_none());
        let missing: Vec<u64> = missing.map(|r| r.id).collect();
        for id in &missing {
            self.write_down(*id);
        }
        let ends = matches!(&self.spoken.now, Now::Ends(_, about) if self.is_about(&asked, about));
        let waits = ends || !missing.is_empty();
        let typed = self.typed(&asked);
        self.spoken.waits = waits.then_some(Waits {
            asked,
            typed,
            press,
        });
        waits
    }

    pub(super) fn forget_press(&mut self) {
        self.spoken.waits = None;
    }

    /// The answer with everything that waits for it. What is under way with an earlier answer isn't
    /// sent twice.
    pub(super) fn along(&mut self, asked: &Asked, typed: &str) -> Along {
        let comments = self.comments_to_send(asked);
        let mut parts = comments.clone();
        let hears = self.hears(asked.place.host, &asked.place.block);
        let mut text = typed.to_owned();
        let (mut files, mut recordings) = (Vec::new(), Vec::new());
        for recording in self.recordings_for(asked) {
            if self
                .question_card
                .recordings_under_way()
                .any(|id| id == recording.id)
            {
                continue;
            }
            recordings.push(recording.id);
            let said = if hears {
                let n = files.len() + 1;
                let sound = recording.sound.clone();
                files.push(File::bytes(format!("voice-note-{n}.mp3"), sound));
                format!("Voice note {n}.")
            } else {
                recording.words.clone().unwrap_or_default()
            };
            let On::Part(part) = &recording.about.on else {
                text = joined(&text, &said, "\n");
                continue;
            };
            let same = |c: &&mut PageComment| (&c.page, &c.quote) == (&part.page, &part.quote);
            match parts.iter_mut().find(same) {
                Some(comment) => comment.text = joined(&comment.text, &said, " "),
                None => parts.push(PageComment {
                    text: said,
                    ..part.clone()
                }),
            }
        }
        text += &super::page::behind(&parts);
        if !recordings.is_empty() {
            let how = if hears { LISTEN } else { WRITTEN };
            text = format!("{text}\n\n{how}");
        }
        Along {
            text: text.trim_start().to_owned(),
            comments,
            recordings,
            files,
        }
    }

    /// Keeps the time on the button right while he speaks.
    /// What he records ends once he goes on to something else, so its button always shows, and a
    /// waiting answer that he changed waits no more.
    pub(super) fn tick_recording(&mut self, tx: &mut Tx) -> bool {
        let now = self.about_now();
        if matches!(&self.spoken.now, Now::Listens(_, _, about) if now.as_ref() != Some(about)) {
            self.end_recording();
            return true;
        }
        if self.spoken.waits.is_some() && self.waiting_press().is_none() {
            self.forget_press();
            return true;
        }
        if self.records() {
            tx.wake_after(TICK);
        }
        self.records()
    }
}

/// The space bar begins a recording where nothing is typed yet, and ends it there. Enter ends it
/// too, and Esc drops it. The shortcut of voice notes does the same with text.
pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let bare = ev.mods == Mods::default();
    match &ev.key {
        Key::Text(space) if bare && space == " " && s.space_records(tx) => {
            if !tx.key_repeat() {
                s.switch_recording();
            }
        }
        Key::Enter if bare && s.records() => s.end_recording(),
        // Its recording is still on its way.
        Key::Enter if bare && !matches!(s.spoken.now, Now::Quiet) => {}
        Key::Escape if bare && s.records() => s.drop_recording(),
        _ => return false,
    }
    input::consume_key(s, ev, tx);
    true
}

fn clock(length: Duration) -> String {
    let seconds = length.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn figures(words: String) -> El {
    text(words)
        .font(look::body())
        .font_features([look::TABULAR])
        .color(rgb(look::tone(0.94)))
}

/// The recordings of the reply, and the button for one more unless he writes a comment.
pub(super) fn beside_reply(s: &Workspace) -> Option<El> {
    controls(s, &s.about_reply()?, "reply-voice", !s.page.has_keyboard())
}

pub(super) fn beside_comment(s: &Workspace) -> Option<El> {
    controls(s, &s.about_comment()?, "comment-voice", true)
}

fn controls(s: &Workspace, about: &About, key: &'static str, records: bool) -> Option<El> {
    // What it records for the reply shows there, also while a field of the page has the keyboard.
    let here = match &s.spoken.now {
        Now::Listens(_, _, on) | Now::Ends(_, on) => Some(on == about),
        Now::Quiet => None,
    };
    let records = here.unwrap_or(records) && s.can_record(about);
    let kept: Vec<El> = s
        .spoken
        .kept
        .iter()
        .filter(|r| r.about == *about)
        .map(kept)
        .collect();
    if kept.is_empty() && !records {
        return None;
    }
    let says = match &s.spoken.now {
        Now::Listens(_, since, _) => Some(clock(since.elapsed())),
        Now::Ends(length, _) => Some(clock(*length)),
        Now::Quiet => s.waiting_press().map(|_| "Sending…".to_owned()),
    };
    let listens = s.records();
    let label = if listens {
        "Stop recording"
    } else {
        "Record a voice note"
    };
    let button = records.then(|| {
        let keys = if s.offers_voice(about) {
            "Space".into()
        } else {
            s.shortcut_detail(voice_note::ACTION, &serde_json::Value::Null)
        };
        let button = look::icon_action(key, &look::MIC, label, &keys, |s, _| {
            s.switch_recording();
        });
        // Its icon ends where everything above it does.
        let button = match &says {
            None => button.mr(-8.),
            Some(_) => button,
        };
        let button =
            button.children(says.map(|says| figures(says).key("voice-status").role("status")));
        if listens {
            button.fill(rgb(accent()).alpha(0.28))
        } else {
            button
        }
    });
    Some(
        row()
            .key(format!("{key}-row"))
            .gap(8.)
            .center_y()
            .children(kept)
            .children(button),
    )
}

/// One that goes along, and a press takes it out.
fn kept(recording: &Recording) -> El {
    let id = recording.id;
    let length = clock(recording.length);
    row()
        .key(format!("voice-note:{id}"))
        .role("button")
        .label(format!("Remove the voice note of {length}"))
        .help("Remove the voice note")
        .h(28.)
        .px(8.)
        .gap(6.)
        .center_y()
        .radius(7.)
        .continuous_corners()
        .fill(look::raised(0.05))
        .hover_fill(look::raised(0.12))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .transition(no_presence())
        .on_press(move |s: &mut Workspace, _: &mut Tx| {
            s.forget_press();
            s.spoken.drop_sent(&[id]);
        })
        .child(look::glyph(&look::WAVE))
        .child(figures(length))
        .child(look::glyph(&look::REMOVE))
}

#[cfg(test)]
#[path = "spoken_tests.rs"]
mod tests;
