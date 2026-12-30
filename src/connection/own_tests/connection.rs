//! Our tests beside those of `tests.rs`.
#[path = "blocks.rs"]
pub(super) mod blocks_tests;
use super::*;

#[test]
fn a_hooks_facts_hold_while_their_program_runs_and_say_nothing_of_its_state() {
    use activity::{Facts, statuses};
    let mut model = HostModel::default();
    let report = |model: &mut HostModel, id: &str, record: Value| {
        let (block, event) = activity::parse_block_event(&json!({"block_id":"b",
            "creator_name":activity::TERMINAL,"name":"program_status_changed",
            "payload":{"id":id,"record":record}}))
        .unwrap();
        model.apply_block_event("s", block, event);
    };
    report(&mut model, "", json!({"state":"working"}));
    for (name, value, pid) in [
        ("model", "opus", 7),
        ("repo", "atlas", 7),
        ("github", "team/atlas main =", 7),
        ("opener", "block:a", 8),
        ("voice", "1", 7),
        ("phone", "1", 7),
    ] {
        report(
            &mut model,
            &format!("rex-rune/{name}"),
            json!({"state":"idle","title":value,"owner":{"pid":pid,"name":"claude"}}),
        );
    }
    let all = Facts {
        model: Some("opus".into()),
        repo: Some("atlas".into()),
        github: Some("team/atlas main =".into()),
        opener: Some("block:a".into()),
        title: None,
        voice: true,
        phone: true,
        rest: None,
    };
    assert_eq!(
        model.facts("b"),
        all,
        "no foreground known yet: every fact holds"
    );
    let states: Vec<_> = statuses(&model.activity["b"]).map(|r| r.state).collect();
    assert_eq!(
        states,
        [activity::ProgramState::Working],
        "facts are no status"
    );
    let process = |pids: Vec<u64>| activity::BlockEvent::Process {
        name: Some("claude".into()),
        executable: None,
        script: None,
        pids,
        place: Default::default(),
    };
    // A fact holds while its program is in front, or under the one in front.
    model.apply_block_event("s", "b".into(), process(vec![9, 8, 7]));
    assert_eq!(model.facts("b"), all);
    model.apply_block_event("s", "b".into(), process(vec![7]));
    assert_eq!(
        model.facts("b"),
        Facts {
            opener: None,
            ..all.clone()
        }
    );
    model.apply_block_event("s", "b".into(), process(vec![9]));
    assert_eq!(model.facts("b"), Facts::default(), "its program ended");
}

#[test]
fn an_agent_whose_turn_is_over_no_longer_counts_as_working() {
    use activity::{Left, ProgramState::*, Rest};
    let rest = |finished, left| Some(Rest { finished, left });
    for (says, expected) in [
        ("finished", rest(true, None)),
        ("finished working", rest(true, Some(Left::Working))),
        ("finished watching", rest(true, Some(Left::Watching))),
        ("watching", rest(false, Some(Left::Watching))),
        ("a later word", rest(false, None)),
    ] {
        let mut model = HostModel::default();
        let mut report = |id: &str, state, owner| {
            let record = StatusRecord {
                state,
                owner: Some(owner),
                title: (id == "rex-rune/rest").then(|| says.into()),
                ..Default::default()
            };
            let id = id.into();
            let event = activity::BlockEvent::StatusChanged { id, record };
            model.apply_block_event("s", "b".into(), event);
        };
        report("", Working, 7);
        report("b1", Working, 7);
        report("rex-rune/rest", Idle, 7);
        assert_eq!(model.facts("b").rest, expected, "{says}");
        assert_eq!(activity::statuses(&model.activity["b"]).count(), 0);
        // A question of its own counts, and so does the work of another program.
        model
            .activity
            .get_mut("b")
            .unwrap()
            .get_mut("b1")
            .unwrap()
            .state = Blocked;
        assert_eq!(activity::statuses(&model.activity["b"]).count(), 1);
        model
            .activity
            .get_mut("b")
            .unwrap()
            .get_mut("")
            .unwrap()
            .owner = Some(8);
        assert_eq!(activity::statuses(&model.activity["b"]).count(), 2);
    }
}

#[test]
fn a_first_process_read_keeps_the_progress_of_a_program_still_running() {
    use activity::TerminalProgress::Set;
    let shared = Shared {
        wake: title_wake::HostWake::new(flume::unbounded().0),
        model: Default::default(),
        dial: transport::DialContext::direct(),
    };
    let mut state = ControlState::default();
    let mut read = |block: &str, seq, pid, name: &str| {
        let value = json!({"foreground":{"pid":pid,"name":name},"child":{"pid":1,"name":"zsh"}});
        let reply = Some(rexrs::Reply { seq, value });
        batch::record(&shared, &mut state, "s", block, "process", reply);
    };
    let progress = |block: &str| shared.model.lock().unwrap().progress.get(block).copied();
    let report = |block: &str| {
        let report = activity::BlockEvent::Progress(Some(Set(Some(42))));
        shared.update_if(|m| m.apply_block_event("s", block.into(), report));
    };
    // The client learns which program runs only after it reported progress.
    report("b");
    read("b", 2, 7, "cargo");
    assert_eq!(progress("b"), Some(Set(Some(42))), "the program still runs");
    // Known from then on: another program in its place takes the report with it.
    read("b", 3, 8, "vim");
    assert_eq!(progress("b"), None, "another program took its place");
    // The shell back in the foreground: the program that reported ended.
    report("c");
    read("c", 4, 1, "zsh");
    assert_eq!(progress("c"), None, "the program ended");
}

#[test]
fn the_shell_in_the_foreground_is_the_terminals_child_or_below_login() {
    use activity::shell_in_foreground as shell;
    let zsh = json!({"pid":3,"name":"zsh"});
    let vim = json!({"pid":7,"name":"vim"});
    assert!(shell(&json!({"child":zsh,"foreground":zsh})));
    assert!(!shell(
        &json!({"child":zsh,"foreground":vim,"ancestors":[zsh]})
    ));
    assert!(!shell(&json!({"child":zsh})));
    assert!(!shell(
        &json!({"child":{"name":"zsh"},"foreground":{"name":"zsh"}})
    ));
    // macOS: login wraps the shell.
    let login = json!({"pid":2,"name":"login"});
    assert!(shell(
        &json!({"child":login,"foreground":zsh,"ancestors":[login]})
    ));
    assert!(!shell(
        &json!({"child":login,"foreground":vim,"ancestors":[zsh,login]})
    ));
}

#[test]
fn a_transferred_windows_blocks_keep_their_name_reads() {
    let view = |id: &str, blocks: &[&str]| {
        let blocks: Vec<_> = blocks.iter().map(|block| (*block, None)).collect();
        (id.to_owned(), terminal_view(id, 1, &blocks))
    };
    let shared = test_shared(HostModel {
        views: [
            view(SESSION, &["block:moved", "block:closed"]),
            view(OTHER, &["block:moved"]),
        ]
        .into(),
        ..Default::default()
    });
    let mut state = ControlState::default();
    for block in ["block:moved", "block:closed"] {
        assert!(state.ask_name(block, "title"));
    }
    let mut sweep = status_sweep::Reader::default();
    let empty = terminal_view(SESSION, 2, &[]);
    replace_view(&shared, &mut state, &mut sweep, SESSION, empty);
    assert!(!state.ask_name("block:moved", "title"), "asked for already");
    assert!(state.ask_name("block:closed", "title"), "forgotten");
}
