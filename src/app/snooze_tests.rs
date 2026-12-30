//! A snooze changes the list, leaving the tab and its unread result alone.
use super::*;
use crate::app::snooze::When;
use crate::app::tests::pane_verb_tests::rect;
use std::time::SystemTime;

#[test]
fn snoozed_stays_at_the_foot_with_a_direct_wake_action() {
    for height in [900., 480.] {
        let (mut ws, rx, _) = by_state();
        let window = window_id("other", 1);
        let tab = ws.tab_target(1, "other", &window).unwrap();
        ws.snooze_tab(&tab, When::Activity);
        let mut rt = runtime_at(ws, (640., height));
        settle(&mut rt);
        let active = rt.state.row_on_screen();
        let check = |rt: &Runtime<Workspace>| {
            let bottom = |key| {
                let [_, y, _, h] = rect(rt, key);
                y + h
            };
            assert_eq!(bottom("terminal-section:snoozed"), bottom("sidebar-body"));
            let name = rect(rt, &format!("terminal-name:1:{window}"));
            let time = rect(rt, &format!("wake-time:1:{window}"));
            let button = rect(rt, &format!("wake:1:{window}"));
            assert_eq!(time[0], name[0]);
            assert!(name[1] + name[3] <= time[1]);
            assert!(time[0] + time[2] <= button[0]);
        };
        check(&rt);
        scroll_list(&mut rt, -10000.);
        check(&rt);
        click(&mut rt, &format!("wake:1:{window}"));
        assert!(rt.state.snooze(1, &window).is_none());
        assert_eq!(rt.state.row_on_screen(), active);
        assert!(rx.iter().all(|r| requests(r).is_empty()));
    }
}

#[test]
fn many_snoozes_scroll_instead_of_covering_ready_or_unpinning_questions() {
    let (mut ws, _, _) = by_state();
    for session in ["s", "other", "third"] {
        for i in [0, 1] {
            let target = ws.tab_target(1, session, &window_id(session, i)).unwrap();
            ws.snooze_tab(&target, When::Activity);
        }
    }
    let mut rt = runtime_at(ws, (640., 480.));
    settle(&mut rt);
    let waiting = rect(&rt, "terminal-section:needs-you");
    let top = rect(&rt, "terminal-section:snoozed")[1];
    assert!(top > rect(&rt, "terminal-section:idle")[1]);
    scroll_list(&mut rt, -10000.);
    assert_eq!(waiting, rect(&rt, "terminal-section:needs-you"));
    let [_, y, _, h] = rect(&rt, "terminal-section:snoozed");
    let [_, sy, _, sh] = rect(&rt, "sidebar-body");
    assert!(y < top && y + h <= sy + sh);
}

#[test]
fn the_clock_goes_straight_to_the_times_for_the_hovered_tab() {
    let (mut ws, rx, _) = by_state();
    ws.settings.ui_scale = 1.5;
    unread(&mut ws, 1);
    let window = window_id("other", 1);
    let mut rt = runtime_at(ws, (1536., 1350.));
    settle(&mut rt);
    let active = rt.state.row_on_screen();
    let row = format!("terminal-name:1:{window}");
    let clock = format!("snooze:1:{window}");
    let before = rect(&rt, &row);
    assert!(!has(&rt, &clock));
    rt.pointer_move(before[0] + 5., before[1] + 6.);
    settle(&mut rt);
    assert_eq!(before, rect(&rt, &row));
    let [x, y, w, h] = rect(&rt, &clock);
    click(&mut rt, &clock);
    let first = rect(&rt, "entry:7");
    settle(&mut rt);
    assert_eq!(first, rect(&rt, "entry:7"));
    let panel = rt.state.panel.as_ref().unwrap();
    assert!(matches!(panel.kind, PanelKind::Snooze));
    assert_eq!(panel.anchor, Some(((x + w / 2.) / 1.5, (y + h / 2.) / 1.5)));
    let tab = panel.tab.as_ref().unwrap();
    assert_eq!((tab.host, &tab.window), (1, &window));
    let entries = rt.state.entries();
    for (entry, (label, when)) in entries[1..=5].iter().zip([
        ("For 1 hour", When::Hours(1)),
        ("For 2 hours", When::Hours(2)),
        ("For 4 hours", When::Hours(4)),
        ("For 8 hours", When::Hours(8)),
        ("Tomorrow 09:00", When::Tomorrow),
    ]) {
        assert_eq!(entry.label, label);
        assert!(
            matches!(&entry.action, Intent::Window(t, TabAction::Snooze(w)) if t == tab && *w == when)
        );
    }
    let start = SystemTime::now();
    click(&mut rt, "entry:3");
    let until = rt.state.snooze(1, &window).unwrap().until.unwrap();
    let delay = Duration::from_hours(4);
    assert!((start + delay..=SystemTime::now() + delay).contains(&until));
    assert!(rt.state.snooze(0, &window).is_none());
    assert_eq!(rt.state.row_on_screen(), active);
    assert!(rx.iter().all(|r| requests(r).is_empty()));
}

fn choose(rt: &mut Runtime<Workspace>, label: &str) {
    let index = rt
        .state
        .entries()
        .iter()
        .position(|e| e.enabled && e.label == label)
        .unwrap_or_else(|| panic!("no enabled {label}"));
    rt.update(|s, _| s.select_row(index));
    press(rt, Key::Enter);
    settle(rt);
}

#[test]
fn the_tab_menu_shows_every_quick_time_in_place_even_near_the_bottom() {
    let (mut ws, _, _) = by_state();
    ws.tab_menu(0, "s", &window_id("s", 1), (500., 465.));
    let mut rt = runtime_at(ws, (640., 480.));
    let first = rect(&rt, "entry:1h");
    settle(&mut rt);
    assert_eq!(first, rect(&rt, "entry:1h"));
    let entries = rt.state.entries();
    assert_eq!(
        entries.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(),
        [
            "Rename…",
            "1h",
            "2h",
            "4h",
            "8h",
            "Tomorrow 09:00",
            "Pin tab",
            "Close…"
        ]
    );
    let mut right = first[0];
    for h in [1, 2, 4, 8] {
        let [x, y, w, _] = rect(&rt, &format!("entry:{h}h"));
        assert!(x >= right && y == first[1] && x + w <= 640.);
        right = x + w;
    }
    let [x, y, w, h] = rect(&rt, "entry:Tomorrow 09:00");
    assert_eq!((x, x + w), (first[0], right));
    assert!(y >= first[1] + first[3] && y + h <= rect(&rt, "entry:Close…")[1]);
    click(&mut rt, "entry:1h");
    assert!(rt.state.panel.is_none());
    let header = "terminal-section-header:snoozed";
    let first = rect(&rt, header);
    settle(&mut rt);
    assert_eq!(first, rect(&rt, header));
    assert!(
        rt.state
            .snooze(0, &window_id("s", 1))
            .unwrap()
            .until
            .is_some()
    );
}

#[test]
fn arrows_choose_a_time_and_a_disappearing_choice_never_becomes_close() {
    let (mut ws, rx, _) = by_state();
    let window = window_id("s", 1);
    ws.tab_menu(0, "s", &window, (100., 260.));
    let mut rt = runtime_at(ws, (640., 480.));
    settle(&mut rt);
    for key in [Key::Down, Key::Right, Key::Right, Key::Left] {
        press(&mut rt, key);
    }
    let start = SystemTime::now();
    press(&mut rt, Key::Enter);
    let until = rt.state.snooze(0, &window).unwrap().until.unwrap();
    let delay = Duration::from_hours(2);
    assert!((start + delay..=SystemTime::now() + delay).contains(&until));

    rt.update(|s, _| {
        let tab = s.tab_target(0, "s", &window).unwrap();
        s.unsnooze_tab(&tab);
        s.tab_menu(0, "s", &window, (100., 260.));
    });
    settle(&mut rt);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Right);
    assert_eq!(rt.state.panel.as_ref().unwrap().selected, 2);
    rt.update(|s, _| {
        record(
            s,
            0,
            "s-1-0",
            (ProgramState::Working, "Compiling"),
            Instant::now(),
            1,
        );
        s.restore_row_selection();
    });
    let entries = rt.state.entries();
    assert_eq!(entries[2].label, "Move to Watching");
    assert!(entries[4].danger);
    assert_eq!(rt.state.highlighted_row(&entries), None);
    press(&mut rt, Key::Enter);
    assert!(
        rt.state
            .panel
            .as_ref()
            .is_none_or(|p| matches!(p.kind, PanelKind::Window))
    );
    assert!(rt.state.snooze(0, &window).is_none());
    assert!(rx.iter().all(|r| requests(r).is_empty()));
}

#[test]
fn snooze_moves_only_the_chosen_tab_out_of_ready_and_finds_it_again() {
    let (mut ws, rx, _) = by_state();
    let window = window_id("other", 1);
    ws.unseen_done.insert((ws.hosts[1].id, window.clone()));
    let row = format!("terminal:1:other:{window}");
    let mut rt = runtime_at(ws, (1024., 900.));
    settle(&mut rt);
    let before = rt.state.row_on_screen();
    let [x, y, _, _] = rect(&rt, &format!("terminal-name:1:{window}"));
    rt.pointer_move(x + 5., y + 6.);
    settle(&mut rt);
    click(&mut rt, &format!("snooze:1:{window}"));
    choose(&mut rt, "Until new activity");
    assert_eq!(
        element_text(&rt, &format!("wake-time:1:{window}")),
        ["On new activity"]
    );
    let header = "terminal-section-header:snoozed";
    assert_eq!(element_text(&rt, header), ["Snoozed"]);
    click(&mut rt, header);
    settle(&mut rt);
    assert_eq!(element_text(&rt, header), ["Snoozed", "1"]);
    assert!(!has(&rt, &row));
    assert!(has(&rt, &format!("terminal:0:other:{window}")));
    assert!(rt.state.unseen_on(1, &window));
    assert_eq!(rt.state.row_on_screen(), before);
    assert!(
        rt.state
            .terminal_entries("Build")
            .iter()
            .any(|e| e.group == "Snoozed")
    );
    click(&mut rt, "terminal-section-header:snoozed");
    let wake = format!("wake:1:{window}");
    let first = rect(&rt, &wake);
    settle(&mut rt);
    assert_eq!(first, rect(&rt, &wake));
    secondary_click(&mut rt, &row);
    assert_eq!(
        rt.state
            .entries()
            .iter()
            .map(|e| e.label.as_str())
            .collect::<Vec<_>>(),
        ["Rename…", "Wake now", "Pin tab", "Close…"]
    );
    click(&mut rt, "entry:Wake now");
    settle(&mut rt);
    assert!(has(&rt, &row));
    assert!(!has(&rt, "terminal-section:snoozed"));
    assert!(rt.state.unseen_on(1, &window));
    assert!(rx.iter().all(|r| requests(r).is_empty()));
}

#[test]
fn commands_snoozes_the_active_tab_without_losing_it_or_typing_into_it() {
    let (mut ws, rx, _) = by_state();
    ws.terminal_list.snoozed_open = false;
    let (sender, sent) = flume::unbounded();
    super::super::pane_verb_tests::framed_terminal(&mut ws, "s-0-0", &sender, b"$ ");
    let tab = ws.active_tab().unwrap();
    ws.picker(false);
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    choose(&mut rt, "Snooze tab…");
    assert_eq!(rt.state.panel.as_ref().unwrap().tab.as_ref(), Some(&tab));
    choose(&mut rt, "For 1 day");
    assert!(rt.state.snooze(tab.host, &tab.window).is_some());
    assert_eq!(rt.state.active_tab(), Some(tab.clone()));
    assert!(has(&rt, &format!("terminal:0:s:{}", tab.window)));
    assert!(has(&rt, "terminal-section-header:snoozed"));
    assert!(!rt.state.terminal_list.snoozed_open);
    assert!(
        !rt.state
            .numbered_rows(Instant::now())
            .iter()
            .any(|r| { r.host == rt.state.hosts[0].id && r.window == tab.window })
    );
    rt.update(|s, _| s.picker(false));
    settle(&mut rt);
    choose(&mut rt, "Wake now");
    assert!(rt.state.settings.snoozed_tabs.is_empty());
    assert!(sent_keys(&sent).is_empty());
    assert!(!rx.iter().any(|r| r.try_iter().any(|c| matches!(
        c,
        HostCommand::Navigate { .. } | HostCommand::Request { .. }
    ))));
}

#[test]
fn expiring_a_snooze_in_the_finder_keeps_the_same_selected_tab() {
    let (mut ws, _, _) = by_state();
    let target = ws.tab_target(0, "s", &window_id("s", 1)).unwrap();
    ws.snooze_tab(&target, When::Hours(1));
    ws.find_terminals();
    let pick = ws
        .entries()
        .iter()
        .position(|e| e.group == "Snoozed")
        .unwrap();
    ws.select_row(pick);
    let id = ws.entries()[pick].id.clone();
    assert!(
        ws.expire_snoozes(ws.settings.snoozed_tabs[0].until.unwrap())
            .0
    );
    let after = ws.panel.as_ref().unwrap().selected;
    assert_ne!(after, pick);
    assert_eq!(ws.entries()[after].id, id);
    assert_eq!(ws.entries()[after].group, "Idle");
}

#[test]
fn the_earliest_deadline_wakes_without_a_host_event_even_after_relaunch() {
    let (mut ws, _, _) = by_state();
    let before = SystemTime::now();
    for (session, when) in [
        ("s", When::Hours(24)),
        ("other", When::Hours(1)),
        ("third", When::Activity),
    ] {
        let t = ws.tab_target(1, session, &window_id(session, 1)).unwrap();
        ws.snooze_tab(&t, when);
    }
    let mut again = relaunch(&ws);
    let end = |session| {
        again
            .snooze(1, &window_id(session, 1))
            .unwrap()
            .until
            .unwrap()
    };
    let (hour, day) = (end("other"), end("s"));
    assert!(hour >= before + Duration::from_hours(1));
    assert!(day >= before + Duration::from_hours(24));
    assert_eq!(
        again.expire_snoozes(hour - Duration::from_secs(1)),
        (false, Some(Duration::from_secs(1)))
    );
    assert_eq!(
        again.expire_snoozes(hour),
        (true, Some(day.duration_since(hour).unwrap()))
    );
    assert!(again.snooze(1, &window_id("other", 1)).is_none());
    assert_eq!(
        again.expire_snoozes(day + Duration::from_secs(1)),
        (true, None)
    );
    assert_eq!(
        again.expire_snoozes(day + Duration::from_secs(1)),
        (false, None)
    );
    let saved = Settings::load(&ws.settings_path).unwrap().snoozed_tabs;
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].tab.window, window_id("third", 1));
}

#[test]
fn quiet_reconnects_keep_the_snooze_and_an_ordinary_run_only_wakes_activity_snoozes() {
    for when in [When::Activity, When::Hours(168)] {
        let (mut ws, _, _) = by_state();
        let window = window_id("other", 1);
        let t = ws.tab_target(1, "other", &window).unwrap();
        ws.snooze_tab(&t, when);
        ws.hosts[1].model.activity_epoch += 1;
        report(&mut ws, 1, "other-1-0", title("The same work"));
        assert!(ws.snooze(1, &window).is_some(), "a read-back is not news");
        report(&mut ws, 1, "other-1-0", status(ProgramState::Working, None));
        assert_eq!(ws.snooze(1, &window).is_none(), when == When::Activity);
        report(&mut ws, 1, "other-1-0", status(ProgramState::Blocked, None));
        assert!(ws.snooze(1, &window).is_none());
        assert_eq!(
            find(&ws.terminals(1, Instant::now()), "other", 1).section,
            Section::NeedsYou
        );
        assert!(relaunch(&ws).settings.snoozed_tabs.is_empty());
    }
}

#[test]
fn a_whole_turn_between_frames_wakes_a_snooze_but_a_repeated_result_does_not() {
    for when in [When::Activity, When::Hours(24)] {
        for draw_after_start in [false, true] {
            let (mut ws, _, _) = by_state();
            let tab = ws.tab_target(1, "s", &window_id("s", 1)).unwrap();
            ws.snooze_tab(&tab, when);
            let done = || status(ProgramState::Done, None);
            report(&mut ws, 1, "s-1-0", done());
            assert!(ws.snooze(1, &tab.window).is_some());
            ws.hosts[1].model.apply_block_event(
                "s",
                "s-1-0".into(),
                status(ProgramState::Working, None),
            );
            if draw_after_start {
                ws.track_activity(1);
            }
            report(&mut ws, 1, "s-1-0", done());
            assert_eq!(
                ws.snooze(1, &tab.window).is_none(),
                when == When::Activity,
                "{when:?}, drew between reports: {draw_after_start}"
            );
            if when == When::Activity {
                ws.snooze_tab(&tab, when);
                ws.track_activity(1);
                assert!(ws.snooze(1, &tab.window).is_some(), "one turn woke twice");
            }
        }
    }
}

#[test]
fn a_progress_bar_between_snapshots_wakes_a_tab_only_once() {
    let (mut ws, _rx, _) = by_state();
    let tab = ws.tab_target(1, "s", &window_id("s", 1)).unwrap();
    let shared = ws.hosts[1].connection.model.clone();
    *shared.lock().unwrap() = ws.hosts[1].model.clone();
    ws.snooze_tab(&tab, When::Activity);
    {
        let mut m = shared.lock().unwrap();
        for p in [Some(TerminalProgress::Set(Some(5))), None] {
            m.apply_block_event("s", "s-1-0".into(), BlockEvent::Progress(p));
        }
    }
    ws.sync(1, &mut rune::Tx::default());
    assert!(ws.snooze(1, &tab.window).is_none());
    ws.snooze_tab(&tab, When::Activity);
    ws.sync(1, &mut rune::Tx::default());
    assert!(ws.snooze(1, &tab.window).is_some());
}

#[test]
fn a_bell_and_a_failed_progress_bar_wake_only_their_tabs() {
    let (mut ws, _, _) = by_state();
    for (h, session) in [(0, "s"), (1, "s"), (1, "other")] {
        let tab = ws.tab_target(h, session, &window_id(session, 1)).unwrap();
        ws.snooze_tab(&tab, When::Hours(168));
    }
    ws.ring_bells(1, vec![("s".into(), "s-1-0".into())]);
    ws.hosts[1]
        .model
        .progress
        .insert("other-1-0".into(), TerminalProgress::Error(None));
    ws.track_activity(1);
    let rows = ws.terminals(1, Instant::now());
    for session in ["s", "other"] {
        assert_eq!(find(&rows, session, 1).section, Section::NeedsYou);
        assert!(ws.snooze(1, &window_id(session, 1)).is_none());
    }
    assert!(ws.snooze(0, &window_id("s", 1)).is_some());
    assert_eq!(relaunch(&ws).settings.snoozed_tabs.len(), 1);
}

#[test]
fn helpers_follow_the_snoozed_parent_and_have_no_timer_of_their_own() {
    let (mut ws, _) = drawn_terminals();
    report(&mut ws, 1, "s-1-0", fact("opener", "other-1-0", 7));
    let parent = ws.tab_target(1, "other", &window_id("other", 1)).unwrap();
    let child = ws.tab_target(1, "s", &window_id("s", 1)).unwrap();
    assert_eq!(ws.snooze_option(&child).2, Some("Snooze the parent tab"));
    ws.snooze_tab(&parent, When::Activity);
    let sections = ws.terminals_by_state(Instant::now());
    let (_, rows) = sections
        .iter()
        .find(|(section, _)| *section == Section::Snoozed)
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].terminal.window, parent.window);
    assert_eq!(rows[1].terminal.window, child.window);
    assert!(rows[1].terminal.wake.is_none());
    ws.set_sidebar_mode(rex_rune::settings::interface::SidebarMode::Focus);
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    let row = format!("focus-row:live:1:s:{}", child.window);
    assert!(has(&rt, &row));
    assert!(!has(&rt, &format!("wake:1:{}", child.window)));
    click(&mut rt, "focus-section-heading:snoozed");
    settle(&mut rt);
    assert!(!has(&rt, &row), "Focus kept the helper in Ready");
    click(&mut rt, "focus-section-heading:snoozed");
    settle(&mut rt);
    assert!(rt.state.terminal_list.snoozed_open);
    assert!(has(&rt, &row));
}

#[test]
fn a_helpers_new_question_wakes_the_family_and_brings_it_up() {
    let (mut ws, _) = drawn_terminals();
    report(&mut ws, 1, "s-1-0", fact("opener", "other-1-0", 7));
    let parent = ws.tab_target(1, "other", &window_id("other", 1)).unwrap();
    ws.snooze_tab(&parent, When::Hours(24));
    assert!(ws.snooze(1, &parent.window).is_some());
    report(
        &mut ws,
        1,
        "s-1-0",
        status(ProgramState::Blocked, Some(BlockedKind::Question)),
    );
    assert!(ws.snooze(1, &parent.window).is_none());
    let sections = ws.terminals_by_state(Instant::now());
    let (_, asking) = sections
        .iter()
        .find(|(section, _)| *section == Section::NeedsYou)
        .unwrap();
    assert!(asking.iter().any(|t| t.terminal.window == parent.window));
    // An unanswered question shouldn't let a timer appear to take, only to
    // disappear again on the next host update.
    assert_eq!(ws.snooze_option(&parent).2, Some("A helper needs you"));
    ws.snooze_tab(&parent, When::Hours(24));
    assert!(ws.snooze(1, &parent.window).is_none());
    report(&mut ws, 1, "s-1-0", status(ProgramState::Done, None));
    assert!(ws.snooze_option(&parent).2.is_none());
}

#[test]
fn a_muted_or_hidden_run_in_ready_can_be_snoozed_without_alerting() {
    for mute in [true, false] {
        let (mut ws, _, _) = by_state();
        let target = ws.tab_target(0, "third", &window_id("third", 1)).unwrap();
        assert!(ws.snooze_option(&target).2.is_some());
        if mute {
            ws.set_tab_muted(&target, true);
        } else {
            ws.settings.notifications.show_in_tabs = false;
        }
        assert!(ws.snooze_option(&target).2.is_none());
        ws.snooze_tab(&target, When::Hours(24));
        report(&mut ws, 0, "third-1-0", status(ProgramState::Error, None));
        assert!(ws.snooze(0, &target.window).is_some());
        ws.unsnooze_tab(&target);
        assert_eq!(ws.tab_muted(0, &target.window), mute);
    }
}

#[test]
fn an_alert_the_person_did_not_put_off_always_wins() {
    for at in 0..3 {
        for state in [ProgramState::Blocked, ProgramState::Error] {
            // A question that was there can be put off (`a_question_can_be_put_off`).
            if state == ProgramState::Blocked && at < 2 {
                continue;
            }
            let (mut ws, _, _) = by_state();
            let w = window_id("s", 1);
            let target = ws.tab_target(0, "s", &w).unwrap();
            let mut tx = rune::Tx::default();
            for step in 0..3 {
                if at == step {
                    report(&mut ws, 0, "s-1-0", status(state, None));
                }
                match step {
                    0 => ws.open_snooze_menu(target.clone(), &mut tx),
                    1 => ws.perform(
                        Intent::Window(target.clone(), TabAction::Snooze(When::Hours(24))),
                        &mut tx,
                    ),
                    _ => {}
                }
            }
            assert!(ws.snooze(0, &w).is_none());
            assert_eq!(
                ws.snooze_option(&target).2.is_some(),
                state == ProgramState::Error
            );
            assert_eq!(
                find(&ws.terminals(0, Instant::now()), "s", 1).section,
                Section::NeedsYou
            );
        }
    }
}

/// A question that waits on something else leaves Needs you until its time comes or the agent
/// asks something new. The same one read again after a new connection doesn't bring it back.
#[test]
fn a_question_can_be_put_off() {
    let asks = |ws: &mut Workspace, at: &str| {
        let BlockEvent::StatusChanged { mut record, .. } =
            status(ProgramState::Blocked, Some(BlockedKind::Question))
        else {
            unreachable!()
        };
        record.stamp = Some(at.into());
        let id = "rubas.mark".to_owned();
        report(ws, 0, "s-1-0", BlockEvent::StatusChanged { id, record });
    };
    let now = |ws: &Workspace| find(&ws.terminals(0, Instant::now()), "s", 1).clone();
    let (mut ws, _, _) = by_state();
    let target = ws.tab_target(0, "s", &window_id("s", 1)).unwrap();
    // Its subagents work on meanwhile.
    report(&mut ws, 0, "s-1-0", status(ProgramState::Working, None));
    asks(&mut ws, "10:00");
    let open = now(&ws);
    assert!(open.waiting() && open.show_snooze_clock());
    assert_eq!(ws.snooze_option(&target).2, None);
    ws.snooze_tab(&target, When::Hours(4));
    asks(&mut ws, "10:00");
    let put_off = now(&ws);
    assert_eq!(put_off.section, Section::Snoozed);
    assert!(!put_off.waiting(), "nor does Answer Stack show it");
    asks(&mut ws, "10:20");
    assert_eq!(now(&ws).section, Section::NeedsYou, "a new question");

    ws.snooze_tab(&target, When::Hours(4));
    let until = ws.settings.snoozed_tabs[0].until.unwrap();
    assert!(ws.expire_snoozes(until).0);
    assert_eq!(now(&ws).section, Section::NeedsYou, "its time came");
}
