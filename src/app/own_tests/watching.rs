//! What works or waits folds away, and what holds something for the person stays in sight.
use super::*;
use crate::app::tests::pane_verb_tests::{Camera, studio};
use rex_rune::settings::interface::SidebarMode;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The agent in `block` reports `state`, and what it says of a turn that is over.
fn agent(ws: &mut Workspace, h: usize, block: &str, state: ProgramState, rest: Option<&str>) {
    ws.hosts[h].model.foreground.insert(block.into(), vec![7]);
    report(ws, h, block, fact("model", "opus", 7));
    let rest = match rest {
        Some(rest) => left(rest),
        None => BlockEvent::StatusRemoved {
            ids: vec![format!("{}/rest", activity::FACTS)],
        },
    };
    report(ws, h, block, rest);
    report(ws, h, block, status_from(state, 7));
}

/// What the agent says of its last turn, stamped by the server as each report is.
fn left(rest: &str) -> BlockEvent {
    static STAMP: AtomicUsize = AtomicUsize::new(0);
    let BlockEvent::StatusChanged { id, mut record } = fact("rest", rest, 7) else {
        unreachable!()
    };
    record.stamp = Some(STAMP.fetch_add(1, Ordering::Relaxed).to_string());
    BlockEvent::StatusChanged { id, record }
}

fn status_from(state: ProgramState, owner: u64) -> BlockEvent {
    let BlockEvent::StatusChanged { id, mut record } = status(state, None) else {
        unreachable!()
    };
    record.owner = Some(owner);
    BlockEvent::StatusChanged { id, record }
}

fn look_at(ws: &mut Workspace, session: &str, i: usize) {
    let m = &mut ws.hosts[0].model;
    m.selected = Some(session.into());
    m.local_tabs.clear();
    m.views.get_mut(session).unwrap().active_window_id = Some(window_id(session, i));
    ws.track_activity(0);
}

fn section_now(ws: &Workspace, session: &str, i: usize) -> Section {
    find(&ws.terminals(0, Instant::now() + RUNNING_HOLD), session, i).section
}

/// Agents work, ask, finish and get woken in any order, seen and unseen. A question and an
/// unread result are always in sight, with every section as it starts. Nothing else is
/// listed as ready while something still runs.
#[test]
fn nothing_that_needs_the_person_hides_in_a_folded_section() {
    let tabs: Vec<_> = SESSIONS.iter().flat_map(|s| [(*s, 0), (*s, 1)]).collect();
    let mut rng = Rng(0x7a3c_19d5_e204_6b8f);
    let mut met = [0usize; 5];
    for run in 0..200 {
        let (mut ws, _rx) = fixture();
        ws.set_tab_position(TabPosition::ByState);
        // What each agent does: works or asks, or what it left after its last turn.
        #[derive(Clone, Copy, PartialEq)]
        enum Does {
            Works,
            Asks,
            Left(Option<activity::Left>),
        }
        let mut does = vec![Does::Left(None); tabs.len()];
        let mut unread = vec![false; tabs.len()];
        let mut front = 0;
        // The front tab stays in Ready when its result was read by coming here.
        let mut read_here = false;
        let mut log = Vec::new();
        look_at(&mut ws, tabs[0].0, tabs[0].1);
        for step in 0..60 {
            let at = rng.below(tabs.len());
            let (session, i) = tabs[at];
            let block = format!("{session}-{i}-0");
            let event = rng.below(8);
            log.push((event, at));
            match event {
                // A message wakes it, or the person writes to it.
                0 | 1 => {
                    agent(&mut ws, 0, &block, ProgramState::Working, None);
                    does[at] = Does::Works;
                }
                2 => {
                    agent(&mut ws, 0, &block, ProgramState::Blocked, None);
                    does[at] = Does::Asks;
                }
                // Its turn ends, also one of which this client saw nothing else.
                3 | 4 if does[at] != Does::Asks => {
                    let (rest, left, news) = [
                        ("finished", None, true),
                        ("finished watching", Some(activity::Left::Watching), true),
                        ("finished working", Some(activity::Left::Working), true),
                        ("watching", Some(activity::Left::Watching), false),
                    ][rng.below(4)];
                    // The agent itself goes on reporting that it works.
                    agent(&mut ws, 0, &block, ProgramState::Working, Some(rest));
                    does[at] = Does::Left(left);
                    unread[at] = at != front && (news || unread[at]);
                }
                5 if does[at] == Does::Works => {
                    agent(&mut ws, 0, &block, ProgramState::Done, None);
                    does[at] = Does::Left(None);
                    unread[at] = at != front;
                }
                6 | 7 => {
                    look_at(&mut ws, session, i);
                    read_here &= at == front;
                    read_here |= unread[at] && matches!(does[at], Does::Left(_));
                    front = at;
                    unread[at] = false;
                }
                _ => {}
            }
            let shown = ws.shown_rows(Instant::now() + RUNNING_HOLD);
            for (n, &(session, i)) in tabs.iter().enumerate() {
                let expected = match does[n] {
                    Does::Asks => Section::NeedsYou,
                    Does::Works => Section::Running,
                    Does::Left(None) => Section::Ready,
                    Does::Left(_) if unread[n] || n == front && read_here => Section::Ready,
                    Does::Left(Some(activity::Left::Working)) => Section::Running,
                    Does::Left(Some(activity::Left::Watching)) => Section::Watching,
                };
                let case = format!("run {run}, step {step}: {session} {i}");
                assert_eq!(section_now(&ws, session, i), expected, "{case} {log:?}");
                let window = window_id(session, i);
                let listed = shown.iter().any(|r| {
                    r.host == ws.hosts[0].id && r.session == session && r.window == window
                });
                let folds = matches!(expected, Section::Running | Section::Watching);
                assert_eq!(listed, !folds || n == front, "{case}");
                met[expected as usize % 5] += 1;
            }
        }
    }
    assert!(met.iter().filter(|n| **n > 0).count() >= 4, "{met:?}");
}

#[test]
fn work_of_another_program_in_the_pane_still_counts() {
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    look_at(&mut ws, "other", 0);
    agent(&mut ws, 0, "s-1-0", ProgramState::Working, Some("watching"));
    assert_eq!(section_now(&ws, "s", 1), Section::Watching);
    report(&mut ws, 0, "s-1-0", status_from(ProgramState::Working, 8));
    assert_eq!(section_now(&ws, "s", 1), Section::Running);
}

/// The agent's turns can start and end while this client is away or between two looks, so it
/// may see nothing but the result, live or read back.
#[test]
fn a_result_that_came_unnoticed_is_unread_until_the_tab_was_in_front() {
    for (live, (says, after)) in [true, false].into_iter().flat_map(|live| {
        [
            (live, ("finished watching", Section::Watching)),
            (live, ("finished working", Section::Running)),
        ]
    }) {
        let (mut ws, _rx) = fixture();
        ws.set_tab_position(TabPosition::ByState);
        agent(&mut ws, 0, "s-1-0", ProgramState::Working, Some("watching"));
        look_at(&mut ws, "s", 1);
        look_at(&mut ws, "other", 0);
        assert_eq!(section_now(&ws, "s", 1), Section::Watching);
        let BlockEvent::StatusChanged { id, mut record } = left(says) else {
            unreachable!()
        };
        record.live = live;
        report(
            &mut ws,
            0,
            "s-1-0",
            BlockEvent::StatusChanged { id, record },
        );
        assert_eq!(section_now(&ws, "s", 1), Section::Ready, "{says} {live}");
        assert!(ws.unseen_on(0, &window_id("s", 1)));
        look_at(&mut ws, "s", 1);
        look_at(&mut ws, "other", 0);
        assert_eq!(section_now(&ws, "s", 1), after, "{says} {live}");
        // A new connection reads the tabs again, and the result stays read.
        let views = std::mem::take(&mut ws.hosts[0].model.views);
        ws.track_activity(0);
        ws.hosts[0].model.views = views;
        ws.track_activity(0);
        assert_eq!(section_now(&ws, "s", 1), after, "{says} {live}");
        // What still runs can be set aside too.
        let target = ws.tab_target(0, "s", &window_id("s", 1)).unwrap();
        if after == Section::Running {
            ws.toggle_tab_watched(&target);
            assert_eq!(section_now(&ws, "s", 1), Section::Watching);
        }
    }
}

/// Opening a result reads it, and the row used to leave for a folded section at that moment.
#[test]
fn a_tab_stays_where_it_was_clicked_until_another_one_is_on_screen() {
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    look_at(&mut ws, "other", 0);
    let rest = Some("finished watching");
    agent(&mut ws, 0, "s-1-0", ProgramState::Working, rest);
    assert_eq!(section_now(&ws, "s", 1), Section::Ready);
    look_at(&mut ws, "s", 1);
    assert!(!ws.unseen_on(0, &window_id("s", 1)));
    assert_eq!(section_now(&ws, "s", 1), Section::Ready);
    look_at(&mut ws, "other", 0);
    assert_eq!(section_now(&ws, "s", 1), Section::Watching);
    look_at(&mut ws, "s", 1);
    assert_eq!(section_now(&ws, "s", 1), Section::Watching, "read before");
    look_at(&mut ws, "other", 0);
    let rest = Some("finished working");
    agent(&mut ws, 0, "s-1-0", ProgramState::Working, rest);
    look_at(&mut ws, "s", 1);
    assert_eq!(section_now(&ws, "s", 1), Section::Ready);
    let target = ws.tab_target(0, "s", &window_id("s", 1)).unwrap();
    ws.toggle_tab_watched(&target);
    assert_eq!(section_now(&ws, "s", 1), Section::Watching);
    look_at(&mut ws, "other", 0);
    agent(&mut ws, 0, "s-1-0", ProgramState::Working, rest);
    look_at(&mut ws, "s", 1);
    assert_eq!(section_now(&ws, "s", 1), Section::Ready);
}

/// Reports are read before the pane's processes, which tell that their agent has ended.
#[test]
fn a_result_of_an_agent_that_ended_is_not_unread() {
    let (mut ws, _rx) = fixture();
    look_at(&mut ws, "other", 0);
    ws.hosts[0].model.foreground.remove("s-1-0");
    report(&mut ws, 0, "s-1-0", left("finished watching"));
    assert!(!ws.unseen_on(0, &window_id("s", 1)));
    ws.hosts[0].model.foreground.insert("s-1-0".into(), vec![9]);
    ws.track_activity(0);
    assert!(!ws.unseen_on(0, &window_id("s", 1)));
}

/// A tab moves to Watching by hand while it runs. Once it stops there, it is ready again.
#[test]
fn a_running_tab_moves_to_watching_by_hand_until_it_stops() {
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    look_at(&mut ws, "other", 0);
    let target = ws.tab_target(0, "s", &window_id("s", 1)).unwrap();
    let offered = |ws: &Workspace| {
        let entries = ws.tab_entries(&target);
        let mut labels = entries.into_iter().map(|e| e.label);
        labels.find(|label| label.ends_with("Watching"))
    };
    assert_eq!(offered(&ws), None, "a quiet tab can snooze");
    agent(&mut ws, 0, "s-1-0", ProgramState::Working, None);
    assert_eq!(offered(&ws).as_deref(), Some("Move to Watching"));
    look_at(&mut ws, "s", 1);
    let commands = ws.commands();
    assert!(commands.iter().any(|c| c.id == "tab.watch"));
    look_at(&mut ws, "other", 0);
    ws.toggle_tab_watched(&target);
    assert_eq!(section_now(&ws, "s", 1), Section::Watching);
    assert_eq!(offered(&ws).as_deref(), Some("Move out of Watching"));
    agent(&mut ws, 0, "s-1-0", ProgramState::Blocked, None);
    assert_eq!(section_now(&ws, "s", 1), Section::NeedsYou);
    agent(&mut ws, 0, "s-1-0", ProgramState::Working, None);
    assert_eq!(section_now(&ws, "s", 1), Section::Watching);
    agent(&mut ws, 0, "s-1-0", ProgramState::Done, None);
    assert_eq!(section_now(&ws, "s", 1), Section::Ready);
    // A pin keeps its tab at the top, so it isn't offered there.
    ws.toggle_tab_watched(&target);
    agent(&mut ws, 0, "s-1-0", ProgramState::Working, None);
    ws.toggle_pin_in_rail(&target);
    assert_eq!(offered(&ws), None);
}

/// Running and Watching start as one line each with their count, in By state and in Focus.
#[test]
fn running_and_watching_start_as_a_line_with_a_count() {
    for (mode, prefix, running, watching) in [
        (None, "terminal-section-header", "running", "watching"),
        (
            Some(SidebarMode::Focus),
            "focus-section-heading",
            "working",
            "watching",
        ),
    ] {
        let (mut ws, _rx) = fixture();
        match mode {
            Some(mode) => ws.set_sidebar_mode(mode),
            None => ws.set_tab_position(TabPosition::ByState),
        }
        look_at(&mut ws, "other", 0);
        agent(&mut ws, 0, "s-0-0", ProgramState::Working, None);
        agent(&mut ws, 0, "third-0-0", ProgramState::Working, None);
        agent(&mut ws, 0, "s-1-0", ProgramState::Working, Some("watching"));
        let mut rt = runtime_at(ws, (1024., 1200.));
        settle(&mut rt);
        let row = |i: usize| match mode {
            Some(_) => format!("focus-row:live:0:s:{}", window_id("s", i)),
            None => format!("terminal:0:s:{}", window_id("s", i)),
        };
        for (section, count, i) in [(running, "2", 0), (watching, "1", 1)] {
            let heading = format!("{prefix}:{section}");
            assert!(element_text(&rt, &heading).contains(&count.to_owned()));
            assert!(!has(&rt, &row(i)));
            click(&mut rt, &heading);
            settle(&mut rt);
            assert!(!element_text(&rt, &heading).contains(&count.to_owned()));
            assert!(has(&rt, &row(i)));
        }
    }
}

/// Agents that only watch a chat, among the work, in By state and in Focus: at rest, once one
/// of them asks, then with Watching open.
#[test]
fn watching_draw() {
    for (mode, name) in [(None, "by-state"), (Some(SidebarMode::Focus), "focus")] {
        let Some(mut camera) = Camera::new() else {
            return;
        };
        let (mut ws, _rx) = drawn_terminals();
        ws.settings.running_open = false;
        if let Some(mode) = mode {
            ws.set_sidebar_mode(mode);
        }
        ws.hosts[1].model.progress.clear();
        for (block, name) in [
            ("s-0-0", "Sofa: seller chat"),
            ("s-1-0", "Oven: delivery date"),
            ("other-0-1", "Lamp: price offer"),
            ("other-1-0", "Blinds: measuring visit"),
            ("third-1-0", "Scale: pickup"),
        ] {
            report(&mut ws, 1, block, process("claude", "/home/me/home"));
            report(&mut ws, 1, block, title(name));
            agent(&mut ws, 1, block, ProgramState::Working, Some("watching"));
        }
        ws.unseen_done.clear();
        let size = (1024., 1180.);
        ws.viewport = [size.0, size.1];
        let mut rt = studio(ws, size, Env::new(true, 2.), true);
        settle(&mut rt);
        camera.snap(&mut rt, name);
        let asks = (
            ProgramState::Blocked,
            "They offer Friday or Monday. Which one?",
        );
        record(&mut rt.state, 1, "s-1-0", asks, Instant::now(), 20);
        rt.update(|s, _| s.track_activity(1));
        settle(&mut rt);
        camera.snap(&mut rt, &format!("{name}-asks"));
        rt.update(|s, _| s.settings.watching_open = true);
        settle(&mut rt);
        camera.snap(&mut rt, &format!("{name}-open"));
    }
}
