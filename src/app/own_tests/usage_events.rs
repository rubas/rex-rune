//! What the usage log hears about a few things he does, and what it never hears.
use super::question_card_tests::{asking, asks, settle, wake};
use super::*;
use rex_rune::usage_log::{Event, UsageLog};
use std::time::Duration;

fn logged(rt: &mut Runtime<Workspace>) -> flume::Receiver<Event> {
    let (events, heard) = flume::unbounded();
    rt.state.usage_log = UsageLog::to(events);
    heard
}

fn field(event: &Event, key: &str) -> serde_json::Value {
    let found = event.fields.iter().find(|(name, _)| *name == key);
    found.map(|(_, value)| value.clone()).unwrap_or_default()
}

#[test]
fn a_question_says_how_he_left_it_and_nothing_it_asked() {
    let (mut rt, _hosts) = asking((1280., 800.));
    wake(&mut rt, |s| {
        asks(s, 0, "front", "How far?", &["Near", "Far"]);
    });
    let heard = logged(&mut rt);
    rt.update(|s, tx| s.open_answer_stack(tx));
    settle(&mut rt);
    std::thread::sleep(Duration::from_millis(400));
    press(&mut rt, Key::Tab);
    settle(&mut rt);
    std::thread::sleep(Duration::from_millis(400));
    press(&mut rt, Key::Text("2".into()));
    settle(&mut rt);
    std::thread::sleep(Duration::from_millis(400));
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    let events: Vec<Event> = heard.drain().collect();
    let questions = events.iter().filter(|e| e.name == "rex_rune.question");
    let left: Vec<_> = questions
        .map(|e| (field(e, "left"), field(e, "choices"), field(e, "of")))
        .collect();
    let expected = ["skip", "choice", "close"].map(|left| (left.into(), 2.into(), 2.into()));
    assert_eq!(left, expected);
    let all = events.iter().flat_map(|e| &e.fields);
    let all: String = all.map(|(_, value)| value.to_string()).collect();
    for private in ["far", "Near", "way", "Left", "other", "build"] {
        assert!(!all.contains(private), "{private} in {all}");
    }
}

#[test]
fn a_shortcut_a_row_and_the_time_on_a_tab_count_once_each() {
    let (mut rt, _hosts) = asking((1280., 800.));
    let panes = rt.state.waiting_panes(std::time::Instant::now());
    let row = format!("terminal:1:other:{}", panes[0].place.window);
    let heard = logged(&mut rt);
    rt.update(|s, _| s.observe_navigation());
    click(&mut rt, &row);
    settle(&mut rt);
    wake(&mut rt, |s| {
        s.active = 1;
        s.hosts[1].model.selected = Some("other".into());
        let visit = s.current_visit().unwrap();
        s.log_visit(&visit);
        s.log_visit(&visit);
    });
    let mods = Mods {
        ctrl: true,
        shift: true,
        ..Mods::default()
    };
    rt.key(KeyEvent {
        key: Key::Command('j'),
        mods,
    });
    settle(&mut rt);
    let events: Vec<Event> = heard.drain().collect();
    let actions = events.iter().filter(|e| e.name == "rex_rune.action");
    let actions: Vec<_> = actions
        .map(|e| (field(e, "action"), field(e, "how")))
        .collect();
    assert_eq!(
        actions,
        [
            ("row".into(), "pointer".into()),
            ("client.answer_stack.toggle".into(), "key".into())
        ]
    );
    let tabs = events.iter().filter(|e| e.name == "rex_rune.tab");
    assert_eq!(tabs.count(), 1, "the tab that was there before");
}
