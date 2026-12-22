//! The question card in the window: which keys it takes, what leaves for the asking pane, and
//! where it stands. The order of events is `question_card/flow_tests.rs`.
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
    for _ in 0..3 {
        rt.update(|s, tx| {
            crate::app::poll(s, 0., tx);
        });
        for _ in 0..30 {
            rt.frame(1. / 60.);
        }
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
    let mut rt = runtime_at(ws, size);
    wake(&mut rt, |_| {});
    (rt, hosts)
}

fn open(rt: &mut Runtime<Workspace>) {
    rt.update(|s, tx| s.open_answer_stack(tx));
    settle(rt);
    // The card takes no answer in its first moment, so a key already on its way answers nothing.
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
