//! Voice notes and comments on pictures: what an answer takes along, for an agent that listens and
//! for one that doesn't. The recorder of the tests hands over a fixture once it ends.
use super::answer_stack_tests::{pictured, send, until, wanted};
use super::question_card_tests::{answers, one_asks, settle, wake, write};
use super::*;
use rex_rune::connection::{
    activity::{ProgramState, StatusRecord},
    questions::{Answer, Refused, Sent},
};
use std::time::Duration;

const PICTURE: &str = "answer-stack-picture:1";

const SAYS: &str = "cat > /dev/null; echo too tight";

/// "build" asks which way to go, with a picture of the first way, and the shell runs `says` for the
/// words of each voice note.
fn asked(says: &str) -> (Runtime<Workspace>, flume::Receiver<HostCommand>) {
    let (mut ws, mut hosts) = one_asks();
    pictured(&mut ws, 1, "build", "Which way?", &[(800, 600); 2]);
    let folder = tempfile::tempdir().unwrap();
    let config = serde_json::json!({ "command": ["sh", "-c", says] });
    std::fs::write(folder.path().join("voice.json"), config.to_string()).unwrap();
    ws.spoken = crate::app::spoken::Spoken::start(&folder.path().join("workspace.json"));
    let app = rune::App::new(AppSpec {
        fonts: rune_theme_opencode::FONTS,
        families: crate::app::fonts::TEST_FAMILIES,
        on_key: Some(crate::app::input::on_window_key),
        ..AppSpec::new("Rex", (1280., 800.), placeholder, view)
    });
    ws.handle = app.handle();
    let mut rt = app
        .init(move || ws)
        .headless_runtime((1280., 800.), Env::new(true, 1.));
    rt.poll = Some(crate::app::poll);
    let host = hosts.remove(1);
    wake(&mut rt, |_| {});
    wanted(&host).iter().for_each(send);
    rt.update(|s, tx| {
        let panes = s.waiting_panes(std::time::Instant::now());
        s.open_round(&panes, 0, tx);
    });
    until(&mut rt, "the pictures", |rt| has(rt, PICTURE));
    settle(&mut rt);
    std::thread::sleep(Duration::from_millis(400));
    (rt, host)
}

/// Begins a voice note, or ends it.
fn switch(rt: &mut Runtime<Workspace>) {
    rt.key(KeyEvent {
        key: Key::Command('m'),
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    });
    settle(rt);
}

fn speak(rt: &mut Runtime<Workspace>) {
    switch(rt);
    switch(rt);
}

/// Makes the first picture large, and clicks into its middle.
fn point(rt: &mut Runtime<Workspace>) {
    for _ in 0..2 {
        click(rt, PICTURE);
        settle(rt);
    }
    assert!(has(rt, "page-comment-note"));
}

/// Waits for the answer, whose words may still be on their way.
fn sent(rt: &mut Runtime<Workspace>, host: &flume::Receiver<HostCommand>) -> Vec<Answer> {
    for _ in 0..50 {
        settle(rt);
        let sent = answers(host);
        if !sent.is_empty() {
            return sent;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Vec::new()
}

#[test]
fn an_answer_takes_the_comments_on_a_picture_and_the_words_of_voice_notes_along() {
    let (mut rt, host) = asked(SAYS);
    point(&mut rt);
    write(&mut rt, "Here 1");
    assert!(
        answers(&host).is_empty(),
        "a digit in a comment picks nothing"
    );
    speak(&mut rt);
    press(&mut rt, Key::Enter);
    speak(&mut rt);
    assert!(rt.state.question_card.card().unwrap().reply.text.is_empty());
    press(&mut rt, Key::Enter);
    let sent = sent(&mut rt, &host);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].text,
        "too tight\n\nMy comments on the pictures, each at the spot I clicked:\n- On /Which way?/800x600/0.png \
         at x 400, y 300 of 800 x 600 px: Here 1 too tight\n\nI spoke some of this, so a word may be \
         misheard."
    );
    sent[0].reply.send(Sent::Yes).unwrap();
    settle(&mut rt);
    assert!(rt.state.settings.page_comments.is_empty());
    assert_eq!(rt.state.spoken.parts().count(), 0);
}

#[test]
fn an_answer_that_was_not_sent_keeps_its_voice_notes() {
    let (mut rt, host) = asked(SAYS);
    point(&mut rt);
    speak(&mut rt);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Text("2".into()));
    let first = sent(&mut rt, &host);
    assert!(first[0].text.starts_with("2. Two\n\nMy comments"));
    assert!(first[0].text.contains("px: too tight"));
    first[0]
        .reply
        .send(Sent::No(Refused::Disconnected))
        .unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.spoken.parts().count(), 1);
}

#[test]
fn an_answer_waits_for_the_words_and_stays_when_there_are_none() {
    let (mut rt, host) = asked("cat > /dev/null; sleep 0.5; echo too tight");
    speak(&mut rt);
    press(&mut rt, Key::Enter);
    assert!(answers(&host).is_empty(), "its words are not there yet");
    assert!(sent(&mut rt, &host)[0].text.starts_with("too tight\n"));

    let (mut rt, host) = asked("cat > /dev/null; exit 1");
    speak(&mut rt);
    press(&mut rt, Key::Enter);
    assert!(sent(&mut rt, &host).is_empty());
    assert!(rt.state.reply_is_spoken(), "he can try again");
    assert!(!rt.state.notices.is_empty());
}

#[test]
fn an_agent_that_listens_gets_the_recordings_before_the_answer() {
    let (mut rt, host) = asked("cat > /dev/null; exit 1");
    rt.update(|s, _| {
        let model = &mut s.hosts[1].model;
        model.protocol.api_revision = Some(37);
        model.programs.insert("build".into(), "codex".into());
        model.foreground.insert("build".into(), vec![132]);
        let fact = StatusRecord {
            title: Some("astra".into()),
            owner: Some(132),
            state: ProgramState::Idle,
            live: true,
            ..Default::default()
        };
        let records = model.activity.get_mut("build").unwrap();
        records.insert("rex-rune/model".into(), fact);
    });
    assert!(rt.state.hears(rt.state.hosts[1].id, "build"));
    speak(&mut rt);
    write(&mut rt, "See");
    press(&mut rt, Key::Enter);
    let mut commands = host
        .try_iter()
        .filter(|c| matches!(c, HostCommand::Upload { .. } | HostCommand::Question(_)));
    let upload = commands.find(|c| matches!(c, HostCommand::Upload { .. }));
    let Some(HostCommand::Upload {
        files, on_paste, ..
    }) = upload
    else {
        panic!("no recording");
    };
    assert_eq!(files[0].name, "voice-note-1.mp3");
    assert_eq!(commands.count(), 0, "the answer waits for the paths");
    on_paste.unwrap()();
    let sent = sent(&mut rt, &host);
    assert!(
        sent[0]
            .text
            .starts_with("See\nVoice note 1.\n\nThe voice notes are the MP3 files")
    );
}

#[test]
fn escape_drops_what_he_records_and_nothing_else() {
    let (mut rt, _host) = asked(SAYS);
    switch(&mut rt);
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(rt.state.is_answer_stack_open());
    assert!(!rt.state.reply_is_spoken());
}

#[test]
fn a_choice_that_he_presses_while_he_speaks_takes_the_voice_note_along() {
    let (mut rt, host) = asked(SAYS);
    switch(&mut rt);
    press(&mut rt, Key::Text("2".into()));
    let sent = sent(&mut rt, &host);
    assert!(sent[0].text.starts_with("2. Two\ntoo tight\n\nI spoke"));
}

#[test]
fn an_answer_that_waits_for_words_never_goes_out_once_he_changes_it() {
    let slow = "cat > /dev/null; sleep 0.5; echo too tight";
    let (mut rt, host) = asked(slow);
    speak(&mut rt);
    press(&mut rt, Key::Enter);
    write(&mut rt, "Wait");
    assert!(sent(&mut rt, &host).is_empty());
    press(&mut rt, Key::Enter);
    let sent = sent(&mut rt, &host);
    assert!(sent[0].text.starts_with("Wait\ntoo tight\n"));
}

#[test]
fn another_picture_closes_the_comment_and_a_shortcut_of_his_own_records() {
    let (mut rt, _host) = asked(SAYS);
    point(&mut rt);
    click(&mut rt, "answer-stack-next-picture");
    settle(&mut rt);
    assert!(!has(&rt, "page-comment-note"));

    rt.state.local_keymap =
        crate::app::actions::resolve(&rex_rune::keymap::Overrides::parse(&serde_json::json!([
            {"keys":"ctrl+shift+m","action":null},
            {"keys":"ctrl+shift+y","action":"pane.voice_note"}
        ])));
    rt.state.keymap_generation += 1;
    speak(&mut rt);
    assert!(!rt.state.reply_is_spoken());
    for _ in 0..2 {
        ctrl_shift(&mut rt, 'y');
        settle(&mut rt);
    }
    assert!(rt.state.reply_is_spoken());
}

#[test]
fn a_recording_ends_with_its_comment_and_stays_there() {
    let (mut rt, _host) = asked(SAYS);
    point(&mut rt);
    switch(&mut rt);
    click(&mut rt, "answer-stack-next-picture");
    settle(&mut rt);
    assert_eq!(rt.state.spoken.parts().count(), 1);
    assert!(!rt.state.reply_is_spoken());
}

#[test]
fn the_space_bar_records_in_an_empty_field_and_types_in_one_with_text() {
    let (mut rt, host) = asked(SAYS);
    let space = |rt: &mut Runtime<Workspace>| press(rt, Key::Text(" ".into()));
    space(&mut rt);
    assert!(rt.state.records() && has(&rt, PICTURE));
    space(&mut rt);
    assert!(!rt.state.records() && rt.state.reply_is_spoken());
    write(&mut rt, "a");
    write(&mut rt, " ");
    write(&mut rt, "b");
    assert!(!rt.state.records());
    assert_eq!(rt.state.question_card.card().unwrap().reply.text, "a b");

    point(&mut rt);
    space(&mut rt);
    assert!(rt.state.records());
    space(&mut rt);
    assert_eq!(rt.state.spoken.parts().count(), 1);
    write(&mut rt, "Here");
    write(&mut rt, " ");
    assert!(!rt.state.records());
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Enter);
    let sent = sent(&mut rt, &host);
    assert!(sent[0].text.starts_with("a b\ntoo tight\n"));
    assert!(sent[0].text.contains("too tight\n\nI spoke"));
}

#[test]
fn the_space_bar_ends_a_shortcut_of_several_keys() {
    let (mut rt, _host) = asked(SAYS);
    rt.state.local_keymap =
        crate::app::actions::resolve(&rex_rune::keymap::Overrides::parse(&serde_json::json!([
            {"keys":"ctrl+b>space","action":"pane.voice_note"}
        ])));
    rt.state.keymap_generation += 1;
    let b = KeyEvent {
        key: Key::Command('b'),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    };
    rt.key(b);
    settle(&mut rt);
    assert_eq!(rt.state.bindings.sequence.depth, 1);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(rt.state.bindings.sequence.depth, 0);
    assert!(rt.state.records());
}

#[test]
fn the_space_bar_records_nothing_without_a_microphone() {
    let (mut rt, _host) = asked(SAYS);
    rt.state.spoken = Default::default();
    settle(&mut rt);
    assert!(!has(&rt, "reply-voice"));
    press(&mut rt, Key::Text(" ".into()));
    assert!(!rt.state.records());
}
