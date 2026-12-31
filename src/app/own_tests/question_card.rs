//! One question in the window: what opens it, which keys it takes and what leaves for the asking
//! pane. The order of events is `question_card/flow_tests.rs`.
use super::activity_list_tests::fixture;
use super::pane_verb_tests::rect;
use super::*;
use std::time::Duration;

use rex_rune::connection::{
    activity::{BlockedKind, ProgramState, StatusRecord},
    questions::{Answer, Request, Sent},
};

const BAR: &str = "question-bar:build";

/// The process of the agent that asks.
const AGENT: u64 = 132;

pub(super) fn record(state: ProgramState) -> StatusRecord {
    StatusRecord {
        state,
        live: true,
        owner: Some(AGENT),
        ..Default::default()
    }
}

/// The agent in the pane `block` asks `text`, with these choices.
pub(super) fn asks(ws: &mut Workspace, host: usize, block: &str, text: &str, choices: &[&str]) {
    let choices = choices.iter().enumerate().map(|(i, label)| {
        let record = StatusRecord {
            title: Some((*label).into()),
            ..record(ProgramState::Idle)
        };
        (format!("mark/{}", i + 1), record)
    });
    let question = StatusRecord {
        kind: Some(BlockedKind::Question),
        msg: Some(text.into()),
        stamp: Some(text.into()),
        ..record(ProgramState::Blocked)
    };
    let records = choices.chain([("mark".into(), question)]).collect();
    let model = &mut ws.hosts[host].model;
    model.activity.insert(block.into(), records);
    model.programs.insert(block.into(), "claude".into());
    model.foreground.insert(block.into(), vec![AGENT]);
}

pub(super) fn settle(rt: &mut Runtime<Workspace>) {
    for _ in 0..90 {
        rt.frame(1. / 60.);
    }
}

/// What the hosts report changes, as a worker's wake brings it.
pub(super) fn wake(rt: &mut Runtime<Workspace>, change: impl FnOnce(&mut Workspace)) {
    report(rt, change);
    settle(rt);
}

pub(super) fn report(rt: &mut Runtime<Workspace>, change: impl FnOnce(&mut Workspace)) {
    rt.update(|s, tx| {
        change(s);
        for host in 0..s.hosts.len() {
            *s.hosts[host].connection.model.lock().unwrap() = s.hosts[host].model.clone();
            s.sync(host, tx);
        }
    });
}

/// Two hosts. On the second the tab "build" of the session "other" asks which way to go.
pub(super) fn asking(size: (f32, f32)) -> (Runtime<Workspace>, Vec<flume::Receiver<HostCommand>>) {
    let (ws, hosts) = one_asks();
    let mut rt = polled_runtime_at(ws, size);
    wake(&mut rt, |_| {});
    (rt, hosts)
}

pub(super) fn one_asks() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, hosts) = fixture();
    for host in &mut ws.hosts {
        host.model.activity.clear();
        // Every pane's records have been read.
        host.model.activity_reading = false;
    }
    ws.settings.tabs_by_state = true;
    ws.settings.vertical_tabs = true;
    if !ws.effective_sidebar_open() {
        ws.sidebar.toggle();
    }
    asks(&mut ws, 1, "build", "Which way?", &["Left", "Right"]);
    (ws, hosts)
}

/// Opens Answer Stack on the first pane that asks.
fn open(rt: &mut Runtime<Workspace>) {
    rt.update(|s, tx| {
        let panes = s.waiting_panes(std::time::Instant::now());
        if let Some(at) = panes.iter().position(|pane| pane.asks) {
            s.open_round(&panes, at, tx);
        }
    });
    settle(rt);
    // It takes no answer in its first moment, so a key already on its way answers nothing.
    std::thread::sleep(Duration::from_millis(400));
}

pub(super) fn answers(host: &flume::Receiver<HostCommand>) -> Vec<Answer> {
    host.try_iter()
        .filter_map(|command| match command {
            HostCommand::Question(request) => match *request {
                Request::Answer(answer) => Some(answer),
                Request::Picture(_) => None,
            },
            _ => None,
        })
        .collect()
}

pub(super) fn write(rt: &mut Runtime<Workspace>, text: &str) {
    for c in text.chars() {
        press(rt, Key::Text(c.to_string()));
    }
}

#[test]
fn a_question_only_marks_its_row_until_he_opens_it_and_one_key_answers_the_pane_that_asked() {
    let (mut rt, hosts) = asking((1280., 800.));
    assert!(
        rt.state.overlay.is_none(),
        "a question never opens by itself"
    );
    assert!(!rt.state.question_card.is_open());
    open(&mut rt);
    assert!(has(&rt, BAR));
    press(&mut rt, Key::Text("2".into()));
    assert!(answers(&hosts[0]).is_empty(), "the other host");
    let sent = answers(&hosts[1]);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (&*sent[0].session, &*sent[0].block, &*sent[0].text),
        ("other", "build", "2. Right")
    );
    settle(&mut rt);
    assert!(!has(&rt, BAR), "the last answer closes it");
    press(&mut rt, Key::Text("1".into()));
    assert!(answers(&hosts[1]).is_empty(), "an answer goes out once");
    sent[0].reply.send(Sent::Yes).unwrap();
    settle(&mut rt);
    assert!(rt.state.last_terminal_input.is_some(), "it was typing");
}

#[test]
fn a_shell_that_shows_a_question_gets_no_answer() {
    let (mut rt, hosts) = asking((1280., 800.));
    wake(&mut rt, |s| {
        let model = &mut s.hosts[1].model;
        model.programs.insert("build".into(), "bash".into());
    });
    let waits = rt.state.waiting_panes(std::time::Instant::now());
    assert_eq!(waits.len(), 1, "its row still says that it waits");
    assert!(!waits[0].asks, "only its terminal can answer");
    rt.update(|s, tx| s.open_round(&waits, 0, tx));
    settle(&mut rt);
    assert!(!has(&rt, BAR));
    std::thread::sleep(Duration::from_millis(400));
    press(&mut rt, Key::Text("1".into()));
    assert!(answers(&hosts[1]).is_empty());
}

#[test]
fn a_question_stays_while_a_connection_that_came_back_reads_who_asks_it() {
    let (mut rt, hosts) = asking((1280., 800.));
    open(&mut rt);
    write(&mut rt, "Go lef");
    let known = rt.state.hosts[1].model.programs.clone();
    wake(&mut rt, |s| {
        s.hosts[1].model.programs.clear();
        s.hosts[1].model.names_reading = true;
    });
    assert!(has(&rt, BAR));
    wake(&mut rt, |s| {
        s.hosts[1].model.programs = known;
        s.hosts[1].model.names_reading = false;
    });
    write(&mut rt, "t");
    std::thread::sleep(Duration::from_millis(400));
    press(&mut rt, Key::Enter);
    assert_eq!(answers(&hosts[1])[0].text, "Go left");
}

#[test]
fn a_reply_of_several_lines_goes_out_whole_and_digits_in_it_pick_nothing() {
    let (mut rt, hosts) = asking((1280., 800.));
    open(&mut rt);
    write(&mut rt, "a 1");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    write(&mut rt, "b 2");
    assert!(answers(&hosts[1]).is_empty());
    press(&mut rt, Key::Enter);
    let sent = answers(&hosts[1]);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].text, "a 1\nb 2");
}

#[test]
fn a_page_scrolls_with_its_keys_and_every_other_key_is_the_replys() {
    let (mut rt, _hosts) = asking((1280., 800.));
    open(&mut rt);
    let moves = |rt: &Runtime<Workspace>, key: Key, ctrl: bool| {
        let mods = Mods {
            ctrl,
            ..Mods::default()
        };
        rt.state.moves_page(&KeyEvent { key, mods })
    };
    let space = || Key::Text(" ".into());
    for key in [space(), Key::Down, Key::Right, Key::PageDown] {
        assert!(moves(&rt, key, false));
    }
    for letter in ["c", "2", "ü"] {
        assert!(!moves(&rt, Key::Text(letter.into()), false), "{letter}");
    }
    write(&mut rt, "go");
    for key in [space(), Key::Down, Key::Right, Key::Enter] {
        assert!(!moves(&rt, key, false), "the reply has text");
    }
    assert!(moves(&rt, Key::PageDown, false));
}

#[test]
fn a_question_stays_with_its_text_while_its_host_is_offline() {
    let (mut rt, hosts) = asking((1280., 800.));
    open(&mut rt);
    write(&mut rt, "wait");
    wake(&mut rt, |s| s.hosts[1].model.connected = false);
    assert!(has(&rt, BAR) && has(&rt, "question-status"));
    press(&mut rt, Key::Enter);
    assert!(
        answers(&hosts[1]).is_empty(),
        "nothing leaves for a host that is gone"
    );
    wake(&mut rt, |s| s.hosts[1].model.connected = true);
    assert!(!has(&rt, "question-status"));
    press(&mut rt, Key::Enter);
    assert_eq!(answers(&hosts[1])[0].text, "wait");
}

#[test]
fn in_a_low_window_the_down_key_shows_the_last_choice_and_its_number_picks_it() {
    let (mut rt, hosts) = asking((640., 480.));
    let long =
        "A choice with so many words that it needs several lines of the window, and then more";
    wake(&mut rt, |s| {
        asks(s, 1, "build", &"Why? ".repeat(60), &[long; 4])
    });
    open(&mut rt);
    let whole = |rt: &Runtime<Workspace>| {
        let (area, last) = (rect(rt, "question-asked"), rect(rt, "question-choice:4"));
        last[1] + last[3] <= area[1] + area[3] + 1.
    };
    assert!(!whole(&rt), "the test needs a question that scrolls");
    for _ in 0..4 {
        press(&mut rt, Key::Down);
    }
    settle(&mut rt);
    assert!(whole(&rt));
    let [_, y, _, h] = rect(&rt, BAR);
    assert!(y >= 8. && y + h <= 472., "inside the window");
    press(&mut rt, Key::Text("4".into()));
    assert_eq!(answers(&hosts[1])[0].text, format!("4. {long}"));
}

#[test]
fn in_a_low_window_a_long_reply_leaves_room_for_what_is_asked() {
    let (mut rt, _hosts) = asking((640., 480.));
    open(&mut rt);
    rt.ime(rune::Ime::Commit("One more line.\n".repeat(20)));
    settle(&mut rt);
    let [_, y, _, h] = rect(&rt, "question-reply");
    assert!(h > 60. && y + h <= 472., "{y} {h}");
    assert!(rect(&rt, "question-asked")[3] > 80.);
}

/// A second pane beside "build" in its tab, which has the keyboard there.
pub(super) fn split(ws: &mut Workspace) {
    let view = ws.hosts[1].model.views.get_mut("other").unwrap();
    let tab = &mut view.windows[0];
    let mut pane = tab.layers[0].blocks[0].clone();
    pane.block_id = Some("beside".into());
    tab.layers[0].blocks.push(pane);
    tab.focused_block_id = Some("beside".into());
}

#[test]
fn the_pane_it_opens_on_comes_first_and_each_gets_its_own_answer() {
    for (pressed, other) in [("build", "beside"), ("beside", "build")] {
        let (mut rt, hosts) = asking((1280., 800.));
        wake(&mut rt, |s| {
            split(s);
            asks(s, 1, "beside", "How far?", &["Near"]);
        });
        rt.update(|s, tx| {
            let panes = s.waiting_panes(std::time::Instant::now());
            let at = panes.iter().position(|pane| pane.place.block == pressed);
            s.open_round(&panes, at.unwrap(), tx);
        });
        settle(&mut rt);
        assert!(has(&rt, &format!("question-bar:{pressed}")));
        press(&mut rt, Key::Tab);
        settle(&mut rt);
        assert!(has(&rt, &format!("question-bar:{other}")));
        std::thread::sleep(Duration::from_millis(400));
        press(&mut rt, Key::Text("1".into()));
        assert_eq!(answers(&hosts[1])[0].block, other);
    }
}

#[test]
fn the_tab_of_a_question_opens_on_the_pane_that_asked() {
    let (mut rt, hosts) = asking((1280., 800.));
    wake(&mut rt, split);
    open(&mut rt);
    hosts[1].try_iter().count();
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert!(!has(&rt, BAR));
    assert!(
        rt.state.pending_find.is_some(),
        "typing waits until the asking pane has the keyboard"
    );
}

#[test]
fn a_pane_shows_no_question_before_its_other_reports_are_read() {
    let (mut rt, _hosts) = asking((1280., 800.));
    wake(&mut rt, |s| s.hosts[1].model.activity_reading = true);
    open(&mut rt);
    assert!(!has(&rt, BAR));
    wake(&mut rt, |s| {
        s.hosts[1].model.status_read.insert("build".into());
    });
    open(&mut rt);
    assert!(has(&rt, BAR), "although the host still reads other panes");
}

/// Its answer waits in the program's own queue, which must not count as lost.
#[test]
fn a_program_that_works_beside_its_question_is_known_to_work() {
    let (mut rt, _hosts) = asking((1280., 800.));
    assert!(!rt.state.works(1, "build"));
    wake(&mut rt, |s| {
        let records = s.hosts[1].model.activity.get_mut("build").unwrap();
        records.insert(String::new(), record(ProgramState::Working));
    });
    assert!(rt.state.works(1, "build"));
    open(&mut rt);
    assert!(has(&rt, BAR), "it still asks");
}

/// Its terminal has everything the question view shows, and more.
#[test]
fn a_press_on_a_row_that_waits_goes_to_its_terminal_and_its_button_opens_the_question() {
    let (mut rt, hosts) = asking((1280., 800.));
    let (row, button) = ("terminal:1:other:build", "terminal-answer:1:build");
    let [x, y, _, h] = rect(&rt, row);
    assert!(!has(&rt, button));
    rt.pointer_move(x + 20., y + h / 2.);
    settle(&mut rt);
    click(&mut rt, button);
    settle(&mut rt);
    assert!(has(&rt, BAR));
    assert_ne!(rt.state.active, 1, "the screen behind it stays");
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    click(&mut rt, row);
    settle(&mut rt);
    assert!(!has(&rt, BAR));
    assert_eq!(rt.state.active, 1);
    assert!(answers(&hosts[1]).is_empty());
}

#[test]
fn in_the_other_sidebars_a_row_that_waits_goes_to_its_terminal_too() {
    let (mut rt, _hosts) = asking((1280., 800.));
    wake(&mut rt, |s| s.settings.vertical_tabs = false);
    click(&mut rt, "session:1:other");
    settle(&mut rt);
    assert!(!has(&rt, BAR));
    assert_eq!(rt.state.active, 1);

    let (mut rt, _hosts) = asking((1280., 800.));
    wake(&mut rt, |s| s.settings.interface.sidebar_activity = true);
    let (id, epoch) = (rt.state.hosts[1].id, rt.state.hosts[1].model.activity_epoch);
    click(
        &mut rt,
        &crate::app::activity_sidebar::pane_key(id, epoch, "build"),
    );
    settle(&mut rt);
    assert!(!has(&rt, BAR));
    assert_eq!(rt.state.active, 1);
}

/// Its row waits until the program has read the answer.
#[test]
fn the_button_of_an_answered_question_never_opens_another() {
    let (mut rt, hosts) = asking((1280., 800.));
    wake(&mut rt, |s| {
        asks(s, 0, "front", "How far?", &["Near", "Far"]);
    });
    let answer = |rt: &mut Runtime<Workspace>| {
        rt.update(|s, tx| s.answer_tab(1, "other", "build", tx));
        settle(rt);
    };
    answer(&mut rt);
    assert!(has(&rt, BAR));
    std::thread::sleep(Duration::from_millis(400));
    press(&mut rt, Key::Text("2".into()));
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    assert_eq!(answers(&hosts[1]).len(), 1);
    answer(&mut rt);
    assert!(!rt.state.is_answer_stack_open());
    assert_eq!(rt.state.active, 1);
}
