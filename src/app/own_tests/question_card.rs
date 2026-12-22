//! The question card in the window: which keys it takes, what leaves for the asking pane, and
//! where it stands. The order of events is `question_card/flow_tests.rs`.
#[path = "question_review.rs"]
mod question_review;

use super::activity_list_tests::fixture;
use super::pane_verb_tests::rect;
use super::*;
use std::time::Duration;

use rex_rune::connection::{
    activity::{BlockedKind, ProgramState, StatusRecord},
    questions::{Answer, Request, Sent},
};

const CARD: &str = "question-card:build";

fn record(state: ProgramState) -> StatusRecord {
    StatusRecord {
        state,
        live: true,
        ..Default::default()
    }
}

/// The pane `block` asks `text`, with these choices.
fn asks(ws: &mut Workspace, host: usize, block: &str, text: &str, choices: &[&str]) {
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
    ws.hosts[host].model.activity.insert(block.into(), records);
}

fn settle(rt: &mut Runtime<Workspace>) {
    for _ in 0..90 {
        rt.frame(1. / 60.);
    }
}

/// What the hosts report changes, as a worker's wake brings it.
fn wake(rt: &mut Runtime<Workspace>, change: impl FnOnce(&mut Workspace)) {
    rt.update(|s, tx| {
        change(s);
        for host in 0..s.hosts.len() {
            *s.hosts[host].connection.model.lock().unwrap() = s.hosts[host].model.clone();
            s.sync(host, tx);
        }
    });
    settle(rt);
}

/// Two hosts. On the second the tab "build" of the session "other" asks which way to go.
fn asking(size: (f32, f32)) -> (Runtime<Workspace>, Vec<flume::Receiver<HostCommand>>) {
    let (ws, hosts) = asker();
    let mut rt = polled_runtime_at(ws, size);
    wake(&mut rt, |_| {});
    (rt, hosts)
}

fn asker() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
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

fn open(rt: &mut Runtime<Workspace>) {
    rt.update(|s, tx| s.open_answer_stack(tx));
    settle(rt);
    past_the_first_moment();
}

/// The card takes no answer in its first moment, so a key already on its way answers nothing.
fn past_the_first_moment() {
    std::thread::sleep(Duration::from_millis(400));
}

fn answers(host: &flume::Receiver<HostCommand>) -> Vec<Answer> {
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

fn write(rt: &mut Runtime<Workspace>, text: &str) {
    for c in text.chars() {
        press(rt, Key::Text(c.to_string()));
    }
}

#[test]
fn a_question_only_marks_its_row_until_he_opens_it_and_one_key_answers_the_pane_that_asked() {
    let (mut rt, hosts) = asking((1280., 800.));
    assert!(!has(&rt, CARD), "a question never opens the card");
    assert!(!rt.state.question_card.is_open());
    open(&mut rt);
    assert!(has(&rt, CARD));
    assert!(rt.state.overlay.is_none(), "no Answer Stack over it");
    press(&mut rt, Key::Text("2".into()));
    assert!(answers(&hosts[0]).is_empty(), "the other host");
    let sent = answers(&hosts[1]);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (&*sent[0].session, &*sent[0].block, &*sent[0].text),
        ("other", "build", "2. Right")
    );
    press(&mut rt, Key::Text("1".into()));
    assert!(answers(&hosts[1]).is_empty(), "an answer goes out once");
    sent[0].reply.send(Sent::Yes).unwrap();
    settle(&mut rt);
    assert!(!has(&rt, CARD), "the last answer closes the card");
    assert!(rt.state.last_terminal_input.is_some(), "it was typing");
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
fn the_card_stays_where_it_was_with_its_text_while_its_host_is_offline() {
    let (mut rt, hosts) = asking((1280., 800.));
    open(&mut rt);
    write(&mut rt, "wait");
    let [x, y, ..] = rect(&rt, CARD);
    assert!(y > 8., "beside its row, not in the corner: {y}");
    wake(&mut rt, |s| s.hosts[1].model.connected = false);
    let [now_x, now_y, ..] = rect(&rt, CARD);
    assert_eq!([now_x, now_y], [x, y]);
    assert!(has(&rt, "question-status"));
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
    let long = "A choice with so many words that it needs several lines of the card, and then more";
    wake(&mut rt, |s| {
        asks(s, 1, "build", &"Why? ".repeat(60), &[long; 4])
    });
    open(&mut rt);
    let whole = |rt: &Runtime<Workspace>| {
        let (area, last) = (rect(rt, "question-asked"), rect(rt, "question-choice:4"));
        last[1] + last[3] <= area[1] + area[3] + 1.
    };
    assert!(!whole(&rt), "the test needs a card that scrolls");
    for _ in 0..4 {
        press(&mut rt, Key::Down);
    }
    settle(&mut rt);
    assert!(whole(&rt));
    let [_, y, _, h] = rect(&rt, CARD);
    assert!(y >= 8. && y + h <= 472., "inside the window");
    press(&mut rt, Key::Text("4".into()));
    assert_eq!(answers(&hosts[1])[0].text, format!("4. {long}"));
}

/// A second pane beside "build" in its tab, which has the keyboard there.
fn split(ws: &mut Workspace) {
    let view = ws.hosts[1].model.views.get_mut("other").unwrap();
    let tab = &mut view.windows[0];
    let mut pane = tab.layers[0].blocks[0].clone();
    pane.block_id = Some("beside".into());
    tab.layers[0].blocks.push(pane);
    tab.focused_block_id = Some("beside".into());
}

#[test]
fn two_panes_of_one_tab_ask_one_after_the_other_and_each_gets_its_own_answer() {
    let (mut rt, hosts) = asking((1280., 800.));
    wake(&mut rt, |s| {
        split(s);
        asks(s, 1, "beside", "How far?", &["Near"]);
    });
    open(&mut rt);
    let shown = |rt: &Runtime<Workspace>| {
        ["build", "beside"].map(|block| has(rt, &format!("question-card:{block}")))
    };
    let first = shown(&rt);
    press(&mut rt, Key::Tab);
    settle(&mut rt);
    assert_eq!(shown(&rt), first.map(|shown| !shown));
    std::thread::sleep(Duration::from_millis(400));
    press(&mut rt, Key::Text("1".into()));
    let block = if first[0] { "beside" } else { "build" };
    assert_eq!(answers(&hosts[1])[0].block, block);
}

#[test]
fn the_terminal_of_a_question_opens_on_the_pane_that_asked() {
    let (mut rt, hosts) = asking((1280., 800.));
    wake(&mut rt, split);
    open(&mut rt);
    hosts[1].try_iter().count();
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert!(!has(&rt, CARD));
    assert!(
        rt.state.pending_find.is_some(),
        "typing waits until the asking pane has the keyboard"
    );
}

/// The pane `block` of the second host waits on a permission dialog.
fn dialog(ws: &mut Workspace, block: &str) {
    let dialog = StatusRecord {
        kind: Some(BlockedKind::Permission),
        ..record(ProgramState::Blocked)
    };
    let records = [(String::new(), dialog)].into();
    ws.hosts[1].model.activity.insert(block.into(), records);
}

/// The first host's question stands above the second's permission dialog.
#[test]
fn the_shortcut_goes_on_from_the_card_to_a_dialog_and_not_to_the_question_again() {
    let (mut rt, _hosts) = asking((1280., 800.));
    wake(&mut rt, |s| {
        asks(s, 0, "front", "Which way?", &[]);
        dialog(s, "build");
    });
    open(&mut rt);
    assert!(has(&rt, "question-card:front"));
    rt.update(|s, tx| s.toggle_answer_stack(tx));
    settle(&mut rt);
    let front = rt.state.overlay_target().map(|card| card.window);
    assert_eq!(front.as_deref(), Some("build"));
    rt.update(|s, tx| s.close_overlay(tx));
    wake(&mut rt, |s| {
        s.hosts[1].model.activity.remove("build");
    });
    open(&mut rt);
    rt.update(|s, tx| s.toggle_answer_stack(tx));
    assert!(rt.state.overlay.is_none(), "nothing else waits");
}

/// The tab's row shows the question of the other pane, which is the card's to answer.
#[test]
fn in_a_tab_with_both_the_shortcut_goes_on_from_the_card_to_the_pane_of_the_dialog() {
    let (mut rt, _hosts) = asking((1280., 800.));
    wake(&mut rt, |s| {
        split(s);
        asks(s, 0, "front", "Which way?", &[]);
        asks(s, 1, "beside", "How far?", &["Near"]);
        dialog(s, "build");
    });
    open(&mut rt);
    rt.update(|s, tx| s.toggle_answer_stack(tx));
    let mut shown = || {
        wake(&mut rt, |_| {});
        let shown = rt.state.overlay_focused_block().map(|(_, block)| block);
        rt.update(|s, _| s.answer_stack_step(1));
        shown.unwrap()
    };
    assert_eq!([shown(), shown(), shown()], ["build", "front", "build"]);
}

#[test]
fn a_pane_shows_no_question_before_its_other_reports_are_read() {
    let (mut rt, _hosts) = asking((1280., 800.));
    wake(&mut rt, |s| s.hosts[1].model.activity_reading = true);
    open(&mut rt);
    assert!(!has(&rt, CARD));
    rt.update(|s, tx| s.close_overlay(tx));
    wake(&mut rt, |s| {
        s.hosts[1].model.status_read.insert("build".into());
    });
    open(&mut rt);
    assert!(has(&rt, CARD), "although the host still reads other panes");
}

/// With the tabs in the toolbar the sidebar lists sessions, and one says that a tab waits.
/// Its answer waits in the program's own queue, which the card must not take for a loss.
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
    assert!(has(&rt, CARD), "it still asks");
}

#[test]
fn a_press_on_a_session_that_waits_opens_its_question_beside_it() {
    let (mut rt, hosts) = asking((1280., 800.));
    wake(&mut rt, |s| s.settings.vertical_tabs = false);
    click(&mut rt, "session:1:other");
    settle(&mut rt);
    assert!(has(&rt, CARD));
    let middle = |r: [f32; 4]| r[1] + r[3] / 2.;
    let (tip, row) = (rect(&rt, "question-tip"), rect(&rt, "session:1:other"));
    assert!((middle(tip) - middle(row)).abs() <= 0.5, "{tip:?} {row:?}");
    assert!(has(&rt, "question-from"), "the row names no tab");
    std::thread::sleep(Duration::from_millis(400));
    press(&mut rt, Key::Text("1".into()));
    assert_eq!(answers(&hosts[1])[0].text, "1. Left");
}

/// The sidebar's Activity lists panes: two of one tab may ask.
#[test]
fn in_activity_the_row_of_the_pane_that_asks_opens_the_card_beside_itself() {
    let (mut rt, hosts) = asking((1280., 800.));
    wake(&mut rt, |s| s.settings.interface.sidebar_activity = true);
    let (id, epoch) = (rt.state.hosts[1].id, rt.state.hosts[1].model.activity_epoch);
    let row = crate::app::activity_sidebar::pane_key(id, epoch, "build");
    click(&mut rt, &row);
    settle(&mut rt);
    assert!(has(&rt, CARD), "a press on the row opens its question");
    let middle = |r: [f32; 4]| r[1] + r[3] / 2.;
    let (tip, beside) = (rect(&rt, "question-tip"), rect(&rt, &row));
    assert!(
        (middle(tip) - middle(beside)).abs() <= 0.5,
        "{tip:?} {beside:?}"
    );
    std::thread::sleep(Duration::from_millis(400));
    press(&mut rt, Key::Text("1".into()));
    assert_eq!(answers(&hosts[1])[0].text, "1. Left");
    click(&mut rt, &row);
    settle(&mut rt);
    assert!(!has(&rt, CARD), "a second press goes to the pane");
}
