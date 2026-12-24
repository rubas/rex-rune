//! Voice notes in an answer or in the task of a new agent: he records one as his reply, as a
//! comment or as the task, and it goes along with what he typed, as the file itself. Some agents
//! can listen to it. `voice.json` beside the settings holds what he tells any other to do with it.
//! The recordings stay in memory until their answer has arrived or their agent has started.
use super::{
    input,
    overlay::look,
    platform::voice,
    question_card::Asked,
    theme::*,
    voice_level::{self, Level, clock},
    voice_note,
    workspace::{HostId, Workspace},
};
use rex_rune::{connection::projects::Target, settings::PageComment, upload::File};
use rune::{Cursor, El, Key, KeyEvent, Mods, Tx, row, text};
use serde::Deserialize;
use std::{path::Path, sync::Arc, time::Duration};

/// How many recordings stay at most, as many as drafts of a reply.
const KEPT: usize = 32;
/// How often the wave moves on.
pub(super) const TICK: Duration = Duration::from_micros(16_600);
pub(super) const LISTEN: &str = "The voice notes are the MP3 files named above, in that order. Listen to each with {tool}. Follow them directly without transcribing.";
/// Stands in the empty field that he speaks for.
pub(super) const STOP: &str = "Space to stop, Esc to discard";

#[derive(Deserialize)]
struct Config {
    /// Goes behind the path of a recording.
    note: String,
    /// Runs in place of FFmpeg with its arguments, such as a script that mutes the music and then
    /// becomes FFmpeg.
    recorder: Option<String>,
}

/// What a recording is about.
#[derive(Clone, PartialEq)]
pub(super) enum About {
    /// The pane that asked.
    Answer { host: HostId, block: String, on: On },
    /// A new agent in this project, on whichever server it starts.
    Task(Target),
}

#[derive(Clone, PartialEq)]
pub(super) enum On {
    /// The question with these words, as a draft of its reply is.
    Question(String),
    /// A part of its page or a spot on a picture: the comment there, without its text.
    Part(PageComment),
}

impl About {
    fn part(&self) -> Option<&PageComment> {
        match self {
            Self::Answer {
                on: On::Part(part), ..
            } => Some(part),
            _ => None,
        }
    }
}

struct Recording {
    id: u64,
    about: About,
    length: Duration,
    sound: Arc<[u8]>,
}

/// What he pressed while he still spoke.
#[derive(Clone, Copy)]
pub(super) enum Press {
    Choice(usize),
    Reply,
}

#[derive(Default)]
enum Now {
    #[default]
    Quiet,
    Listens(voice::Recorder, Level, About),
    /// Until the recorder hands over its last bytes.
    Ends(Duration, About),
}

#[derive(Default)]
pub struct Spoken {
    /// `voice.json`, which tells an agent that can't listen how to take a recording.
    config: Option<Config>,
    now: Now,
    kept: Vec<Recording>,
    /// Counts recordings, so what a dropped one still brings is ignored.
    last: u64,
    waits: Option<Waits>,
}

/// An answer that goes out by itself once its last voice note is there, unless he changes it.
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
            config: config.ok(),
            ..Self::default()
        }
    }

    pub(super) fn recorder(&self) -> &str {
        let config = self.config.as_ref();
        config
            .and_then(|c| c.recorder.as_deref())
            .unwrap_or("ffmpeg")
    }

    /// The parts of pages and pictures that a recording is about.
    pub(super) fn parts(&self) -> impl Iterator<Item = &PageComment> {
        self.kept.iter().filter_map(|r| r.about.part())
    }

    pub(super) fn keep_parts(&mut self, parts: &[PageComment]) {
        self.kept
            .retain(|r| r.about.part().is_none_or(|part| parts.contains(part)));
    }

    /// The recordings about this, each with its number.
    pub(super) fn sounds(&self, about: &About) -> impl Iterator<Item = (u64, &Arc<[u8]>)> {
        let kept = self.kept.iter().filter(move |r| r.about == *about);
        kept.map(|r| (r.id, &r.sound))
    }

    /// Whether he still speaks about this, or its recording is on its way.
    pub(super) fn speaks(&self, about: &About) -> bool {
        matches!(&self.now, Now::Listens(_, _, now) | Now::Ends(_, now) if now == about)
    }

    /// Takes all that he said about the one to the other.
    pub(super) fn carry(&mut self, from: &About, to: &About) {
        let kept = self.kept.iter_mut().map(|r| &mut r.about);
        let now = match &mut self.now {
            Now::Listens(_, _, about) | Now::Ends(_, about) => Some(about),
            Now::Quiet => None,
        };
        for about in kept.chain(now).filter(|about| *about == from) {
            *about = to.clone();
        }
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn keep(&mut self, about: About, length: Duration) {
        self.last += 1;
        self.kept.push(Recording {
            id: self.last,
            about,
            length,
            sound: b"ID3 test fixture".as_slice().into(),
        });
    }

    pub(super) fn drop_sent(&mut self, sent: &[u64]) {
        self.kept.retain(|r| !sent.contains(&r.id));
    }
}

fn joined(typed: &str, said: &str, by: &str) -> String {
    let parts = [typed.trim(), said].into_iter().filter(|p| !p.is_empty());
    parts.collect::<Vec<_>>().join(by)
}

/// What an agent opens a recording with, where its model takes sound: Astra in Codex, and
/// Gemini in Antigravity. The model goes by its short name or its full one.
pub(super) fn listens(program: &str, model: &str) -> Option<&'static str> {
    let is = |names: &[&str]| model.split('-').any(|part| names.contains(&part));
    match program {
        "codex" if is(&["astra"]) => {
            Some("functions.exec audio() (audio/mpeg, base64 without whitespace)")
        }
        "agy" if is(&["neon", "helium"]) => Some("read_file, which gives you the sound as media"),
        _ => None,
    }
}

impl Workspace {
    pub(super) fn hears(&self, host: HostId, block: &str) -> Option<&'static str> {
        let model = &self.hosts[self.host_index(host)?].model;
        if !model.protocol.api_revision_at_least(35) {
            return None;
        }
        listens(model.programs.get(block)?, &model.facts(block).model?)
    }

    /// What an agent is told about a recording: `listen` with its tool where it takes sound, or his
    /// own note. None where it could do nothing with one.
    pub(super) fn takes_sound(&self, host: HostId, block: &str, listen: &str) -> Option<String> {
        self.told(self.hears(host, block), listen)
    }

    pub(super) fn told(&self, tool: Option<&str>, listen: &str) -> Option<String> {
        match tool {
            Some(tool) => Some(listen.replace("{tool}", tool)),
            None => self.spoken.config.as_ref().map(|c| c.note.clone()),
        }
    }

    pub(super) fn takes_recordings(&self, host: HostId, block: &str) -> bool {
        self.spoken.config.is_some() || self.hears(host, block).is_some()
    }

    fn about_reply(&self) -> Option<About> {
        let asked = self.question_card.asked()?;
        Some(About::Answer {
            host: asked.place.host,
            block: asked.place.block.clone(),
            on: On::Question(asked.question.text.clone()),
        })
    }

    /// Where a recording would go now: to the task in the project chooser, to the comment that is
    /// written, or to the reply.
    fn about_now(&self) -> Option<About> {
        if self.chooses_project() {
            return self.about_task();
        }
        self.about_comment().or_else(|| self.about_reply())
    }

    fn can_record(&self, about: &About) -> bool {
        voice::SUPPORTED
            && match about {
                About::Answer { host, block, .. } => self.takes_recordings(*host, block),
                About::Task(_) => self.task_takes_sound().is_ok(),
            }
    }

    pub(super) fn records(&self) -> bool {
        matches!(self.spoken.now, Now::Listens(..))
    }

    /// Whether the shortcut of voice notes does what a click on the microphone in view does, as its
    /// tooltip says. Without a microphone it is for the terminal of an agent.
    pub(super) fn microphone_has_shortcut(&self) -> bool {
        self.chooses_project()
            || self.records()
            || self.panel.is_none()
                && self
                    .about_now()
                    .is_some_and(|about| self.can_record(&about))
    }

    /// Whether he could record here and typed nothing yet, so the space bar is free for it.
    fn offers_voice(&self, about: &About) -> bool {
        let typed = match about {
            About::Task(_) => self.task_text(),
            About::Answer { on, .. } => match on {
                On::Question(_) => self.question_card.reply_text(),
                On::Part(_) => &self.page.comment.text,
            },
        };
        typed.is_empty() && self.can_record(about)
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

    pub(super) fn task_offers_voice(&self) -> bool {
        self.about_task()
            .is_some_and(|about| self.offers_voice(&about))
    }

    fn space_records(&mut self, tx: &mut Tx) -> bool {
        let Some(about) = self.about_now().filter(|about| self.offers_voice(about)) else {
            return false;
        };
        let free = match about {
            About::Task(_) => tx.focus_within(super::projects::TASK),
            About::Answer { on, .. } => {
                (matches!(on, On::Part(_)) || !self.page.takes_typing(tx))
                    && self.answer_stack_takes_keys(tx)
            }
        };
        // A shortcut of several keys may end with it.
        free && self.bindings.sequence.depth == 0
    }

    fn drop_recording(&mut self) {
        self.spoken.last += 1;
        self.spoken.now = Now::Quiet;
    }

    /// Ends the recording and keeps it.
    pub(super) fn end_recording(&mut self) {
        self.spoken.now = match std::mem::take(&mut self.spoken.now) {
            Now::Listens(recorder, level, about) => {
                recorder.finish();
                Now::Ends(level.length(), about)
            }
            other => other,
        };
    }

    pub(super) fn switch_recording(&mut self, tx: &mut Tx) {
        match &self.spoken.now {
            Now::Listens(..) => self.end_recording(),
            Now::Ends(..) => {}
            Now::Quiet => match self.recorded_for() {
                Some((_, tab, _)) => self.still_records(&tab),
                None => self.start_recording(tx),
            },
        }
    }

    fn start_recording(&mut self, tx: &mut Tx) {
        let Some(about) = self.about_now().filter(|about| self.can_record(about)) else {
            return;
        };
        if matches!(about, About::Task(_)) {
            self.speak_task(tx);
        }
        self.forget_press();
        self.spoken.last += 1;
        let id = self.spoken.last;
        let recorder = self.record(
            move |s, sound, tx| s.recorded(id, sound, tx),
            move |s| match &mut s.spoken.now {
                Now::Listens(_, level, _) if s.spoken.last == id => Some(level),
                _ => None,
            },
        );
        if let Some(recorder) = recorder {
            self.spoken.now = Now::Listens(recorder, Level::start(), about);
        }
    }

    fn recorded(&mut self, id: u64, sound: Option<Vec<u8>>, tx: &mut Tx) {
        if self.spoken.last != id {
            return;
        }
        let (length, about) = match std::mem::take(&mut self.spoken.now) {
            Now::Listens(_, level, about) => (level.length(), about),
            Now::Ends(length, about) => (length, about),
            Now::Quiet => return,
        };
        let Some(sound) = sound else {
            self.forget_press();
            self.lost_recording();
            return;
        };
        self.spoken.kept.push(Recording {
            id,
            about,
            length,
            sound: sound.into(),
        });
        let extra = self.spoken.kept.len().saturating_sub(KEPT);
        self.spoken.kept.drain(..extra);
        self.press_again(tx);
        self.start_spoken_task(tx);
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

    /// Sends the answer that waited for a voice note.
    fn press_again(&mut self, tx: &mut Tx) {
        if let Some(press) = self.waiting_press() {
            self.forget_press();
            self.press_answer(press, tx);
        }
    }

    fn recordings_for(&self, asked: &Asked) -> impl Iterator<Item = &Recording> {
        let kept = self.spoken.kept.iter();
        kept.filter(|r| self.is_about(asked, &r.about))
    }

    fn is_about(&self, asked: &Asked, about: &About) -> bool {
        let About::Answer { host, block, on } = about else {
            return false;
        };
        (host, block) == (&asked.place.host, &asked.place.block)
            && match on {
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
        let waits = matches!(&self.spoken.now, Now::Ends(_, about) if self.is_about(&asked, about));
        self.spoken.waits = waits.then(|| Waits {
            typed: self.typed(&asked),
            asked,
            press,
        });
        waits
    }

    pub(super) fn forget_press(&mut self) {
        self.spoken.waits = None;
        self.forget_start();
    }

    /// The answer with everything that waits for it. What is under way with an earlier answer isn't
    /// sent twice.
    pub(super) fn along(&mut self, asked: &Asked, typed: &str) -> Along {
        let comments = self.comments_to_send(asked);
        let mut parts = comments.clone();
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
            let n = files.len() + 1;
            let sound = recording.sound.clone();
            files.push(File::bytes(format!("voice-note-{n}.mp3"), sound));
            let said = format!("Voice note {n}.");
            let Some(part) = recording.about.part() else {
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
            let (host, block) = (asked.place.host, &asked.place.block);
            let how = self.takes_sound(host, block, LISTEN).unwrap_or_default();
            text = format!("{text}\n\n{how}");
        }
        Along {
            text: text.trim_start().to_owned(),
            comments,
            recordings,
            files,
        }
    }

    /// Keeps the time on the button right and moves the wave on while he speaks.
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
        let Now::Listens(_, level, _) = &self.spoken.now else {
            return false;
        };
        tx.wake_after(TICK);
        level.draw();
        level.changed()
    }
}

/// The space bar begins a recording where nothing is typed yet, and ends it there. Enter ends it
/// too, and Esc drops it. The shortcut of voice notes does the same with text.
pub(super) fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let bare = ev.mods == Mods::default();
    match &ev.key {
        Key::Text(space) if bare && space == " " && s.space_records(tx) => {
            if !tx.key_repeat() {
                s.switch_recording(tx);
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

fn figures(words: String) -> El {
    text(words)
        .font(look::body())
        .font_features([look::TABULAR])
        .color(rgb(look::tone(0.94)))
}

/// The recordings of the reply, and the button for one more unless he writes a comment.
pub(super) fn beside_reply(s: &Workspace) -> Option<El> {
    let key = "reply-voice";
    let controls = controls(s, &s.about_reply()?, key, !s.page.has_keyboard());
    row_of(s, controls, key, false)
}

pub(super) fn beside_comment(s: &Workspace) -> Option<(El, f32)> {
    let key = "comment-voice";
    let mut controls = controls(s, &s.about_comment()?, key, true);
    if controls.level.is_none() || controls.kept.is_empty() {
        return Some((row_of(s, controls, key, true)?, 36.));
    }
    // While he speaks, the ones before stand above, as the words about silence need the whole row.
    let kept = row().gap(8.).children(std::mem::take(&mut controls.kept));
    let speaks = row_of(s, controls, key, true)?;
    let both = rune::col().items_end().gap(8.).child(kept).child(speaks);
    Some((both, 28. + 8. + 36.))
}

fn row_of(s: &Workspace, controls: Controls, key: &'static str, small: bool) -> Option<El> {
    let Controls {
        kept,
        level,
        time,
        button,
    } = controls;
    if kept.is_empty() && button.is_none() {
        return None;
    }
    let level = level.map(|level| voice_level::beside(s, level, small));
    let button = button.map(|button| match time {
        Some(time) => button.children(level).child(time),
        // Its icon ends where everything above it does.
        None => button.mr(-8.),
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

#[derive(Default)]
pub(super) struct Controls<'a> {
    /// The recordings about this that aren't on their way yet.
    pub kept: Vec<El>,
    /// How well he is heard while he speaks.
    pub level: Option<&'a Level>,
    /// How long he speaks already.
    pub time: Option<El>,
    /// For one more, or to stop.
    pub button: Option<El>,
}

pub(super) fn controls<'a>(
    s: &'a Workspace,
    about: &About,
    key: &'static str,
    records: bool,
) -> Controls<'a> {
    // What it records for the reply shows there, also while a field of the page has the keyboard.
    let here = match &s.spoken.now {
        Now::Listens(_, _, on) | Now::Ends(_, on) => Some(on == about),
        Now::Quiet => None,
    };
    // It can end where another model or server has been picked that takes none.
    let records = here.unwrap_or(records && s.can_record(about));
    let kept: Vec<El> = s
        .spoken
        .kept
        .iter()
        .filter(|r| r.about == *about && !s.starts_with(r.id))
        .map(kept)
        .collect();
    let (level, length) = match &s.spoken.now {
        Now::Listens(_, level, _) => (Some(level), Some(level.length())),
        Now::Ends(length, _) => (None, Some(*length)),
        Now::Quiet => (None, None),
    };
    let listens = level.is_some();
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
        let button = look::icon_action(key, &look::MIC, label, &keys, |s, tx| {
            s.switch_recording(tx);
        });
        match level {
            Some(level) => button.fill(voice_level::fill(level)),
            None => button,
        }
    });
    let time = length.filter(|_| records).map(clock);
    Controls {
        kept,
        level: level.filter(|_| records),
        time: time.map(|time| figures(time).key("voice-status").role("status")),
        button,
    }
}

/// The shape of a recording, whose length goes behind the wave.
pub(super) fn chip() -> El {
    row()
        .h(28.)
        .px(8.)
        .gap(6.)
        .center_y()
        .radius(7.)
        .continuous_corners()
        .child(look::glyph(&look::WAVE))
}

/// One that goes along, and a press takes it out.
fn kept(recording: &Recording) -> El {
    let id = recording.id;
    let length = clock(recording.length);
    chip()
        .key(format!("voice-note:{id}"))
        .role("button")
        .label(format!("Remove the voice note of {length}"))
        .help("Remove the voice note")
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
        .child(figures(length))
        .child(look::glyph(&look::REMOVE))
}
