//! What works or waits folds away, and what holds something for the person stays in sight.
use super::*;
use crate::app::tests::pane_verb_tests::{Camera, rect, studio};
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

pub(super) fn status_from(state: ProgramState, owner: u64) -> BlockEvent {
    let BlockEvent::StatusChanged { id, mut record } = status(state, None) else {
        unreachable!()
    };
    record.owner = Some(owner);
    BlockEvent::StatusChanged { id, record }
}

/// The agent asks in a record of its own, beside what it says of its work.
fn ask(ws: &mut Workspace, block: &str) {
    let BlockEvent::StatusChanged { mut record, .. } = status_from(ProgramState::Blocked, 7) else {
        unreachable!()
    };
    record.kind = Some(BlockedKind::Question);
    let id = "rubas.mark".to_owned();
    report(ws, 0, block, BlockEvent::StatusChanged { id, record });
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
    let mut met = [0usize; 7];
    for run in 0..200 {
        let (mut ws, _rx) = fixture();
        ws.settings.idle_open = false;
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
                    let ids = vec!["rubas.mark".into()];
                    report(&mut ws, 0, &block, BlockEvent::StatusRemoved { ids });
                    agent(&mut ws, 0, &block, ProgramState::Working, None);
                    does[at] = Does::Works;
                }
                // Its subagents can go on meanwhile.
                2 => {
                    if rng.below(2) == 0 {
                        agent(&mut ws, 0, &block, ProgramState::Working, None);
                        ask(&mut ws, &block);
                    } else {
                        agent(&mut ws, 0, &block, ProgramState::Blocked, None);
                    }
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
                    Does::Left(_) if unread[n] || n == front && read_here => Section::Ready,
                    Does::Left(None) => Section::Idle,
                    Does::Left(Some(activity::Left::Working)) => Section::Running,
                    Does::Left(Some(activity::Left::Watching)) => Section::Watching,
                };
                let case = format!("run {run}, step {step}: {session} {i}");
                assert_eq!(section_now(&ws, session, i), expected, "{case} {log:?}");
                let window = window_id(session, i);
                let listed = shown.iter().any(|r| {
                    r.host == ws.hosts[0].id && r.session == session && r.window == window
                });
                let folds = !matches!(expected, Section::NeedsYou | Section::Ready);
                assert_eq!(listed, !folds || n == front, "{case}");
                met[expected as usize] += 1;
            }
        }
    }
    assert!(met.iter().filter(|n| **n > 0).count() == 5, "{met:?}");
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

/// An agent that asks needs the person, also while its own subagents work. The folded Running
/// shows only its count.
#[test]
fn a_question_beside_work_needs_the_person() {
    for (mode, heading, running, row) in [
        (
            None,
            "terminal-section-header:running",
            "Running",
            "terminal:0",
        ),
        (
            Some(SidebarMode::Focus),
            "focus-section-heading:working",
            "Working",
            "focus-row:live:0",
        ),
    ] {
        let (mut ws, _rx) = fixture();
        match mode {
            Some(mode) => ws.set_sidebar_mode(mode),
            None => ws.set_tab_position(TabPosition::ByState),
        }
        look_at(&mut ws, "other", 0);
        for block in ["s-0-0", "s-1-0", "third-0-0", "third-1-0"] {
            agent(&mut ws, 0, block, ProgramState::Working, None);
        }
        ask(&mut ws, "s-1-0");
        let row = |session: &str, i| format!("{row}:{session}:{}", window_id(session, i));
        let mut rt = runtime_at(ws, (1024., 1200.));
        settle(&mut rt);
        assert_eq!(element_text(&rt, heading), [running, "3"]);
        assert!(!has(&rt, &row("s", 0)));
        let asks = rect(&rt, &row("s", 1))[1];
        for quiet in 0..2 {
            assert!(asks < rect(&rt, &row("other", quiet))[1], "{mode:?}");
        }
    }
}

/// A helper that asks beside its work brings its task along, and the older question comes first.
#[test]
fn a_helper_that_asks_beside_its_work_brings_its_task_along() {
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    look_at(&mut ws, "other", 0);
    report(&mut ws, 0, "third-1-0", fact("opener", "third-0-0", 7));
    for block in ["s-1-0", "third-0-0", "third-1-0"] {
        agent(&mut ws, 0, block, ProgramState::Working, None);
    }
    ask(&mut ws, "s-1-0");
    ask(&mut ws, "third-1-0");
    let (section, rows) = ws.terminals_by_state(Instant::now()).swap_remove(0);
    assert_eq!(section, Section::NeedsYou);
    let windows: Vec<_> = rows.iter().map(|l| l.terminal.window.as_str()).collect();
    let [older, task, helper] =
        [("s", 1), ("third", 0), ("third", 1)].map(|(s, i)| window_id(s, i));
    assert_eq!(windows, [older, task, helper]);
}

/// A task whose agent is done stands under Running while an agent it started works.
#[test]
fn a_task_runs_as_long_as_one_of_its_agents_does() {
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    look_at(&mut ws, "other", 0);
    report(&mut ws, 0, "s-1-0", fact("opener", "third-0-0", 7));
    let section = |ws: &Workspace| {
        let listed = ws.terminals_by_state(Instant::now() + RUNNING_HOLD);
        let holds = |rows: &[crate::app::terminals::Listed]| {
            (rows.iter()).any(|l| l.host == 0 && l.terminal.window == window_id("third", 0))
        };
        listed.iter().find(|(_, rows)| holds(rows)).unwrap().0
    };
    assert_eq!(section(&ws), Section::Idle);
    report(&mut ws, 0, "s-1-0", status(ProgramState::Working, None));
    assert_eq!(section(&ws), Section::Running);
    report(&mut ws, 0, "s-1-0", status(ProgramState::Idle, None));
    assert_eq!(section(&ws), Section::Idle);
}

/// What was read stays read after a restart, and what came meanwhile is new.
#[test]
fn a_restart_keeps_what_was_read() {
    let done = |ws: &mut Workspace, block: &str, at: &str, live: bool| {
        let BlockEvent::StatusChanged { id, mut record } = status_from(ProgramState::Done, 7)
        else {
            unreachable!()
        };
        record.stamp = Some(at.into());
        record.live = live;
        report(ws, 0, block, BlockEvent::StatusChanged { id, record });
    };
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    look_at(&mut ws, "other", 0);
    for block in ["s-1-0", "third-0-0"] {
        agent(&mut ws, 0, block, ProgramState::Working, None);
        done(&mut ws, block, "10:00", true);
    }
    look_at(&mut ws, "s", 1);
    look_at(&mut ws, "other", 0);
    let saved = ws.settings.results_read.clone();

    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    ws.settings.results_read = saved;
    look_at(&mut ws, "other", 0);
    done(&mut ws, "s-1-0", "10:00", false);
    done(&mut ws, "third-0-0", "10:00", false);
    done(&mut ws, "third-1-0", "11:00", false);
    assert_eq!(section_now(&ws, "s", 1), Section::Idle, "read");
    assert_eq!(section_now(&ws, "third", 0), Section::Ready, "unread");
    assert_eq!(
        section_now(&ws, "third", 1),
        Section::Ready,
        "came meanwhile"
    );
    // A whole turn between two looks leaves the state as it was.
    done(&mut ws, "s-1-0", "12:00", true);
    assert_eq!(section_now(&ws, "s", 1), Section::Ready, "a newer one");
    // Each message that wakes an agent that watches ends in a turn without a result.
    look_at(&mut ws, "s", 1);
    look_at(&mut ws, "other", 0);
    report(&mut ws, 0, "s-1-0", left("watching"));
    done(&mut ws, "s-1-0", "13:00", false);
    assert_eq!(section_now(&ws, "s", 1), Section::Watching);
}

/// A morning with many agents: some ask something, two of them while their subagents work, a few
/// results are new and most were read long ago. Run individually with REX_TEST_SNAP_DIR.
#[test]
fn busy_morning_draw() {
    let Some(mut camera) = Camera::new() else {
        return;
    };
    let (mut ws, _rx) = busy_morning();
    ws.settings.idle_open = false;
    let size = (1024., 1100.);
    ws.viewport = [size.0, size.1];
    ws.settings.sidebar_width = 271.;
    let mut rt = studio(ws, size, Env::new(true, 2.), true);
    settle(&mut rt);
    camera.snap(&mut rt, "busy-morning");
    let [x, y, ..] = rect(&rt, "terminal-name:0:window:busy-7");
    rt.pointer_move(x + 5., y + 6.);
    settle(&mut rt);
    camera.snap(&mut rt, "busy-morning-snooze");
    rt.pointer_move(700., 500.);
    rt.update(|s, _| s.settings.running_open = true);
    settle(&mut rt);
    camera.snap(&mut rt, "busy-morning-running");
}

#[derive(Clone, Copy)]
enum Doing {
    /// It asked and does nothing until the answer comes.
    Asks(&'static str),
    /// It asked, and its subagents go on.
    AsksAndWorks(&'static str),
    Works,
    Watches,
    /// Its result, and whether the person read it.
    Done(&'static str, bool),
}

pub(super) fn busy_morning() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    use Doing::*;
    let agents: [(&str, u64, Option<usize>, Doing); 24] = [
        (
            "Shop: checkout copy",
            9,
            None,
            Asks("Which of the three headlines should go live?"),
        ),
        (
            "Search: faster index",
            4,
            None,
            AsksAndWorks("Can I also move the old index to the new format?"),
        ),
        (
            "Launch: landing page",
            760,
            None,
            Asks("Can the new hero go to staging?"),
        ),
        ("Launch: pricing", 700, Some(2), Works),
        (
            "Launch: screenshots",
            720,
            Some(2),
            Done("Six screenshots at both sizes.", true),
        ),
        (
            "Mail: spam filter",
            35,
            None,
            Asks("Block the whole domain or only this sender?"),
        ),
        (
            "Phone: pair two devices",
            6,
            None,
            AsksAndWorks("Can you send me the key from your second phone?"),
        ),
        (
            "Desk: compare chairs",
            62,
            None,
            Asks("Should I order the grey one for 240?"),
        ),
        (
            "Docs: rewrite the guide",
            3,
            None,
            Done("The guide is half as long and every example runs.", false),
        ),
        (
            "Backup: weekly restore",
            18,
            None,
            Done("Restored last night's backup in 4 minutes.", false),
        ),
        (
            "Fonts: smaller files",
            130,
            None,
            Done("The page loads 180 KB less.", true),
        ),
        (
            "Calendar: time zones",
            170,
            None,
            Done("Fixed, with a test for the change to summer time.", true),
        ),
        (
            "Invoices: December",
            200,
            None,
            Done("All 14 invoices are booked.", true),
        ),
        (
            "Kitchen: find a lamp",
            260,
            None,
            Done("Three lamps under 150, all in stock.", true),
        ),
        ("Crash on wake", 320, None, Done("The fix is merged.", true)),
        (
            "Icons: dark mode",
            400,
            None,
            Done("All 32 icons read well on dark.", true),
        ),
        (
            "Trip: train tickets",
            500,
            None,
            Done("Booked for the 12th.", true),
        ),
        (
            "Upgrade the database",
            640,
            None,
            Done("Staging runs on the new version.", true),
        ),
        ("API: rate limits", 2, None, Works),
        ("Tests: flaky login", 14, None, Works),
        ("Player: subtitles", 22, None, Works),
        ("Import: old archive", 48, None, Works),
        ("Sofa: seller chat", 90, None, Watches),
        ("Parcel: delivery date", 210, None, Watches),
    ];
    let (mut ws, rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    ws.settings.hosts[0].label = "laptop".into();
    let window = |i: usize| format!("window:busy-{i}");
    let block = |i: usize| format!("busy-{i}-0");
    let windows: Vec<_> = (agents.iter().enumerate())
        .map(|(i, (name, ..))| {
            json!({"window_id":window(i),"label":name,"focused_block_id":block(i),
                "layers":[{"kind":"tiled","blocks":[
                    {"block_id":block(i),"creator_name":activity::TERMINAL}]}]})
        })
        .collect();
    let view = json!({"session_id":"busy","revision":1,"active_window_id":window(18),
        "windows":windows});
    ws.hosts[1].model.sessions.clear();
    ws.hosts[1].model.views.clear();
    let host = ws.hosts[0].id;
    let m = &mut ws.hosts[0].model;
    m.sessions = vec![session("busy")];
    m.views = [("busy".to_owned(), serde_json::from_value(view).unwrap())].into();
    m.selected = Some("busy".into());
    m.local_tabs.clear();
    let now = Instant::now();
    for (i, (name, minutes, parent, doing)) in agents.into_iter().enumerate() {
        m.status_read.insert(block(i));
        m.foreground.insert(block(i), vec![7]);
        let record = |state, msg: Option<&str>| StatusRecord {
            state,
            msg: msg.map(Into::into),
            owner: Some(7),
            age: Some(Age {
                observed: now,
                initial: Duration::from_secs(minutes * 60),
                reported: false,
            }),
            ..Default::default()
        };
        let mut records = std::collections::BTreeMap::new();
        let mut says = |fact: &str, value: String| {
            let mut record = record(ProgramState::Idle, None);
            record.title = Some(value);
            records.insert(format!("{}/{fact}", activity::FACTS), record);
        };
        let project = name.split(':').next().unwrap().to_lowercase();
        says("model", "opus".into());
        says("repo", project);
        if let Some(parent) = parent {
            says("opener", block(parent));
        }
        if matches!(doing, Watches) {
            says("rest", "watching".into());
        }
        let (own, question) = match doing {
            Asks(question) => (record(ProgramState::Done, None), Some(question)),
            AsksAndWorks(question) => (record(ProgramState::Working, None), Some(question)),
            Works | Watches => (record(ProgramState::Working, None), None),
            Done(result, _) => (record(ProgramState::Done, Some(result)), None),
        };
        records.insert(String::new(), own);
        if let Some(question) = question {
            let mut asked = record(ProgramState::Blocked, Some(question));
            asked.kind = Some(BlockedKind::Question);
            records.insert("rubas.mark".into(), asked);
        }
        m.activity.insert(block(i), records);
        if matches!(doing, Done(_, false)) {
            ws.unseen_done.insert((host, window(i)));
        }
    }
    ws.track_activity(0);
    (ws, rx)
}
