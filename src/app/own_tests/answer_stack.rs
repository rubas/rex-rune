//! Answer Stack in the window: one shortcut goes through every pane that waits, on every host,
//! and what is pressed for one never reaches the next. The round itself is
//! `overlay/round_tests.rs`.
use super::question_card_tests::{answers, asking, asks, record, settle, split, wake, write};
use super::*;
use rex_rune::connection::{
    Command, Connection, TerminalSender,
    activity::{BlockedKind, ProgramState, StatusRecord},
    questions::{Refused, Sent},
};
use std::time::Duration;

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
    assert!(
        !has(&rt, &format!("question-card:{}", first.0)),
        "no card beside it"
    );
    look(&mut rt);
    digit(&mut rt, 2);
    // The next one shows although nothing has come back yet.
    let second = shown(&rt).unwrap();
    assert_ne!(second.0, first.0);
    assert_eq!(second.1, "2 of 2");
    // The second press of a double tap comes too early to be meant for it.
    digit(&mut rt, 2);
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
    digit(&mut rt, 1);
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
    wake(&mut rt, |s| {
        let records = [(String::new(), record(ProgramState::Working))].into();
        s.hosts[1].model.activity.insert("beside".into(), records);
    });
    std::thread::sleep(Duration::from_millis(300));
    settle(&mut rt);
    assert_ne!(shown(&rt).unwrap().0, "beside");
    std::thread::sleep(Duration::from_millis(400));
    digit(&mut rt, 1);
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
    for block in ["build", "beside"] {
        assert_eq!(shown(&rt).unwrap().0, block);
        chord(&mut rt, Key::Command('v'), true);
        let early = typed(&terminal);
        assert!(early.is_empty(), "{block} got {early:?}");
        let mut texts = rt.elements().into_iter().filter_map(|e| e.text);
        assert_eq!(texts.any(|text| text == "yes"), block == "build");
        press(&mut rt, Key::Tab);
    }
    press(&mut rt, Key::Tab);
    assert_eq!(shown(&rt).unwrap().0, "beside");
    look(&mut rt);
    chord(&mut rt, Key::Command('v'), true);
    assert_eq!(typed(&terminal), ["beside"]);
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
