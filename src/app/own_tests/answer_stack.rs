//! Answer Stack in the window: one shortcut goes through every pane that waits, on every host,
//! and what is pressed for one never reaches the next. The round itself is
//! `overlay/round_tests.rs`.
use super::question_card_tests::{
    answers, asking, asks, one_asks, record, report, settle, split, wake, write,
};
use super::*;
use rex_rune::connection::{
    Command, Connection, TerminalSender,
    activity::{BlockedKind, ProgramState, StatusRecord},
    questions::{Refused, Request, Sent},
};
use std::time::{Duration, Instant};

const GRID: &str = "overlay-grid:";

/// The pane `block` waits on a permission dialog, with a live terminal of 100 columns.
fn dialog(ws: &mut Workspace, host: usize, block: &str, sender: &flume::Sender<HostCommand>) {
    let dialog = StatusRecord {
        kind: Some(BlockedKind::Permission),
        ..record(ProgramState::Blocked)
    };
    let records = [(String::new(), dialog)].into();
    ws.hosts[host].model.activity.insert(block.into(), records);
    let connection = Connection {
        model: Default::default(),
        commands: TerminalSender::new(sender.clone(), "other".into(), block.into()),
        wake: flume::unbounded().1,
    };
    let mut terminal = ghostty_vt::Terminal::new(ghostty_vt::TerminalOptions {
        cols: 100,
        rows: 60,
        ..Default::default()
    })
    .unwrap();
    terminal.vt_write(b"Do you want to proceed?\r\n");
    {
        let mut m = connection.model.lock().unwrap();
        m.connected = true;
        m.control_connected = true;
        // This window sized it before, in its own tab.
        m.owner = true;
        let mut renderer = rex_rune::terminal::Renderer::new().unwrap();
        m.frame = Some(std::sync::Arc::new(renderer.frame(&terminal).unwrap()));
    }
    let id = ws.hosts[host].id;
    let terminals = &mut ws.hosts[host].model.terminals;
    terminals.insert(block.to_owned(), connection.clone());
    let mut term = crate::app::term::Term::new(connection);
    term.refresh();
    ws.terminals.insert((id, block.to_owned()), term);
}

/// The first host asks in "front", the second in "build".
fn two() -> (Runtime<Workspace>, Vec<flume::Receiver<HostCommand>>) {
    let (mut rt, hosts) = asking((1920., 1200.));
    wake(&mut rt, |s| {
        asks(s, 0, "front", "How far?", &["Near", "Far"]);
    });
    (rt, hosts)
}

fn chord(rt: &mut Runtime<Workspace>, key: Key, shift: bool) {
    let mods = Mods {
        ctrl: true,
        shift,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: key.clone(),
        mods,
    });
    rt.key_up(KeyEvent { key, mods });
    settle(rt);
}

fn shortcut(rt: &mut Runtime<Workspace>) {
    chord(rt, Key::Command('j'), true);
}

/// He looks at what came before he presses a key.
fn look(rt: &mut Runtime<Workspace>) {
    std::thread::sleep(Duration::from_millis(400));
    settle(rt);
}

fn digit(rt: &mut Runtime<Workspace>, n: u8) {
    press(rt, Key::Text(n.to_string()));
}

/// Presses a key before the pane in front takes any, on a machine of any speed. The pane came
/// after `since` and takes none for at least `guard` milliseconds.
fn too_early(
    rt: &mut Runtime<Workspace>,
    since: Instant,
    guard: u64,
    press: impl FnOnce(&mut Runtime<Workspace>),
) {
    let ready = *rt.state.answer_stack_ready();
    assert!(ready >= since + Duration::from_millis(guard));
    *rt.state.answer_stack_ready() = ready + Duration::from_secs(600);
    press(rt);
    *rt.state.answer_stack_ready() = ready;
}

/// The pane whose terminal shows, and where the round is.
fn shown(rt: &Runtime<Workspace>) -> Option<(String, String)> {
    let (_, block) = rt.state.overlay_focused_block()?;
    let at = rt.elements().into_iter();
    let at = at.filter(|e| e.key.as_deref() == Some("answer-stack-at"));
    Some((block, at.filter_map(|e| e.text).next().unwrap_or_default()))
}

fn focused(rt: &Runtime<Workspace>) -> Option<String> {
    let mut all = rt.elements().into_iter();
    all.find(|e| e.focused).and_then(|e| e.key)
}

#[test]
fn one_shortcut_answers_every_pane_that_waits_and_ends_where_he_was() {
    let (mut rt, hosts) = two();
    let (selected, had) = (rt.state.model().selected.clone(), focused(&rt));
    shortcut(&mut rt);
    let first = shown(&rt).unwrap();
    assert_eq!(first.1, "1 of 2");
    look(&mut rt);
    let now = Instant::now();
    digit(&mut rt, 2);
    // The next one shows although nothing has come back yet.
    let second = shown(&rt).unwrap();
    assert_ne!(second.0, first.0);
    assert_eq!(second.1, "2 of 2");
    // The second press of a double tap comes too early to be meant for it.
    too_early(&mut rt, now, 300, |rt| digit(rt, 2));
    let sent: Vec<_> = hosts.iter().map(answers).collect();
    assert_eq!(sent.iter().flatten().count(), 1);
    look(&mut rt);
    digit(&mut rt, 1);
    assert!(rt.state.overlay.is_none(), "after the last one he is back");
    assert!(!rt.state.question_card.is_open());
    let last: Vec<_> = hosts.iter().flat_map(answers).collect();
    assert_eq!((last.len(), &*last[0].block), (1, &*second.0));
    assert_eq!(
        (rt.state.model().selected.clone(), focused(&rt)),
        (selected, had)
    );
}

#[test]
fn a_skipped_question_keeps_its_text_and_comes_back_after_the_last() {
    let (mut rt, hosts) = two();
    shortcut(&mut rt);
    let first = shown(&rt).unwrap();
    look(&mut rt);
    write(&mut rt, "not yet");
    shortcut(&mut rt);
    look(&mut rt);
    digit(&mut rt, 1);
    assert_eq!(shown(&rt), Some(first), "the skipped one, under its number");
    look(&mut rt);
    press(&mut rt, Key::Enter);
    let texts: Vec<_> = hosts.iter().flat_map(answers).map(|a| a.text).collect();
    assert!(texts.contains(&"not yet".into()), "{texts:?}");
}

#[test]
fn an_answer_that_did_not_go_out_brings_its_question_back() {
    let (mut rt, hosts) = two();
    shortcut(&mut rt);
    let first = shown(&rt).unwrap();
    look(&mut rt);
    digit(&mut rt, 1);
    let sent: Vec<_> = hosts.iter().flat_map(answers).collect();
    sent[0].reply.send(Sent::No(Refused::Disconnected)).unwrap();
    settle(&mut rt);
    assert_ne!(shown(&rt).unwrap().0, first.0);
    look(&mut rt);
    digit(&mut rt, 1);
    assert_eq!(shown(&rt), Some(first));
}

#[test]
fn a_dialog_gets_the_keys_at_its_own_size_and_none_that_came_too_early() {
    let (mut rt, hosts) = two();
    let (sender, terminal) = flume::unbounded();
    wake(&mut rt, |s| {
        split(s);
        dialog(s, 1, "beside", &sender);
    });
    let typed = || {
        let sent: Vec<_> = terminal.try_iter().collect();
        assert!(
            !sent.iter().any(|c| matches!(
                c,
                HostCommand::Terminal {
                    command: Command::Resize(..),
                    ..
                }
            )),
            "the pane keeps the size its own tab gave it"
        );
        let keys = sent.into_iter().filter_map(|c| match c {
            HostCommand::Terminal {
                command: Command::Key(k),
                ..
            } => Some(k),
            _ => None,
        });
        keys.filter(|k| k["action"] == "press").count()
    };
    let now = Instant::now();
    shortcut(&mut rt);
    while shown(&rt).unwrap().0 != "beside" {
        press(&mut rt, Key::Tab);
    }
    assert!(has(&rt, &format!("{GRID}beside")));
    assert_eq!(
        focused(&rt),
        None,
        "nothing behind the overlay has the keyboard"
    );
    too_early(&mut rt, now, 300, |rt| digit(rt, 1));
    assert_eq!(typed(), 0, "it was meant for the one before");
    look(&mut rt);
    press(&mut rt, Key::Escape);
    assert_eq!(typed(), 1, "a dialog gets Esc too");
    let claims = |rx: &flume::Receiver<HostCommand>| {
        rx.try_iter()
            .any(|c| matches!(c, HostCommand::Claim { session, .. } if session == "other"))
    };
    assert!(!hosts.iter().any(claims), "typing takes no size either");
    // The program goes on by itself: a key he presses just then is not the next one's.
    let now = std::cell::Cell::new(Instant::now());
    report(&mut rt, |s| {
        let records = [(String::new(), record(ProgramState::Working))].into();
        s.hosts[1].model.activity.insert("beside".into(), records);
    });
    until(&mut rt, "the next pane", |rt| {
        let left = shown(rt).unwrap().0 != "beside";
        if !left {
            now.set(Instant::now());
        }
        left
    });
    // The question's own guard is over by then, and only the longer one of the round is left.
    std::thread::sleep(Duration::from_millis(400));
    too_early(&mut rt, now.get(), 700, |rt| digit(rt, 1));
    assert!(hosts.iter().flat_map(answers).next().is_none());
}

#[test]
fn ctrl_enter_types_into_the_terminal_of_a_question_and_goes_back() {
    let (mut rt, hosts) = asking((1920., 1200.));
    let (sender, terminal) = flume::unbounded();
    wake(&mut rt, |s| {
        dialog(s, 1, "build", &sender);
        asks(s, 1, "build", "Which way?", &["Left", "Right"]);
    });
    shortcut(&mut rt);
    look(&mut rt);
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: ctrl,
    });
    // The app looks at its state once more before the field has let go of the keyboard.
    rt.update(|s, tx| {
        s.poll_question(tx);
    });
    settle(&mut rt);
    digit(&mut rt, 2);
    let keys = |c: HostCommand| {
        matches!(
            c,
            HostCommand::Terminal {
                command: Command::Key(_),
                ..
            }
        )
    };
    assert!(terminal.try_iter().any(keys));
    assert!(answers(&hosts[1]).is_empty(), "the digit is the program's");
    chord(&mut rt, Key::Enter, false);
    digit(&mut rt, 2);
    assert_eq!(answers(&hosts[1])[0].text, "2. Right");
}

fn sent_to(terminal: &flume::Receiver<HostCommand>) -> Vec<(String, Command)> {
    let sent = terminal.try_iter().filter_map(|c| match c {
        HostCommand::Terminal { block, command, .. } => Some((block, command)),
        _ => None,
    });
    sent.collect()
}

fn typed(terminal: &flume::Receiver<HostCommand>) -> Vec<String> {
    let typed = |(block, command)| match command {
        Command::Paste(_) => Some(block),
        Command::Key(key) => (key["action"] == "press").then_some(block),
        _ => None,
    };
    sent_to(terminal).into_iter().filter_map(typed).collect()
}

#[test]
fn a_paste_reaches_the_terminal_only_while_that_takes_his_keys() {
    let (mut rt, _hosts) = asking((1920., 1200.));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("yes");
    rt.use_clipboard(&clipboard);
    let (sender, terminal) = flume::unbounded();
    wake(&mut rt, |s| {
        dialog(s, 1, "build", &sender);
        asks(s, 1, "build", "Which way?", &["Left", "Right"]);
        split(s);
        dialog(s, 1, "beside", &sender);
    });
    shortcut(&mut rt);
    look(&mut rt);
    let paste = |rt: &mut Runtime<Workspace>| chord(rt, Key::Command('v'), true);
    let pasted = |rt: &Runtime<Workspace>| {
        let mut texts = rt.elements().into_iter().filter_map(|e| e.text);
        texts.any(|text| text == "yes")
    };
    assert_eq!(shown(&rt).unwrap().0, "build");
    paste(&mut rt);
    assert!(pasted(&rt), "the reply gets it");
    let now = Instant::now();
    press(&mut rt, Key::Tab);
    assert_eq!(shown(&rt).unwrap().0, "beside");
    too_early(&mut rt, now, 300, |rt| {
        paste(rt);
        press(rt, Key::Tab);
    });
    assert_eq!(shown(&rt).unwrap().0, "beside");
    assert!(!pasted(&rt));
    assert_eq!(typed(&terminal), [""; 0]);
    look(&mut rt);
    paste(&mut rt);
    assert_eq!(typed(&terminal), ["beside"]);
}

#[test]
fn a_paste_shortcut_of_his_own_goes_to_the_reply_and_none_that_came_too_early() {
    let (mut rt, _hosts) = two();
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("yes");
    rt.use_clipboard(&clipboard);
    let keys = serde_json::json!([{"keys":"ctrl+shift+y","action":"pane.paste"}]);
    super::bindings_integration_tests::overrides(&mut rt.state, keys);
    let (sender, terminal) = flume::unbounded();
    wake(&mut rt, |s| {
        dialog(s, 0, "front", &sender);
        asks(s, 0, "front", "How far?", &["Near", "Far"]);
        dialog(s, 1, "build", &sender);
        asks(s, 1, "build", "Which way?", &["Left", "Right"]);
    });
    shortcut(&mut rt);
    look(&mut rt);
    let reply = |rt: &Runtime<Workspace>| rt.state.question_card.card().unwrap().reply.text.clone();
    let first = shown(&rt).unwrap().0;
    for (paste, text) in [('y', "yes"), ('v', "yesyes")] {
        chord(&mut rt, Key::Command(paste), true);
        assert_eq!(reply(&rt), text);
    }
    let now = Instant::now();
    press(&mut rt, Key::Tab);
    assert_ne!(shown(&rt).unwrap().0, first);
    too_early(&mut rt, now, 300, |rt| {
        chord(rt, Key::Command('y'), true);
        chord(rt, Key::Command('v'), true);
    });
    assert_eq!(reply(&rt), "");
    assert_eq!(typed(&terminal), [""; 0]);
}

#[test]
fn a_key_for_a_dialog_whose_tab_just_closed_reaches_no_other_terminal() {
    let (mut rt, _hosts) = two();
    let (sender, terminal) = flume::unbounded();
    wake(&mut rt, |s| {
        // The terminal behind the overlay takes keys too.
        dialog(s, 0, "front", &sender);
        s.hosts[0].model.activity.remove("front");
        dialog(s, 1, "build", &sender);
    });
    shortcut(&mut rt);
    look(&mut rt);
    assert_eq!(shown(&rt).unwrap().0, "build");
    rt.update(|s, tx| {
        let views = &mut s.hosts[1].model.views;
        views.get_mut("other").unwrap().windows.clear();
        *s.hosts[1].connection.model.lock().unwrap() = s.hosts[1].model.clone();
        s.sync(1, tx);
    });
    press(&mut rt, Key::Enter);
    let reached = typed(&terminal);
    assert!(!reached.contains(&"front".into()), "{reached:?}");
}

#[test]
fn a_press_that_began_on_another_question_answers_nothing() {
    let (mut rt, hosts) = asking((1920., 1200.));
    shortcut(&mut rt);
    look(&mut rt);
    let [x, y, w, h] = super::pane_verb_tests::rect(&rt, "question-choice:1");
    rt.pointer_down(x + w / 2., y + h / 2.);
    wake(&mut rt, |s| {
        asks(s, 1, "build", "Delete it?", &["Delete", "Keep"]);
    });
    look(&mut rt);
    rt.pointer_up(x + w / 2., y + h / 2.);
    settle(&mut rt);
    assert!(answers(&hosts[1]).is_empty());
}

#[test]
fn every_dialog_of_a_split_tab_has_its_turn() {
    let (mut rt, _hosts) = asking((1920., 1200.));
    let (sender, _terminal) = flume::unbounded();
    wake(&mut rt, |s| {
        split(s);
        dialog(s, 1, "build", &sender);
        dialog(s, 1, "beside", &sender);
    });
    shortcut(&mut rt);
    let first = shown(&rt).unwrap();
    assert_eq!(first.1, "1 of 2");
    shortcut(&mut rt);
    assert_ne!(shown(&rt).unwrap().0, first.0);
}

#[test]
fn ctrl_enter_never_confirms_a_dialog() {
    let (mut rt, _hosts) = asking((1920., 1200.));
    let (sender, terminal) = flume::unbounded();
    wake(&mut rt, |s| dialog(s, 1, "build", &sender));
    shortcut(&mut rt);
    look(&mut rt);
    chord(&mut rt, Key::Enter, false);
    assert!(typed(&terminal).is_empty());
}

#[test]
fn quick_preview_takes_the_place_of_answer_stack_and_its_question() {
    let (mut rt, hosts) = asking((1920., 1200.));
    shortcut(&mut rt);
    look(&mut rt);
    rt.update(|s, tx| s.toggle_quick_preview(tx));
    settle(&mut rt);
    assert!(rt.state.is_quick_preview_open());
    assert!(!rt.state.question_card.is_open());
    look(&mut rt);
    digit(&mut rt, 1);
    assert!(answers(&hosts[1]).is_empty());
}

/// The pane asks with a picture of this size for each choice.
pub(super) fn pictured(
    ws: &mut Workspace,
    host: usize,
    block: &str,
    text: &str,
    sizes: &[(u32, u32)],
) {
    asks(
        ws,
        host,
        block,
        text,
        &["One", "Two", "Three", "Four"][..sizes.len()],
    );
    let records = ws.hosts[host].model.activity.get_mut(block).unwrap();
    for (i, (w, h)) in sizes.iter().enumerate() {
        let choice = records.get_mut(&format!("mark/{}", i + 1)).unwrap();
        choice.msg = Some(format!("/{text}/{w}x{h}/{i}.png"));
    }
}

/// The same as [`asking`] in a window, which its threads can reach.
fn window() -> (Runtime<Workspace>, flume::Receiver<HostCommand>) {
    let (ws, mut hosts) = one_asks();
    let size = (1920., 1200.);
    let app = rune::App::new(AppSpec {
        fonts: rune_theme_opencode::FONTS,
        families: super::super::fonts::TEST_FAMILIES,
        on_key: Some(super::super::input::on_window_key),
        poll: Some(super::super::poll),
        ..AppSpec::new("Rex", size, placeholder, view)
    })
    .with_state(ws);
    let handle = app.handle();
    let mut rt = app.headless_runtime(size, Env::new(true, 1.));
    rt.state.handle = handle;
    (rt, hosts.remove(1))
}

/// What the app wants to read from this host now.
pub(super) fn wanted(
    host: &flume::Receiver<HostCommand>,
) -> Vec<rex_rune::connection::questions::Picture> {
    host.try_iter()
        .filter_map(|command| match command {
            HostCommand::Question(request) => match *request {
                Request::Picture(picture) => Some(picture),
                Request::Answer(_) => None,
            },
            _ => None,
        })
        .collect()
}

/// The host sends this one, in the size that its path names.
pub(super) fn send(picture: &rex_rune::connection::questions::Picture) {
    let size = picture.path.split('/').nth(2).unwrap();
    let (w, h) = size.split_once('x').unwrap();
    let image = image::RgbImage::new(w.parse().unwrap(), h.parse().unwrap());
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    picture.reply.send(Ok(bytes.into_inner())).unwrap();
}

pub(super) fn until(
    rt: &mut Runtime<Workspace>,
    what: &str,
    is: impl Fn(&Runtime<Workspace>) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(20);
    while !is(rt) {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(5));
        rt.frame(1. / 60.);
    }
}

const SCREEN: (u32, u32) = (1440, 900);
const PICTURES: [&str; 2] = ["answer-stack-picture:1", "answer-stack-picture:2"];

/// Answer Stack over the pictures of two choices, and the host that asks.
fn over_pictures() -> (Runtime<Workspace>, flume::Receiver<HostCommand>) {
    let (mut rt, host) = window();
    wake(&mut rt, |s| pictured(s, 1, "build", "Which?", &[SCREEN; 2]));
    wanted(&host).iter().for_each(send);
    shortcut(&mut rt);
    until(&mut rt, "both pictures", |rt| has(rt, PICTURES[1]));
    look(&mut rt);
    (rt, host)
}

#[test]
fn pictures_of_the_choices_are_there_large_in_the_first_frame() {
    let (mut rt, host) = window();
    let ask = |s: &mut Workspace| pictured(s, 1, "build", "Which?", &[SCREEN; 2]);
    wake(&mut rt, ask);
    let read = wanted(&host);
    assert_eq!(read.len(), 2, "before he opens Answer Stack");
    read.iter().for_each(send);
    until(&mut rt, "both pictures", |rt| {
        rt.state.pictures_loaded() == 2
    });
    wake(&mut rt, ask);
    assert!(wanted(&host).is_empty(), "each is read once");
    rt.update(|s, tx| s.open_answer_stack(tx));
    rt.frame(1. / 60.);
    let rects = |rt: &_| PICTURES.map(|key| super::pane_verb_tests::rect(rt, key));
    let first = rects(&rt);
    for [_, _, w, h] in first {
        assert!(w > 650., "a card shows them 226 wide: {first:?}");
        assert!((w / h - 1.6).abs() < 0.01, "whole: {first:?}");
    }
    settle(&mut rt);
    assert_eq!(rects(&rt), first, "nothing moves after the first frame");
}

#[test]
fn a_picture_that_comes_late_moves_nothing() {
    let (mut rt, host) = window();
    wake(&mut rt, |s| {
        pictured(s, 1, "build", "Which?", &[SCREEN, (390, 844)])
    });
    let read = wanted(&host);
    shortcut(&mut rt);
    let stage = |rt: &_| super::pane_verb_tests::rect(rt, "answer-stack-pictures");
    let before = stage(&rt);
    send(&read[0]);
    until(&mut rt, "a line that says so", |rt| {
        rt.state.pictures_loaded() == 1 && has(rt, "answer-stack-pictures-wait")
    });
    assert!(!has(&rt, PICTURES[0]), "its place depends on the other");
    // This one is no picture, so the first has the place to itself.
    read[1].reply.send(Ok(b"nothing".to_vec())).unwrap();
    until(&mut rt, "the first", |rt| has(rt, PICTURES[0]));
    assert_eq!(stage(&rt), before);
    assert!(!has(&rt, PICTURES[1]) && has(&rt, "question-choice:2"));
}

#[test]
fn one_picture_shows_by_itself_and_its_number_answers_from_there() {
    let (mut rt, host) = over_pictures();
    let wide = |rt: &_, key| super::pane_verb_tests::rect(rt, key)[2];
    let beside = wide(&rt, PICTURES[0]);
    press(&mut rt, Key::Right);
    assert!(wide(&rt, PICTURES[0]) > 1.5 * beside && !has(&rt, PICTURES[1]));
    press(&mut rt, Key::Right);
    assert!(has(&rt, PICTURES[1]) && !has(&rt, PICTURES[0]));
    press(&mut rt, Key::Right);
    assert!(has(&rt, PICTURES[0]), "around");
    press(&mut rt, Key::Escape);
    assert!(
        PICTURES.iter().all(|key| has(&rt, key)),
        "back to all of them"
    );
    rt.click(PICTURES[1]);
    settle(&mut rt);
    assert!(has(&rt, PICTURES[1]) && !has(&rt, PICTURES[0]));
    digit(&mut rt, 2);
    let sent = answers(&host);
    assert_eq!((sent.len(), &*sent[0].text), (1, "2. Two"));
}

#[test]
fn a_reply_keeps_its_spaces_and_its_arrows_over_the_pictures() {
    let (mut rt, host) = over_pictures();
    write(&mut rt, "no more");
    assert!(PICTURES.iter().all(|key| has(&rt, key)));
    press(&mut rt, Key::Left);
    write(&mut rt, "s");
    press(&mut rt, Key::Enter);
    assert_eq!(answers(&host)[0].text, "no morse");
}

#[test]
fn ctrl_r_goes_from_the_pictures_to_the_terminal_and_back() {
    let (mut rt, _host) = over_pictures();
    chord(&mut rt, Key::Command('r'), false);
    assert!(!has(&rt, PICTURES[0]) && !has(&rt, "answer-stack-pictures"));
    chord(&mut rt, Key::Command('r'), false);
    assert!(has(&rt, PICTURES[0]));
    // To type in the terminal he has to see it.
    chord(&mut rt, Key::Enter, false);
    assert!(!has(&rt, PICTURES[0]) && rt.state.types_in_answer_stack());
}

#[test]
fn pictures_fit_at_every_interface_zoom() {
    let (mut rt, _host) = over_pictures();
    for zoom in [0.7, 1., 1.3, 2.] {
        rt.update(|s, _| s.settings.ui_scale = zoom);
        settle(&mut rt);
        let rect = |key| super::pane_verb_tests::rect(&rt, key);
        let [x, y, w, h] = rect("answer-stack-pictures");
        let all = PICTURES.map(rect);
        let left = all[0][0].min(all[1][0]) - x;
        let right = x + w - (all[0][0] + all[0][2]).max(all[1][0] + all[1][2]);
        assert!((left - right).abs() < 2., "{zoom}: {left} and {right}");
        assert!(left > 23. * zoom, "{zoom}: {left}");
        assert!(all[0][1] > y && all[1][1] + all[1][3] < y + h, "{zoom}");
        // None could be larger: they reach a side, or the end below.
        let end = y + h - all[1][1] - all[1][3];
        assert!(left.min(end) < 26. * zoom, "{zoom}: {left}, {end}");
    }
}

#[test]
fn a_question_that_changes_leaves_the_terminal_he_types_in() {
    let (mut rt, host) = over_pictures();
    chord(&mut rt, Key::Enter, false);
    assert!(rt.state.types_in_answer_stack());
    wake(&mut rt, |s| {
        pictured(s, 1, "build", "Which now?", &[SCREEN; 2])
    });
    wanted(&host).iter().for_each(send);
    until(&mut rt, "the new pictures", |rt| {
        rt.state.pictures_loaded() == 2
    });
    look(&mut rt);
    assert!(rt.state.types_in_answer_stack() && !has(&rt, "answer-stack-pictures"));
    digit(&mut rt, 1);
    assert!(answers(&host).is_empty(), "the digit is the terminal's");
    chord(&mut rt, Key::Command('r'), false);
    assert!(has(&rt, PICTURES[0]) && !rt.state.types_in_answer_stack());
}

#[test]
fn ctrl_shift_r_leaves_the_pane_in_front() {
    let (mut rt, _host) = over_pictures();
    wake(&mut rt, |s| {
        asks(s, 0, "front", "How far?", &["Near", "Far"])
    });
    let before = shown(&rt);
    assert!(before.is_some());
    chord(&mut rt, Key::Command('r'), true);
    assert_eq!(shown(&rt), before);
    assert!(has(&rt, PICTURES[0]));
}

#[test]
fn a_picture_that_could_not_be_read_is_read_again() {
    let (mut rt, host) = window();
    let ask = |s: &mut Workspace| pictured(s, 1, "build", "Which?", &[SCREEN; 2]);
    wake(&mut rt, ask);
    let [late, other] = &wanted(&host)[..] else {
        panic!("one read for each")
    };
    send(other);
    // The host is away while it loads ahead, and the read ends without a file.
    late.reply.send(Err(anyhow::anyhow!("timed out"))).unwrap();
    until(&mut rt, "the other", |rt| rt.state.pictures_loaded() == 1);
    settle(&mut rt);
    shortcut(&mut rt);
    let again = wanted(&host);
    assert_eq!(again.len(), 1, "only the one that failed");
    send(&again[0]);
    until(&mut rt, "both pictures", |rt| has(rt, PICTURES[0]));
}

#[test]
fn a_read_that_nobody_waits_for_changes_nothing() {
    let (mut rt, host) = window();
    let ask = |s: &mut Workspace| pictured(s, 1, "build", "Which?", &[SCREEN; 2]);
    wake(&mut rt, ask);
    let old = wanted(&host);
    // It asks something else, so these are let go, and then the same as before.
    wake(&mut rt, |s| asks(s, 1, "build", "Go on?", &["Yes", "No"]));
    wake(&mut rt, ask);
    let new = wanted(&host);
    assert_eq!((old.len(), new.len()), (2, 2));
    new.iter().for_each(send);
    until(&mut rt, "both pictures", |rt| {
        rt.state.pictures_loaded() == 2
    });
    for read in &old {
        let _ = read.reply.send(Ok(b"nothing".to_vec()));
    }
    std::thread::sleep(Duration::from_millis(200));
    settle(&mut rt);
    assert_eq!(rt.state.pictures_loaded(), 2);
}

#[test]
fn an_arrow_does_nothing_where_a_single_picture_is_as_large_as_it_gets() {
    let (mut rt, host) = window();
    wake(&mut rt, |s| pictured(s, 1, "build", "Which?", &[SCREEN]));
    wanted(&host).iter().for_each(send);
    shortcut(&mut rt);
    until(&mut rt, "the picture", |rt| has(rt, PICTURES[0]));
    look(&mut rt);
    press(&mut rt, Key::Right);
    assert!(!has(&rt, "answer-stack-all-pictures"));
    press(&mut rt, Key::Escape);
    assert!(!rt.state.is_answer_stack_open(), "one Esc closes it");
}

#[test]
fn the_shortcut_starts_with_the_tab_on_screen() {
    let (mut rt, _hosts) = two();
    shortcut(&mut rt);
    assert!(has(&rt, "question-bar:front"));
    press(&mut rt, Key::Escape);
    wake(&mut rt, |s| {
        s.active = 1;
        s.hosts[1].model.selected = Some("other".into());
    });
    shortcut(&mut rt);
    assert!(has(&rt, "question-bar:build"));
}
