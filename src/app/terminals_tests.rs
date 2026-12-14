//! Every terminal of every session, opened or not, with its name, folder, program, state and
//! how long it has been in that state.
use super::*;
use crate::app::panel::Entry;
use crate::app::tabs::TabAction;
use crate::app::terminal_list::Row;
use crate::app::terminals::{BACKGROUND, RUNNING_HOLD, Section, State, Terminal};
use rex_rune::connection::activity::{
    self, BlockEvent, BlockedKind, ProgramState, StatusRecord, TerminalProgress, time::Age,
};
use rex_rune::settings::TabPosition;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const SESSIONS: [&str; 3] = ["s", "other", "third"];

/// Tab `i` of `session`: tab 0 keeps the server's default name, tab 1 was named by a
/// person, and tab 0 of "other" has two panes, the second in front.
fn window_id(session: &str, i: usize) -> String {
    format!("window:{session}-{i}-0000abc{i}")
}

fn panes(session: &str, i: usize) -> Vec<String> {
    let count = if session == "other" && i == 0 { 2 } else { 1 };
    (0..count).map(|p| format!("{session}-{i}-{p}")).collect()
}

fn view(session: &str) -> Value {
    let windows: Vec<_> = (0..2)
        .map(|i| {
            let label = if i == 0 {
                format!("Window 0000abc{i}")
            } else {
                "Build".into()
            };
            let blocks: Vec<_> = panes(session, i)
                .iter()
                .map(|b| json!({"block_id":b,"creator_name":activity::TERMINAL}))
                .collect();
            json!({"window_id":window_id(session, i),"label":label,
                "focused_block_id":panes(session, i).last(),
                "layers":[{"kind":"tiled","blocks":blocks}]})
        })
        .collect();
    json!({"session_id":session,"revision":1,"active_window_id":window_id(session, 0),
        "windows":windows})
}

/// Two hosts with the same three sessions and tab ids; host 0 shows the first tab of "s"
/// in a focused window, and host 1 shows nothing.
fn fixture() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let mut ws = workspace_hosts(2);
    ws.window_focused = true;
    ws.settings.notifications.system_notifications = false;
    let receivers = (0..2).map(|h| capture_host(&mut ws, h)).collect();
    for h in 0..2 {
        let m = &mut ws.hosts[h].model;
        m.connected = true;
        m.sessions = SESSIONS.iter().map(|s| session(s)).collect();
        m.selected = (h == 0).then(|| "s".into());
        for s in SESSIONS {
            m.views
                .insert(s.into(), serde_json::from_value(view(s)).unwrap());
            // The connection's pass has read every pane: a report is a change it watched.
            m.status_read.extend((0..2).flat_map(|i| panes(s, i)));
        }
    }
    (ws, receivers)
}

fn title(text: &str) -> BlockEvent {
    activity::parse_title(&json!({"title":text,"owner":{"pid":7}}))
}

fn process(program: &str, cwd: &str) -> BlockEvent {
    process_as(7, program, cwd)
}

fn process_as(pid: u64, program: &str, cwd: &str) -> BlockEvent {
    activity::parse_process(&json!({"foreground":{"pid":pid,"name":program,"cwd":cwd},
        "home":"/home/me"}))
}

/// What a hook says about its pane's agent, from the program `owner`: its model, its
/// repository, the pane that opened it or its own title.
fn fact(name: &str, value: &str, owner: u64) -> BlockEvent {
    BlockEvent::StatusChanged {
        id: format!("{}/{name}", activity::FACTS),
        record: StatusRecord {
            title: Some(value.into()),
            owner: Some(owner),
            live: true,
            ..Default::default()
        },
    }
}

fn status(state: ProgramState, kind: Option<BlockedKind>) -> BlockEvent {
    BlockEvent::StatusChanged {
        id: String::new(),
        record: StatusRecord {
            state,
            kind,
            live: true,
            ..Default::default()
        },
    }
}

fn session_of(block: &str) -> &str {
    block.split('-').next().unwrap()
}

/// A live report reaching host `h`, and the wake that follows it.
fn report(ws: &mut Workspace, h: usize, block: &str, event: BlockEvent) {
    ws.hosts[h]
        .model
        .apply_block_event(session_of(block), block.into(), event);
    ws.track_activity(h);
}

fn find<'a>(terminals: &'a [Terminal], session: &str, i: usize) -> &'a Terminal {
    terminals
        .iter()
        .find(|t| t.session == session && t.window == window_id(session, i))
        .unwrap()
}

#[test]
fn every_tab_of_every_session_in_server_order_with_its_name_folder_and_program() {
    let (mut ws, _rx) = fixture();
    // The server's own name for a tab gives way to its program's title; a person's stays.
    report(&mut ws, 1, "third-0-0", title("Fix the parser"));
    report(
        &mut ws,
        1,
        "third-0-0",
        process("claude", "/home/me/src/parser"),
    );
    report(&mut ws, 1, "third-1-0", title("cargo test"));
    report(
        &mut ws,
        1,
        "third-1-0",
        process("cargo", "/work/deep/inside/a/long/folder/name"),
    );
    // A tab whose pane in front says nothing yet keeps the server's name and no folder,
    // whatever its other pane runs.
    report(&mut ws, 1, "other-0-0", process("vim", "/tmp"));
    let terminals = ws.terminals(1, Instant::now());
    let order: Vec<_> = terminals
        .iter()
        .map(|t| (t.session.as_str(), t.window.clone()))
        .collect();
    let expected: Vec<_> = SESSIONS
        .iter()
        .flat_map(|s| (0..2).map(move |i| (*s, window_id(s, i))))
        .collect();
    assert_eq!(order, expected);
    let parser = find(&terminals, "third", 0);
    assert_eq!(parser.name, "Fix the parser");
    assert_eq!(parser.folder.as_deref(), Some("~/src/parser"));
    assert_eq!(parser.program.name.as_deref(), Some("claude"));
    let build = find(&terminals, "third", 1);
    assert_eq!(build.name, "Build");
    assert_eq!(build.folder.as_deref(), Some("…/a/long/folder/name"));
    assert_eq!(build.program.name.as_deref(), Some("cargo"));
    // A tab with nothing but the server's name for it takes its session's.
    let quiet = find(&terminals, "other", 0);
    assert_eq!(quiet.name, "other-label");
    assert_eq!(
        (quiet.folder.as_ref(), quiet.program.name.as_ref()),
        (None, None)
    );
    assert_eq!(quiet.state, State::Idle);
    assert_eq!(
        quiet.age, None,
        "an idle shell says nothing about since when"
    );
    // A session whose layout is unknown has no terminals to show yet.
    ws.hosts[1].model.views.remove("other");
    assert_eq!(ws.terminals(1, Instant::now()).len(), 4);
}

#[test]
fn a_row_never_takes_the_servers_default_window_name() {
    let (mut ws, _rx) = fixture();
    // Tab 0 of "s" keeps the server's "Window 0000abc0"; its session has a name of its own,
    // and the title its pane last had is stale: its program has gone.
    ws.hosts[0].model.sessions[0].label = "harbor-12-glare".into();
    let front = panes("s", 0).pop().unwrap();
    report(&mut ws, 0, &front, title("cargo build"));
    ws.hosts[0].model.foreground.insert(front.clone(), vec![99]);
    let terminals = ws.terminals(0, Instant::now());
    assert_eq!(find(&terminals, "s", 0).name, "harbor-12-glare");
    // Once its agent names its work, that is the row's title.
    report(&mut ws, 0, &front, fact("title", "Fix the glare", 99));
    let terminals = ws.terminals(0, Instant::now());
    assert_eq!(find(&terminals, "s", 0).name, "Fix the glare");
}

#[test]
fn a_finish_out_of_sight_is_unseen_until_its_tab_is_in_front() {
    let (mut ws, _rx) = fixture();
    let state =
        |ws: &Workspace, session, i| find(&ws.terminals(0, Instant::now()), session, i).state;
    report(&mut ws, 0, "other-1-0", status(ProgramState::Working, None));
    assert_eq!(state(&ws, "other", 1), State::Working);
    assert!(
        find(&ws.terminals(0, Instant::now()), "other", 1)
            .age
            .is_some_and(|a| !a.reported)
    );
    report(
        &mut ws,
        0,
        "other-1-0",
        status(ProgramState::Blocked, Some(BlockedKind::Question)),
    );
    assert_eq!(
        state(&ws, "other", 1),
        State::NeedsYou(Some(BlockedKind::Question))
    );
    // The program removes its record when it is done: the tab finished out of sight.
    report(
        &mut ws,
        0,
        "other-1-0",
        BlockEvent::StatusRemoved {
            ids: vec![String::new()],
        },
    );
    assert_eq!(state(&ws, "other", 1), State::Done { unseen: true });
    // The same finish on the tab in front is seen as it happens.
    report(&mut ws, 0, "s-0-0", status(ProgramState::Working, None));
    report(&mut ws, 0, "s-0-0", status(ProgramState::Done, None));
    assert_eq!(state(&ws, "s", 0), State::Done { unseen: false });
    // Bringing the other tab in front sees its finish.
    let m = &mut ws.hosts[0].model;
    m.selected = Some("other".into());
    m.views.get_mut("other").unwrap().active_window_id = Some(window_id("other", 1));
    ws.track_activity(0);
    assert_eq!(state(&ws, "other", 1), State::Idle);
    // Done read back on connecting is old news, not unseen, and its age is the report's.
    let done = StatusRecord {
        state: ProgramState::Done,
        age: Some(Age {
            observed: Instant::now(),
            initial: std::time::Duration::from_secs(3600),
            reported: true,
        }),
        ..Default::default()
    };
    ws.hosts[0]
        .model
        .activity
        .insert("third-0-0".into(), [(String::new(), done)].into());
    ws.track_activity(0);
    let terminals = ws.terminals(0, Instant::now());
    let read = find(&terminals, "third", 0);
    assert_eq!(read.state, State::Done { unseen: false });
    assert!(read.age.is_some_and(|a| a.reported));
}

/// A fixed-seed xorshift, so the property runs the same way every time.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// One tab's live reports in the order its programs made them.
fn script(rng: &mut Rng, session: &str, i: usize) -> Vec<(String, BlockEvent)> {
    let states = [
        ProgramState::Working,
        ProgramState::Blocked,
        ProgramState::Error,
        ProgramState::Done,
        ProgramState::Idle,
    ];
    let panes = panes(session, i);
    (0..rng.below(8))
        .map(|n| {
            let pane = panes[rng.below(panes.len())].clone();
            // Titles that stand in for an agent's own, facts from the program in front and
            // from one that has left, and the programs coming and going.
            let owner = [7, 9][rng.below(2)];
            let event = match rng.below(7) {
                0 => title(
                    &[
                        format!("{pane} title {n}"),
                        "me@laptop:~".into(),
                        "opus".into(),
                    ][rng.below(3)],
                ),
                1 => process_as(owner, &format!("tool{n}"), &format!("/home/me/{pane}/{n}")),
                2 => BlockEvent::StatusRemoved {
                    ids: vec![String::new()],
                },
                3 => {
                    let name = ["model", "title", "repo", "opener"][rng.below(4)];
                    fact(
                        name,
                        ["opus", &format!("{pane} task {n}")][rng.below(2)],
                        owner,
                    )
                }
                _ => status(states[rng.below(states.len())], None),
            };
            (pane, event)
        })
        .collect()
}

/// What the terminals show, with whether each knows its age and how, but not the clock
/// readings, which are taken at different times; read once every moment in Running is over.
fn shown(ws: &Workspace, h: usize) -> Vec<(Terminal, Option<bool>)> {
    ws.terminals(h, Instant::now() + RUNNING_HOLD)
        .into_iter()
        .map(|mut t| {
            let reported = t.age.take().map(|a| a.reported);
            (t, reported)
        })
        .collect()
}

#[test]
fn reports_from_several_sessions_and_hosts_in_any_order_end_the_same() {
    let mut rng = Rng(0x7e2a_11a1_5ee5_04d3);
    for run in 0..200 {
        // Each tab's own reports keep their order; the tabs' reports interleave freely,
        // across sessions and across two hosts that use the same session and tab ids.
        let scripts: Vec<_> = (0..2)
            .flat_map(|h| {
                SESSIONS
                    .iter()
                    .flat_map(move |s| (0..2).map(move |i| (h, *s, i)))
            })
            .map(|(h, s, i)| (h, script(&mut rng, s, i)))
            .collect();
        let mut finals = Vec::new();
        for _ in 0..3 {
            let (mut ws, _rx) = fixture();
            // Host 1 runs its third session's work in the background.
            ws.hosts[1].model.sessions[2].label = BACKGROUND.into();
            let mut next: Vec<usize> = vec![0; scripts.len()];
            loop {
                let open: Vec<_> = (0..scripts.len())
                    .filter(|t| next[*t] < scripts[*t].1.len())
                    .collect();
                if open.is_empty() {
                    break;
                }
                let t = open[rng.below(open.len())];
                let (h, script) = &scripts[t];
                let (pane, event) = script[next[t]].clone();
                next[t] += 1;
                report(&mut ws, *h, &pane, event);
                if rng.below(4) == 0 {
                    check(&ws, run);
                }
            }
            check(&ws, run);
            finals.push((shown(&ws, 0), shown(&ws, 1)));
        }
        assert_eq!(finals[0], finals[1], "run {run}");
        assert_eq!(finals[0], finals[2], "run {run}");
    }
}

/// What holds at any moment: one terminal per tab in server order; each named, placed and
/// stated after what its panes reported last; never an unseen Done in front; each in the
/// section its state calls for, and the list by state holding every one of them once.
fn check(ws: &Workspace, run: usize) {
    let now = Instant::now();
    let listed = ws.terminals_by_state(now);
    let order: Vec<Section> = listed.iter().map(|(s, _)| *s).collect();
    let mut expected = Section::ALL.to_vec();
    expected.retain(|s| order.contains(s));
    assert_eq!(order, expected, "run {run}: sections in order, none empty");
    assert_eq!(
        listed.iter().map(|(_, rows)| rows.len()).sum::<usize>(),
        2 * SESSIONS.len() * 2,
        "run {run}"
    );
    for (section, rows) in &listed {
        assert!(
            rows.iter().all(|l| l.terminal.section == *section),
            "run {run}"
        );
        let ages: Vec<Duration> = rows
            .iter()
            .map(|l| l.terminal.age.map_or(Duration::MAX, |a| a.elapsed(now)))
            .collect();
        assert!(ages.is_sorted(), "run {run}: newest first in {section:?}");
    }
    for h in 0..2 {
        let model = &ws.hosts[h].model;
        let terminals = ws.terminals(h, now);
        assert_eq!(terminals.len(), SESSIONS.len() * 2, "run {run}");
        for (n, t) in terminals.iter().enumerate() {
            let (session, i) = (SESSIONS[n / 2], n % 2);
            assert_eq!(t.window, window_id(session, i), "run {run}");
            let front = panes(session, i).pop().unwrap();
            let front = &front;
            let own = match (i, model.title(front)) {
                (0, title) => title.map(str::to_owned),
                _ => Some("Build".to_owned()),
            };
            // Facts only from the program in front now, or one it runs under; they say
            // nothing about the state.
            let records = model.activity.get(front);
            let chain = model.foreground.get(front);
            let live = |slot: &str| {
                records
                    .and_then(|r| r.get(&format!("{}/{slot}", activity::FACTS)))
                    .filter(|r| r.owner.zip(chain).is_none_or(|(o, c)| c.contains(&o)))
                    .and_then(|r| r.title.clone())
            };
            assert_eq!(t.facts.model, live("model"), "run {run}");
            assert_eq!(t.facts.title, live("title"), "run {run}");
            // The server's default name for tab 0 never shows.
            let name = match (own, live("title")) {
                (Some(own), Some(task))
                    if crate::app::terminals::stands_in(&own, i == 0, live("model").as_deref()) =>
                {
                    task
                }
                (Some(own), _) => own,
                (None, Some(task)) => task,
                (None, None) => model
                    .sessions
                    .iter()
                    .find(|s| s.session_id == session)
                    .unwrap()
                    .label
                    .clone(),
            };
            assert_eq!(t.name, name, "run {run}");
            assert_eq!(t.folder, model.directory_of(front), "run {run}");
            assert_eq!(
                t.program.name.as_ref(),
                model.programs.get(front),
                "run {run}"
            );
            let fold = panes(session, i)
                .iter()
                .filter_map(|b| model.activity.get(b))
                .flat_map(|r| activity::statuses(r).map(|r| r.state))
                .max()
                .unwrap_or_default();
            let fine = match t.state {
                State::NeedsYou(_) => fold == ProgramState::Blocked,
                State::Error => fold == ProgramState::Error,
                State::Working => fold == ProgramState::Working,
                State::Done { unseen } => {
                    matches!(fold, ProgramState::Done | ProgramState::Idle)
                        && (unseen || fold == ProgramState::Done)
                        && !(unseen && ws.tab_seen(h, session, &t.window))
                }
                State::Idle => fold == ProgramState::Idle,
            };
            assert!(fine, "run {run}: {t:?} over {fold:?}");
            let held = ws.running_held(h, &t.window, now);
            let needs_you = matches!(t.state, State::NeedsYou(_) | State::Error) || t.bell;
            assert_eq!(t.background, h == 1 && session == "third", "run {run}");
            let placed = match t.section {
                Section::NeedsYou => needs_you,
                // Only what needs the person leaves Background.
                Section::Background => t.background && !needs_you,
                _ if t.background => false,
                Section::Running => {
                    !matches!(t.state, State::NeedsYou(_) | State::Error)
                        && (t.state == State::Working || t.running || held)
                }
                Section::Paused => false,
                Section::Done => matches!(t.state, State::Done { .. }) && !held,
                Section::Idle => t.state == State::Idle && !held,
            };
            assert!(placed, "run {run}: {t:?} held {held}");
        }
    }
}

/// A record of `state` on `block` of host `h`, `ago` seconds old at `base`, saying `message`.
fn record(
    ws: &mut Workspace,
    h: usize,
    block: &str,
    (state, message): (ProgramState, &str),
    base: Instant,
    ago: u64,
) {
    let record = StatusRecord {
        state,
        msg: (!message.is_empty()).then(|| message.into()),
        age: Some(Age {
            observed: base,
            initial: Duration::from_secs(ago),
            reported: false,
        }),
        ..Default::default()
    };
    ws.hosts[h]
        .model
        .activity
        .insert(block.into(), [(String::new(), record)].into());
}

/// Both hosts listed by state. Host 0, the one on screen, has a question, an error, a run and
/// three plain shells; host 1 has five finished terminals and a paused one.
fn by_state() -> (Workspace, Vec<flume::Receiver<HostCommand>>, Instant) {
    let (mut ws, rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    let base = Instant::now();
    record(
        &mut ws,
        0,
        "third-0-0",
        (ProgramState::Blocked, "Run the migration?"),
        base,
        300,
    );
    record(
        &mut ws,
        0,
        "other-0-1",
        (ProgramState::Error, "Tests failed"),
        base,
        60,
    );
    record(
        &mut ws,
        0,
        "third-1-0",
        (ProgramState::Working, "Compiling"),
        base,
        600,
    );
    for (block, ago) in [
        ("s-0-0", 7200),
        ("s-1-0", 1800),
        ("other-0-1", 86400),
        ("other-1-0", 300),
        ("third-0-0", 3000),
    ] {
        record(&mut ws, 1, block, (ProgramState::Done, ""), base, ago);
    }
    ws.hosts[1]
        .model
        .progress
        .insert("third-1-0".into(), TerminalProgress::Paused(Some(40)));
    ws.track_activity(0);
    ws.track_activity(1);
    (ws, rx, base)
}

#[test]
fn what_waits_for_you_comes_first_and_each_section_starts_with_its_newest_change() {
    let (mut ws, _rx, base) = by_state();
    let listed = ws.terminals_by_state(base);
    let shape: Vec<(Section, Vec<(usize, String)>)> = listed
        .iter()
        .map(|(section, rows)| {
            let rows = rows.iter().map(|l| (l.host, l.terminal.window.clone()));
            (*section, rows.collect())
        })
        .collect();
    let w = |h: usize, s: &str, i: usize| (h, window_id(s, i));
    assert_eq!(
        shape,
        [
            (Section::NeedsYou, vec![w(0, "other", 0), w(0, "third", 0)]),
            (
                Section::Done,
                vec![
                    w(1, "other", 1),
                    w(1, "s", 1),
                    w(1, "third", 0),
                    w(1, "s", 0),
                    w(1, "other", 0)
                ]
            ),
            // Plain shells have no age, so they keep the server's order.
            (
                Section::Idle,
                vec![w(0, "s", 0), w(0, "s", 1), w(0, "other", 1)]
            ),
            (Section::Paused, vec![w(1, "third", 1)]),
            (Section::Running, vec![w(0, "third", 1)]),
        ]
    );
    assert_eq!(
        listed[0].1[0].terminal.message.as_deref(),
        Some("Tests failed")
    );
    // A paused bar says Paused, also while its program reports Working, and doesn't run.
    ws.hosts[0]
        .model
        .progress
        .insert("third-1-0".into(), TerminalProgress::Paused(Some(70)));
    ws.track_activity(0);
    let paused = find(&ws.terminals(0, base), "third", 1).clone();
    assert_eq!(paused.state, State::Working);
    assert_eq!((paused.section, paused.running), (Section::Paused, false));
    ws.hosts[0].model.progress.remove("third-1-0");
    ws.track_activity(0);
    // A terminal that shows no activity, muted or with activity in tabs off, waits in Idle.
    ws.settings.notifications.show_in_tabs = false;
    let quiet = ws.terminals_by_state(base);
    assert_eq!(quiet.len(), 1);
    assert_eq!((quiet[0].0, quiet[0].1.len()), (Section::Idle, 12));
    // They say nothing, so nothing they did orders them either.
    assert!(quiet[0].1.iter().all(|l| {
        let t = &l.terminal;
        (t.word.is_none(), t.message.is_none(), t.age.is_none()) == (true, true, true)
    }));
    let server: Vec<_> = (0..2)
        .flat_map(|h| {
            ws.terminals(h, base)
                .into_iter()
                .map(move |t| (h, t.window))
        })
        .collect();
    assert_eq!(
        quiet[0]
            .1
            .iter()
            .map(|l| (l.host, l.terminal.window.clone()))
            .collect::<Vec<_>>(),
        server
    );
    // What an offline host said before it dropped is not news.
    ws.settings.notifications.show_in_tabs = true;
    ws.hosts[1].model.connected = false;
    let online = ws.terminals_by_state(base);
    assert!(
        online
            .iter()
            .all(|(_, rows)| rows.iter().all(|l| l.host == 0))
    );
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn a_terminal_that_stops_running_stays_in_running_for_two_seconds() {
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    let section = |ws: &Workspace, now| find(&ws.terminals(0, now), "other", 1).section;
    report(&mut ws, 0, "other-1-0", status(ProgramState::Working, None));
    assert_eq!(section(&ws, Instant::now()), Section::Running);
    // The run ends out of sight.
    let stop = Instant::now();
    ws.hosts[0].model.apply_block_event(
        "other",
        "other-1-0".into(),
        status(ProgramState::Done, None),
    );
    ws.track_activity_times_at(0, stop);
    ws.track_activity(0);
    assert_eq!(
        find(&ws.terminals(0, stop), "other", 1).state,
        State::Done { unseen: true }
    );
    assert_eq!(section(&ws, stop + RUNNING_HOLD / 2), Section::Running);
    assert_eq!(ws.poll_terminal_list(stop), (false, Some(RUNNING_HOLD)));
    assert_eq!(section(&ws, stop + RUNNING_HOLD), Section::Done);
    assert_eq!(
        ws.poll_terminal_list(stop + RUNNING_HOLD),
        (true, None),
        "a redraw when the moment ends, and no other wake: the rows show no ages"
    );
    // A run that starts again never left Running; one that stops to ask leaves it at once.
    report(&mut ws, 0, "other-1-0", status(ProgramState::Working, None));
    report(
        &mut ws,
        0,
        "other-1-0",
        status(ProgramState::Blocked, Some(BlockedKind::Question)),
    );
    assert_eq!(section(&ws, Instant::now()), Section::NeedsYou);
    // A run that pauses shows Paused at once, and clearing its bar brings back no hold.
    report(&mut ws, 0, "other-1-0", status(ProgramState::Idle, None));
    let progress = |ws: &mut Workspace, bar: Option<TerminalProgress>| {
        match bar {
            Some(bar) => ws.hosts[0].model.progress.insert("other-1-0".into(), bar),
            None => ws.hosts[0].model.progress.remove("other-1-0"),
        };
        ws.track_activity(0);
        section(ws, Instant::now())
    };
    assert_eq!(
        progress(&mut ws, Some(TerminalProgress::Set(Some(10)))),
        Section::Running
    );
    assert_eq!(
        progress(&mut ws, Some(TerminalProgress::Paused(Some(10)))),
        Section::Paused
    );
    assert_ne!(progress(&mut ws, None), Section::Running);
    // Only the list by state wakes for it.
    ws.set_tab_position(TabPosition::Sidebar);
    report(&mut ws, 0, "other-1-0", status(ProgramState::Working, None));
    report(&mut ws, 0, "other-1-0", status(ProgramState::Idle, None));
    assert_eq!(ws.poll_terminal_list(Instant::now()).1, None);
    std::fs::remove_file(&ws.settings_path).ok();
}

fn settle(rt: &mut Runtime<Workspace>) {
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
}

/// The keys drawn that start with `prefix`.
fn keys(rt: &Runtime<Workspace>, prefix: &str) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key.filter(|k| k.starts_with(prefix)))
        .collect()
}

/// Where the delegates' count after terminal `id`'s title is: a link in that text, on its
/// first line.
fn delegates_at(rt: &Runtime<Workspace>, id: &str) -> (f32, f32) {
    let key = format!("terminal-name:{id}");
    let title = element_text(rt, &key)[0].clone();
    let start = title.rfind(" +").expect("a count after the title") + 1;
    let r = super::pane_verb_tests::rect(rt, &key);
    // Done's titles, at 560.
    let style = crate::app::theme::medium(13.).lh(17.);
    (
        r[0] + rune::text::measure(&title[..start], &[], style, None).0 + 4.,
        r[1] + 8.5,
    )
}

/// Press the delegates' count after terminal `id`'s title.
fn click_delegates(rt: &mut Runtime<Workspace>, id: &str) {
    let (x, y) = delegates_at(rt, id);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn the_sidebar_lists_terminals_by_state_above_the_machines() {
    let (ws, rx, _base) = by_state();
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    assert!(!has(&rt, "tab-track"), "the tabs left the toolbar");
    assert!(keys(&rt, "sidebar-tab:").is_empty(), "no session tree");
    let top = |rt: &Runtime<Workspace>, key: &str| super::pane_verb_tests::rect(rt, key)[1];
    // Needs you has no header and no box: its terminals lead the list at the top.
    assert!(!has(&rt, "terminal-section-header:needs-you"));
    let heads: Vec<f32> = std::iter::once(top(&rt, "terminal-waiting"))
        .chain(
            ["done", "idle", "paused", "running"]
                .iter()
                .map(|k| top(&rt, &format!("terminal-section-header:{k}"))),
        )
        .chain([top(&rt, "machine:0")])
        .collect();
    assert!(
        heads.is_sorted(),
        "Needs you, Done, Idle, Paused, Running, then machines: {heads:?}"
    );
    // A header is only its name.
    assert_eq!(element_text(&rt, "terminal-section-header:done"), ["Done"]);
    // The machines stay pinned under the list, which scrolls above them, and Add host
    // stays in Settings.
    let list = super::pane_verb_tests::rect(&rt, "sidebar-list");
    assert!(top(&rt, "machine:0") >= list[1] + list[3]);
    assert!(!has(&rt, "add-host"));
    // A row is its title, then what it says under it, if anything: the question of one that
    // waits, or its program's last message. One with nothing to say is its title alone, one
    // line; its machine is the icon on its first line, named in the icon's help.
    let error = format!("0:{}", window_id("other", 0));
    assert_eq!(
        element_text(&rt, &format!("terminal-said:{error}")),
        ["Tests failed"]
    );
    let paused = format!("1:{}", window_id("third", 1));
    assert!(!has(&rt, &format!("terminal-said:{paused}")));
    let help = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key == Some(format!("terminal-machine:{paused}")))
        .and_then(|e| e.help);
    assert_eq!(help.as_deref(), Some("test-1"));
    let row = |rt: &Runtime<Workspace>, h: usize, s: &str, i: usize| {
        super::pane_verb_tests::rect(rt, &format!("terminal:{h}:{s}:{}", window_id(s, i)))
    };
    // 4 above and below, 17 a title line, and 2 and 15 a line of what it says.
    assert_eq!(
        (row(&rt, 1, "third", 1)[3], row(&rt, 0, "other", 0)[3]),
        (25., 42.)
    );
    // No model, repository, age, word or state icon: the section says the state.
    for gone in [
        "terminal-icon:",
        "terminal-age:",
        "terminal-word:",
        "terminal-line2:",
        "terminal-detail:",
        "terminal-question:",
    ] {
        assert!(keys(&rt, gone).is_empty(), "{gone}");
    }
    // Every Done terminal shows. Running folds until its header opens it, and the choice is
    // saved.
    let run = format!("terminal:0:third:{}", window_id("third", 1));
    assert_eq!(keys(&rt, "terminal:").len(), 11);
    assert!(!has(&rt, &run));
    click(&mut rt, "terminal-section-header:running");
    settle(&mut rt);
    assert!(has(&rt, &run));
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(&rt.state.settings_path).unwrap()).unwrap();
    assert_eq!(saved["running_unfolded"], true);
    click(&mut rt, "terminal-section-header:running");
    settle(&mut rt);
    assert!(!has(&rt, &run));
    // Done folds too, and that is saved.
    click(&mut rt, "terminal-section-header:done");
    settle(&mut rt);
    assert!(keys(&rt, "terminal:1:").len() == 1 && rt.state.settings.done_folded);
    click(&mut rt, "terminal-section-header:done");
    settle(&mut rt);
    // Folded, it keeps the terminal on screen.
    rt.update(|s, _| {
        let m = &mut s.hosts[0].model;
        m.selected = Some("third".into());
        m.local_tabs.clear();
        m.views.get_mut("third").unwrap().active_window_id = Some(window_id("third", 1));
    });
    settle(&mut rt);
    assert!(rt.state.tab_in_front(0, "third", &window_id("third", 1)));
    assert!(has(&rt, &run));
    // The machines, with their counts.
    assert_eq!(element_text(&rt, "machine-count:0"), ["6"]);
    assert_eq!(element_text(&rt, "machine-count:1"), ["6"]);
    // A row opens its terminal, on its own host.
    rx[1].try_iter().count();
    click(
        &mut rt,
        &format!("terminal:1:third:{}", window_id("third", 0)),
    );
    let navigated = rx[1].try_iter().any(|c| {
        matches!(c, HostCommand::Navigate { session, window, .. }
            if session == "third" && window == Some(window_id("third", 0)))
    });
    assert!(navigated, "the row opens its terminal");
    // A machine's plus starts a session there.
    click(&mut rt, "machine-new-session:1");
    assert_eq!(creates(&rx[1]).len(), 1);
    assert_eq!(rt.state.active, 1);
    // An offline machine keeps its row, with Retry, and lists no terminals.
    rt.update(|s, _| s.hosts[0].model.connected = false);
    settle(&mut rt);
    assert!(keys(&rt, "terminal:0:").is_empty());
    assert!(has(&rt, "retry-host:0") && !has(&rt, "machine-new-session:0"));
    assert!(!has(&rt, "machine-count:0"));
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn the_list_by_state_folds_helpers_into_their_agent_and_groups_repositories() {
    let (mut ws, _rx, _base) = by_state();
    // Host 1's finished terminals, newest first: other 1, s 1, third 0, s 0 and other 0. The
    // newest runs an agent in atlas that opened s 1; third 0 works in atlas too and other 0
    // alone in beacon; s 0 is a shell whose agent titled its work.
    for (block, name, value) in [
        ("other-1-0", "model", "opus"),
        ("other-1-0", "repo", "atlas"),
        ("s-1-0", "opener", "other-1-0"),
        ("s-1-0", "model", "sonnet"),
        ("third-0-0", "repo", "atlas"),
        ("other-0-1", "repo", "beacon"),
        ("s-0-0", "title", "Benchmark the parser"),
    ] {
        report(&mut ws, 1, block, fact(name, value, 7));
    }
    report(&mut ws, 1, "s-0-0", title("me@test-1:~"));
    // A name someone chose stays, even one that reads like a shell's title.
    ws.hosts[1].model.views.get_mut("third").unwrap().windows[1].label =
        Some("build@v2:migrate".into());
    report(
        &mut ws,
        1,
        "third-1-0",
        fact("title", "Bisect the flaky test", 7),
    );
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    let id = |s: &str, i: usize| format!("1:{}", window_id(s, i));
    // A text's own run; a link in it reads again as its own node.
    let text = |rt: &Runtime<Workspace>, kind: &str, s: &str, i: usize| {
        element_text(rt, &format!("terminal-{kind}:{}", id(s, i)))[..1].to_vec()
    };
    let left = |rt: &Runtime<Workspace>, s: &str, i: usize| {
        super::pane_verb_tests::rect(rt, &format!("terminal-name:{}", id(s, i)))[0]
    };
    let top = |rt: &Runtime<Workspace>, s: &str, i: usize| {
        super::pane_verb_tests::rect(rt, &format!("terminal:1:{s}:{}", window_id(s, i)))[1]
    };
    // The agent's row stands for its helper and counts it after its title, under atlas's
    // name with the other terminal of atlas, a 12 pt step in from the terminals no repository
    // names.
    assert!(has(&rt, "terminal-repo:done:atlas"));
    assert!(!has(&rt, &format!("terminal:1:s:{}", window_id("s", 1))));
    assert_eq!(text(&rt, "name", "other", 1), ["Build +1"]);
    assert_eq!(left(&rt, "other", 1), left(&rt, "third", 0));
    assert_eq!(left(&rt, "other", 1), left(&rt, "s", 0) + 12.);
    // A repository's terminals come first, then the ones no label names, a repository of one
    // among them; a shell's title gives way to its agent's.
    assert!(
        top(&rt, "other", 1) < top(&rt, "third", 0)
            && top(&rt, "third", 0) < top(&rt, "s", 0)
            && top(&rt, "s", 0) < top(&rt, "other", 0)
    );
    assert_eq!(text(&rt, "name", "s", 0), ["Benchmark the parser"]);
    assert!(!has(&rt, &format!("terminal-said:{}", id("other", 0))));
    // A middle click on the count closes the terminal, as on the rest of its row, and lists
    // nothing.
    let (x, y) = delegates_at(&rt, &id("other", 1));
    rt.button_down(x, y, rune::PointerButton::Middle);
    rt.button_up(x, y, rune::PointerButton::Middle);
    settle(&mut rt);
    assert!(matches!(
        &rt.state.panel.as_ref().expect("a close confirmation").kind,
        PanelKind::Confirm { method, payload, .. }
            if method == "session.close_window" && payload["window_id"] == window_id("other", 1)
    ));
    assert!(!has(&rt, &format!("terminal:1:s:{}", window_id("s", 1))));
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    // The count lists the helpers under their agent, a step in, and folds them again.
    click_delegates(&mut rt, &id("other", 1));
    settle(&mut rt);
    assert_eq!(left(&rt, "s", 1), left(&rt, "other", 1) + 12.);
    assert!(has(&rt, &format!("terminal-name:{}", id("s", 1))));
    click_delegates(&mut rt, &id("other", 1));
    settle(&mut rt);
    assert!(!has(&rt, &format!("terminal:1:s:{}", window_id("s", 1))));
    // Facts end with the program that reported them: once the agent of other 1 is gone, third
    // 0 is the only terminal left in atlas, and its label goes.
    rt.update(|s, _| {
        s.hosts[1].model.apply_block_event(
            "other",
            "other-1-0".into(),
            process_as(9, "zsh", "/home/me"),
        );
        s.track_activity(1);
    });
    settle(&mut rt);
    assert!(text(&rt, "name", "other", 1)[0].ends_with(" +1"));
    assert!(!has(&rt, "terminal-repo:done:atlas"));
    assert_eq!(left(&rt, "third", 0), left(&rt, "s", 0));
    assert_eq!(text(&rt, "name", "third", 1), ["build@v2:migrate"]);
    // Listing the helpers moves the row a close passes the screen to.
    let host1 = rt.state.hosts[1].id;
    let row = |s: &str, i: usize| Row {
        host: host1,
        session: s.into(),
        window: window_id(s, i),
    };
    rt.update(|ws, _| ws.aim_screen(Some(row("other", 1))));
    click_delegates(&mut rt, &id("other", 1));
    settle(&mut rt);
    let rows = &rt.state.screen_terminal.as_ref().unwrap().rows;
    let at = rows.iter().position(|r| *r == row("other", 1)).unwrap();
    assert_eq!(rows[at + 1], row("s", 1));
    // Under Needs you, a helper keeps its own row and its question, with no count.
    rt.update(|ws, _| report(ws, 0, "third-0-0", fact("opener", "other-0-1", 7)));
    settle(&mut rt);
    assert_eq!(
        rt.state.hosts[0].model.facts("third-0-0").opener.as_deref(),
        Some("other-0-1")
    );
    for (s, i, said) in [
        ("third", 0, "Run the migration?"),
        ("other", 0, "Tests failed"),
    ] {
        let row = format!("0:{}", window_id(s, i));
        assert_eq!(element_text(&rt, &format!("terminal-said:{row}")), [said]);
        let name = element_text(&rt, &format!("terminal-name:{row}"))[0].clone();
        assert!(!name.contains(" +"), "{row}: {name}");
    }
    std::fs::remove_file(&rt.state.settings_path).ok();
}

/// What a terminal says fills its first line before it wraps, as far as its row reaches,
/// under the machine's icon and the jump number too, and stops with an ellipsis at the end of
/// its second line; both lines start on the title's own edge. A command's flag keeps its
/// hyphens.
#[test]
fn what_a_terminal_says_fills_its_first_line_and_ends_on_its_second() {
    let id = format!("0:{}", window_id("other", 0));
    let said = format!("terminal-said:{id}");
    // The list with Needs you's error saying `message`.
    let shown = |message: &str| {
        let (mut ws, rx, base) = by_state();
        record(
            &mut ws,
            0,
            "other-0-1",
            (ProgramState::Error, message),
            base,
            60,
        );
        ws.track_activity(0);
        let mut rt = runtime_at(ws, (1024., 1200.));
        settle(&mut rt);
        std::fs::remove_file(&rt.state.settings_path).ok();
        (rt, rx)
    };
    let rect = |rt: &Runtime<Workspace>, key: &str| super::pane_verb_tests::rect(rt, key);
    let row = format!("terminal:0:other:{}", window_id("other", 0));
    let (rt, _rx) = shown("Tests failed");
    // It runs from the title's left edge to the row's right edge, past the machine's icon,
    // which stands on the title's line 6 before the number's 7 pt column.
    let (one, jump) = (rect(&rt, &said), rect(&rt, &format!("terminal-jump:{id}")));
    let name = rect(&rt, &format!("terminal-name:{id}"));
    assert_eq!(one[0], name[0]);
    let icon = rect(&rt, &format!("terminal-machine:{id}"));
    assert_eq!(icon[2], 11.);
    assert_eq!(icon[0] + 11. + 6. + 7., jump[0] + jump[2]);
    assert!(icon[1] < name[1] + 17. && icon[1] > name[1]);
    assert_eq!(one[0] + one[2], jump[0] + jump[2]);
    let room = one[2];
    // Words, one after another, until they take a line and a third of the next.
    let style = crate::app::theme::ui(11.).lh(15.);
    let width = |s: &str| rune::text::measure(s, &[], style, None).0;
    let words = [
        "the", "parser", "tests", "fail", "on", "the", "slow", "runner", "again", "after", "the",
        "merge", "of", "the", "lexer", "change", "and", "two", "cases", "time", "out",
    ];
    let mut message = String::new();
    for w in words.iter().cycle() {
        if width(&message) > room * 1.3 {
            break;
        }
        if !message.is_empty() {
            message.push(' ');
        }
        message.push_str(w);
    }
    let (rt, _rx) = shown(&message);
    let two = rect(&rt, &said);
    assert_eq!(two[3], 30., "two lines");
    assert_eq!(rect(&rt, &row)[3], 4. + 17. + 2. + 30. + 4.);
    // The second line starts after every word that fits on the first, under the first word.
    let second = rt
        .text_offset_at(&said, two[0] + 1., two[1] + 22.)
        .expect("a second line");
    let first = message[..second].trim_end();
    let next = message[second..].split(' ').next().unwrap();
    assert!(width(first) <= room + 0.5, "{message:?} at {second}");
    assert!(
        width(&format!("{first} {next}")) > room,
        "{next:?} fits on the first line"
    );
    // Longer, it stops at the end of its second line.
    let (rt, _rx) = shown(&format!("{message} {message} {message}"));
    assert_eq!(rect(&rt, &said)[3], 30.);
    assert_eq!(rect(&rt, &row)[3], 57.);
    // A flag keeps its hyphens with it: the line breaks before it, though its hyphens would
    // fit on the first.
    let flag = "--workspace";
    let mut command = String::new();
    while width(&format!("{command}cargo --")) <= room {
        command.push_str("cargo ");
    }
    assert!(width(&format!("{command}--")) <= room && width(&format!("{command}{flag}")) > room);
    command.push_str(flag);
    let (rt, _rx) = shown(&command);
    let two = rect(&rt, &said);
    let second = rt
        .text_offset_at(&said, two[0] + 1., two[1] + 22.)
        .expect("a second line");
    assert_eq!(&command[second..], flag);
}

/// Wheels the list by state by `by` (down when negative) and lets it settle.
fn scroll_list(rt: &mut Runtime<Workspace>, by: f32) {
    let list = super::pane_verb_tests::rect(rt, "sidebar-list");
    rt.wheel(list[0] + list[2] / 2., list[1] + list[3] / 2., by);
    settle(rt);
}

/// Presses `header` and checks on every frame of its fold that it stays where it is, and
/// `above`, an element over it, too.
fn still(rt: &mut Runtime<Workspace>, header: &str, above: Option<&str>) {
    let at = |rt: &Runtime<Workspace>| {
        (
            super::pane_verb_tests::rect(rt, header)[1],
            above.map(|k| super::pane_verb_tests::rect(rt, k)[1]),
        )
    };
    let before = at(rt);
    click(rt, header);
    for _ in 0..40 {
        rt.frame(1. / 60.);
        let now = at(rt);
        assert!(
            (now.0 - before.0).abs() < 0.5
                && now.1.zip(before.1).is_none_or(|(a, b)| (a - b).abs() < 0.5),
            "{header}: {before:?}, then {now:?}"
        );
    }
}

/// `by_state`, with what host 1's oldest finished terminal says, if anything.
fn saying(words: &str) -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx, base) = by_state();
    if !words.is_empty() {
        record(&mut ws, 1, "s-0-0", (ProgramState::Done, words), base, 7200);
        ws.track_activity(1);
    }
    (ws, rx)
}

/// Whether the list scrolls at `height`, and if it does, whether what waits and the folded
/// Running stay where they are while it does.
fn pinned_at(height: f32, words: &str) -> Option<(bool, bool)> {
    let (ws, _rx) = saying(words);
    let mut rt = runtime_at(ws, (1024., height));
    settle(&mut rt);
    let tops = |rt: &Runtime<Workspace>| {
        [
            "terminal-waiting",
            "terminal-section-header:done",
            "terminal-section-header:running",
        ]
        .map(|k| super::pane_verb_tests::rect(rt, k)[1])
    };
    let before = tops(&rt);
    scroll_list(&mut rt, -10000.);
    let after = tops(&rt);
    std::fs::remove_file(&rt.state.settings_path).ok();
    (after[1] != before[1]).then_some((after[0] == before[0], after[2] == before[2]))
}

/// The room between what waits and the folded Running at `height`, where both stay put.
fn between(height: f32, words: &str) -> f32 {
    let (ws, _rx) = saying(words);
    let mut rt = runtime_at(ws, (1024., height));
    settle(&mut rt);
    let card = super::pane_verb_tests::rect(&rt, "terminal-slot:needs-you");
    let running = super::pane_verb_tests::rect(&rt, "terminal-slot:running");
    std::fs::remove_file(&rt.state.settings_path).ok();
    running[1] - (card[1] + card[3])
}

/// The tallest row or header between what waits and Running, where nothing stays put.
fn tallest_between(words: &str) -> f32 {
    let (ws, _rx) = saying(words);
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    let card = super::pane_verb_tests::rect(&rt, "terminal-slot:needs-you");
    let running = super::pane_verb_tests::rect(&rt, "terminal-slot:running");
    let tallest = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key.as_deref().is_some_and(|k| {
                    k.starts_with("terminal:") || k.starts_with("terminal-section-header:")
                })
                && e.rect[1] >= card[1] + card[3]
                && e.rect[1] + e.rect[3] <= running[1]
        })
        .map(|e| e.rect[3])
        .fold(0., f32::max);
    std::fs::remove_file(&rt.state.settings_path).ok();
    tallest
}

#[test]
fn a_long_list_pins_needs_you_and_running_while_each_row_between_them_fits() {
    assert_eq!(pinned_at(1200., ""), None, "the list fits");
    assert_eq!(pinned_at(600., ""), Some((true, true)));
    assert_eq!(
        pinned_at(280., ""),
        Some((false, false)),
        "too short: the whole list scrolls"
    );
    // The room between them grows with the window. With a row there whose words take two
    // lines, the list pins while that row shows whole above the list's 20 pt fade, and no
    // shorter.
    let words = "Wrote the notes for every package in the release and checked each of their links";
    let (room, tallest) = (between(600., words), tallest_between(words));
    assert_eq!(tallest, 57.);
    assert_eq!(
        pinned_at(600. - room + tallest + 20. + 2., words),
        Some((true, true))
    );
    assert_eq!(
        pinned_at(600. - room + tallest + 20. - 4., words),
        Some((false, false)),
        "the row can't show whole: the whole list scrolls"
    );
}

/// A press on a part of the list that stays put is that part's, between its rows too: it
/// never reaches a row scrolled under it.
#[test]
fn a_press_on_a_part_that_stays_put_never_reaches_a_row_under_it() {
    let (ws, rx, _base) = by_state();
    // Short enough for the list to scroll a row under what waits.
    let mut rt = runtime_at(ws, (1024., 588.));
    settle(&mut rt);
    let card = super::pane_verb_tests::rect(&rt, "terminal-waiting");
    let slot = super::pane_verb_tests::rect(&rt, "terminal-slot:needs-you");
    // In the space under what waits, over its line.
    let (x, y) = (
        card[0] + card[2] / 2.,
        (card[1] + card[3] + slot[1] + slot[3]) / 2.,
    );
    let under = |rt: &Runtime<Workspace>| {
        rt.elements()
            .into_iter()
            .find(|e| {
                !e.exiting
                    && e.key.as_deref().is_some_and(|k| k.starts_with("terminal:"))
                    && (e.rect[1]..e.rect[1] + e.rect[3]).contains(&y)
            })
            .and_then(|e| e.key)
    };
    let mut hidden = None;
    for _ in 0..80 {
        scroll_list(&mut rt, -6.);
        hidden = under(&rt);
        if hidden.is_some() {
            break;
        }
    }
    let hidden = hidden.expect("a row under the space under what waits");
    for rx in &rx {
        rx.try_iter().count();
    }
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(
        rx.iter().all(|rx| !rx
            .try_iter()
            .any(|c| matches!(c, HostCommand::Navigate { .. }))),
        "{hidden} took the press"
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}

/// The fade's solid foot takes every press over a row scrolled under it, and its gradient
/// lets each through to the row it shows.
#[test]
fn the_fades_foot_keeps_presses_from_the_row_under_it() {
    let (ws, rx, _base) = by_state();
    let mut rt = runtime_at(ws, (1024., 600.));
    settle(&mut rt);
    let foot = super::pane_verb_tests::rect(&rt, "sidebar-fade-floor");
    let fade = super::pane_verb_tests::rect(&rt, "sidebar-fade");
    let (x, y) = (foot[0] + foot[2] / 2., foot[1] + foot[3] / 2.);
    let row_at = |rt: &Runtime<Workspace>, y: f32| {
        rt.elements().into_iter().any(|e| {
            !e.exiting
                && e.key.as_deref().is_some_and(|k| k.starts_with("terminal:"))
                && (e.rect[1]..e.rect[1] + e.rect[3]).contains(&y)
        })
    };
    for _ in 0..80 {
        if row_at(&rt, y) && row_at(&rt, fade[1] + fade[3] / 2.) {
            break;
        }
        scroll_list(&mut rt, -3.);
    }
    assert!(row_at(&rt, y), "a row under the foot");
    let picked = |y: f32| {
        rt.element_at_with(x, y, rune::Pick::new().interactive(true))
            .and_then(|p| p.key().map(str::to_owned))
    };
    assert_eq!(picked(y).as_deref(), Some("sidebar-fade-floor"));
    let through = picked(fade[1] + fade[3] / 2.);
    assert!(
        through
            .as_deref()
            .is_some_and(|k| k.starts_with("terminal:")),
        "the gradient took the press: {through:?}"
    );
    for rx in &rx {
        rx.try_iter().count();
    }
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.button_down(x, y, rune::PointerButton::Middle);
    rt.button_up(x, y, rune::PointerButton::Middle);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert!(rt.state.panel.is_none(), "a menu opened");
    assert!(
        rx.iter().all(|rx| rx.try_iter().next().is_none()),
        "a row took a press"
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}

/// A header that folds or opens its section stays where it is, and nothing above it moves,
/// on every frame: Running opened from its pinned place at the foot, then Idle folded and
/// opened again in the middle of the scrolled list.
#[test]
fn a_header_stays_where_it_is_while_its_section_folds_or_opens() {
    let (mut ws, _rx, base) = by_state();
    for (i, block) in ["s-0-0", "s-1-0", "other-1-0"].into_iter().enumerate() {
        record(
            &mut ws,
            1,
            block,
            (ProgramState::Working, "Building"),
            base,
            10 + i as u64,
        );
    }
    ws.track_activity(1);
    let mut rt = runtime_at(ws, (1024., 450.));
    settle(&mut rt);
    still(&mut rt, "terminal-section-header:running", None);
    assert!(rt.state.settings.running_unfolded);
    let rect = |rt: &Runtime<Workspace>, key: &str| super::pane_verb_tests::rect(rt, key);
    assert!(
        rect(&rt, "terminal-section:running")[3] > rect(&rt, "sidebar-list")[3] / 2.,
        "Running opened long"
    );
    // From the top of the list, a little down: a header between what waits and the end
    // of the view folds and opens again, the header over it still.
    scroll_list(&mut rt, 10000.);
    scroll_list(&mut rt, -60.);
    let card = rect(&rt, "terminal-waiting");
    let list = rect(&rt, "sidebar-list");
    let (header, above) = [("idle", "done"), ("paused", "idle")]
        .into_iter()
        .map(|(h, a)| {
            (
                format!("terminal-section-header:{h}"),
                format!("terminal-section-header:{a}"),
            )
        })
        .find(|(h, a)| {
            let (h, a) = (rect(&rt, h), rect(&rt, a));
            h[1] > card[1] + card[3] + 24.
                && h[1] + h[3] < list[1] + list[3] - 24.
                && a[1] > card[1]
        })
        .expect("a header in view");
    for _ in 0..2 {
        still(&mut rt, &header, Some(&above));
        settle(&mut rt);
    }
    std::fs::remove_file(&rt.state.settings_path).ok();
}

/// Selecting a row changes its look only. Wherever the row sits, in what waits, first
/// under a section's header or a repository's label, further down a repository, under no label
/// or as a delegate its agent lists, no row, header or label of the list moves or changes size
/// on any frame, the one selected included. A terminal the list shows only while it is on
/// screen, in a folded section or folded into its agent, comes and goes with the screen; here
/// every section is open and the agent lists its delegates.
#[test]
fn selecting_a_row_moves_no_row() {
    let (mut ws, rx, _base) = by_state();
    // Done: atlas holds an agent with the delegate it opened and one more terminal, and two
    // terminals stand under no label.
    for (block, name, value) in [
        ("other-1-0", "repo", "atlas"),
        ("s-1-0", "opener", "other-1-0"),
        ("third-0-0", "repo", "atlas"),
    ] {
        report(&mut ws, 1, block, fact(name, value, 7));
    }
    ws.settings.running_unfolded = true;
    for h in 0..2 {
        *ws.hosts[h].connection.model.lock().unwrap() = ws.hosts[h].model.clone();
    }
    let mut rt = runtime_at(ws, (1024., 1400.));
    settle(&mut rt);
    click_delegates(&mut rt, &format!("1:{}", window_id("other", 1)));
    let delegate = format!("terminal:1:s:{}", window_id("s", 1));
    assert!(
        has(&rt, "terminal-waiting") && has(&rt, "terminal-repo:done:atlas") && has(&rt, &delegate)
    );
    let boxes = |rt: &Runtime<Workspace>| {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| {
                let key = e.key?;
                [
                    "terminal:",
                    "terminal-waiting",
                    "terminal-repo:",
                    "terminal-section-header:",
                    "machine:",
                ]
                .iter()
                .any(|p| key.starts_with(p))
                .then_some((key, e.rect))
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let before = boxes(&rt);
    let rows = keys(&rt, "terminal:");
    assert_eq!(rows.len(), 12, "{rows:?}");
    let mut queues = vec![std::collections::VecDeque::new(); 2];
    for row in &rows {
        // A press on the row's edge, clear of its text and its count, then the host's answer.
        let r = super::pane_verb_tests::rect(&rt, row);
        rt.pointer_down(r[0] + 2., r[1] + r[3] / 2.);
        rt.pointer_up(r[0] + 2., r[1] + r[3] / 2.);
        for _ in 0..30 {
            rt.frame(1. / 60.);
            for (h, arrived) in take_requests(&rx, &mut queues) {
                rt.update(|ws, tx| deliver(ws, h, arrived, false, tx));
            }
            assert_eq!(boxes(&rt), before, "selecting {row}");
        }
        queues
            .iter_mut()
            .for_each(std::collections::VecDeque::clear);
        let [_, host, session, window] = row.splitn(4, ':').collect::<Vec<_>>()[..] else {
            panic!("{row}");
        };
        assert!(
            rt.state
                .tab_in_front(host.parse().unwrap(), session, window),
            "{row} is on screen"
        );
    }
    std::fs::remove_file(&rt.state.settings_path).ok();
}

/// What each element paints, frame by frame, as Rune's motion gate records it.
struct Painted(rune::motion_gate::Sampler);

impl Painted {
    fn new(rt: &mut Runtime<Workspace>) -> Self {
        Painted(rune::motion_gate::Sampler::new(rt, 60.))
    }

    fn frame(&mut self, rt: &mut Runtime<Workspace>) {
        self.0.before(rt);
        let awake = rt.frame(1. / 60.);
        self.0.frame(rt, awake);
    }

    /// The fill and the text colour `key` painted on the last frame.
    fn of(&self, rt: &Runtime<Workspace>, key: &str) -> (rune::Color, rune::Color) {
        use rune::motion_gate::check::paint::{C_FILL, C_TEXT};
        let path = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
            .path;
        let rec = &self.0.rec;
        let paint = rec
            .tracks
            .iter()
            .find(|t| t.path == path)
            .and_then(|t| t.paint_at(rec.frames - 1))
            .unwrap_or_else(|| panic!("{key} painted nothing"));
        (paint.colors[C_FILL], paint.colors[C_TEXT])
    }
}

/// The rows with the fill of the terminal on screen, hover aside.
fn lit(rt: &Runtime<Workspace>) -> Vec<String> {
    let mut rows: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.fill.a > 0.)
        .filter_map(|e| e.key.filter(|k| k.starts_with("terminal:")))
        .collect();
    rows.sort();
    rows
}

/// 40 frames, each after `before` its index, with each host answering a navigation 3 frames
/// after the client asked for it: on each, `row`'s fill alpha and its title's colour.
fn lift(
    rt: &mut Runtime<Workspace>,
    painted: &mut Painted,
    rx: &[flume::Receiver<HostCommand>],
    (row, title): (&str, &str),
    mut before: impl FnMut(usize, &mut Runtime<Workspace>),
) -> Vec<(f32, [f32; 3])> {
    let mut queues = vec![std::collections::VecDeque::new(); rx.len()];
    let mut asked = Vec::new();
    let mut trace = Vec::new();
    for k in 0..40 {
        before(k, rt);
        let (due, later): (Vec<_>, Vec<_>) = asked.into_iter().partition(|(at, _)| k >= at + 3);
        asked = later;
        for (_, (h, arrived)) in due {
            rt.update(|ws, tx| deliver(ws, h, arrived, false, tx));
        }
        painted.frame(rt);
        asked.extend(take_requests(rx, &mut queues).into_iter().map(|n| (k, n)));
        let (fill, _) = painted.of(rt, row);
        let (_, text) = painted.of(rt, title);
        trace.push((fill.a, [text.r, text.g, text.b]));
    }
    trace
}

/// A hovered row the person presses keeps its lift: while its host is asked the terminal on
/// screen stays the one lit and the row keeps the hovered fill, and when the host answers the
/// fill rises to the fill of the row on screen without dropping on any frame, while a quiet
/// row's title stays in the ink the pointer lifted it to. With the pointer leaving the frame
/// after the answer, its fill never drops below the hovered one. Leaving the screen under the
/// pointer it keeps the hovered fill and ink, and away from the pointer it eases back to rest.
/// On a dark palette and on a light one.
#[test]
fn a_hovered_row_comes_on_screen_and_leaves_it_without_a_dip() {
    use crate::app::theme::{self, MIDNIGHT, list_inks, rgb};
    let light = rex_rune::chrome_theme::BUILTINS
        .iter()
        .find(|b| !b.palette.dark)
        .unwrap();
    for chrome in [
        rex_rune::settings::ChromeTheme::Midnight,
        light.chrome.clone(),
    ] {
        let (mut ws, rx, _base) = by_state();
        ws.settings.running_unfolded = true;
        ws.settings.chrome_theme = chrome;
        ws.sync_chrome(&mut rune::Tx::default());
        for host in &mut ws.hosts {
            *host.connection.model.lock().unwrap() = host.model.clone();
        }
        let mut rt = runtime_at(ws, (1024., 1000.));
        settle(&mut rt);
        let l = list_inks();
        let mut painted = Painted::new(&mut rt);
        // Running's quiet row: its title muted at rest, in ink hovered or on screen.
        let window = window_id("third", 1);
        let keys = (
            &*format!("terminal:0:third:{window}"),
            &*format!("terminal-name:0:{window}"),
        );
        let r = super::pane_verb_tests::rect(&rt, keys.0);
        let (x, y) = (r[0] + 2., r[1] + r[3] / 2.);
        let [ink, muted] = [l.ink, l.muted].map(|c| {
            let c = rgb(c);
            [c.r, c.g, c.b]
        });
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2e-3);
        let off = |a: [f32; 3]| a.iter().zip(muted).map(|(a, b)| (a - b).abs()).sum::<f32>();
        let press = |rt: &mut Runtime<Workspace>| {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        };
        let away = |rt: &mut Runtime<Workspace>| {
            rt.update(|s, tx| s.select_window(0, "s".into(), window_id("s", 0), tx))
        };
        let dark = theme::palette().dark;
        rt.pointer_move(x, y);
        for _ in 0..20 {
            painted.frame(&mut rt);
        }
        let origin = format!("terminal:0:s:{}", window_id("s", 0));
        let hovered = painted.of(&rt, keys.0).0.a;
        assert!((hovered - l.hover).abs() < 1e-3, "{hovered}");

        // Pressed under the pointer: it keeps the hover until the host answers on frame 3, the
        // terminal on screen lit meanwhile, then lights without dropping below the hover.
        let pressed = lift(&mut rt, &mut painted, &rx, keys, |k, rt| match k {
            0 => press(rt),
            1..=3 => assert_eq!(lit(rt), [origin.as_str()], "frame {k}"),
            _ => {}
        });
        assert!(rt.state.tab_in_front(0, "third", &window));
        assert!(
            pressed[..3].iter().all(|t| (t.0 - l.hover).abs() < 1e-3),
            "{pressed:?}"
        );
        for w in pressed.windows(2) {
            assert!(w[1].0 >= w[0].0 - 1e-4, "dark={dark}: {pressed:?}");
        }
        assert!((pressed.last().unwrap().0 - l.on_screen).abs() < 1e-3);
        assert!(pressed.iter().all(|t| near(t.1, ink)), "dark={dark}");

        // Another tab comes on screen while the pointer stays on the row.
        let left_hovered = lift(&mut rt, &mut painted, &rx, keys, |k, rt| {
            if k == 0 {
                away(rt)
            }
        });
        assert!(left_hovered.iter().all(|t| t.0 >= l.hover - 1e-3));
        assert!((left_hovered.last().unwrap().0 - l.hover).abs() < 1e-3);
        assert!(left_hovered.iter().all(|t| near(t.1, ink)), "dark={dark}");

        // Pressed, and the pointer leaves the frame after the host answers.
        let pressed_leaving = lift(&mut rt, &mut painted, &rx, keys, |k, rt| match k {
            0 => press(rt),
            4 => rt.pointer_move(900., 500.),
            _ => {}
        });
        assert!(pressed_leaving.iter().all(|t| t.0 >= l.hover - 1e-3));
        assert!((pressed_leaving.last().unwrap().0 - l.on_screen).abs() < 1e-3);

        // Another tab comes on screen, the pointer away: the row eases back to rest.
        let left = lift(&mut rt, &mut painted, &rx, keys, |k, rt| {
            if k == 0 {
                away(rt)
            }
        });
        for w in left.windows(2) {
            assert!(w[1].0 <= w[0].0 + 1e-4, "{left:?}");
            assert!(off(w[1].1) <= off(w[0].1) + 1e-4, "{left:?}");
        }
        assert!(left.last().unwrap().0 < 1e-3);
        assert!(near(left.last().unwrap().1, muted));
    }
    theme::set_palette(MIDNIGHT.clone());
}

/// `by_state`, with host 1's agent `other-1` holding the delegate `s-1` it opened, folded under
/// it, as the tab host 1 showed last.
fn delegate_shown_last() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx, _base) = by_state();
    for (block, name, value) in [
        ("other-1-0", "repo", "atlas"),
        ("s-1-0", "opener", "other-1-0"),
    ] {
        report(&mut ws, 1, block, fact(name, value, 7));
    }
    let m = &mut ws.hosts[1].model;
    m.selected = Some("s".into());
    m.views.get_mut("s").unwrap().active_window_id = Some(window_id("s", 1));
    m.local_tabs.clear();
    m.settle_tabs();
    for host in &mut ws.hosts {
        *host.connection.model.lock().unwrap() = host.model.clone();
    }
    (ws, rx)
}

/// Host 1 last showed the delegate its agent opened, folded under it. Going there from host
/// 0, with the list scrolled and its ends pinned, the list never lists or lights that
/// delegate and moves no row on any frame: while the host is asked, when it answers, refuses
/// or never does, and when the person presses another of its terminals meanwhile. Host 0's
/// terminal stays the one lit until the host answers; answered, the terminal pressed last is
/// the one lit, otherwise host 0's still is.
#[test]
fn going_to_another_host_never_shows_the_tab_it_showed_last() {
    use super::pane_verb_tests::rect;
    let stale = format!("terminal:1:s:{}", window_id("s", 1));
    let target = format!("terminal:1:third:{}", window_id("third", 0));
    let chained = format!("terminal:1:other:{}", window_id("other", 0));
    let origin = format!("terminal:0:s:{}", window_id("s", 0));
    let boxes = |rt: &Runtime<Workspace>| {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| {
                let key = e.key?;
                [
                    "terminal:",
                    "terminal-section-header:",
                    "sidebar-content",
                    "machine:",
                ]
                .iter()
                .any(|p| key.starts_with(p))
                .then_some((key, e.rect))
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let press = |rt: &mut Runtime<Workspace>, key: &str| {
        let r = rect(rt, key);
        rt.pointer_down(r[0] + 2., r[1] + r[3] / 2.);
        rt.pointer_up(r[0] + 2., r[1] + r[3] / 2.);
    };
    for end in ["times out", "is refused", "answers", "answers the second"] {
        let (ws, rx) = delegate_shown_last();
        let mut rt = runtime_at(ws, (1024., 500.));
        settle(&mut rt);
        scroll_list(&mut rt, -20.);
        assert!(
            rect(&rt, "sidebar-content")[1] < rect(&rt, "sidebar-list")[1],
            "scrolled"
        );
        assert_eq!(keys(&rt, "cover").len(), 2, "Needs you and Running pinned");
        let before = boxes(&rt);
        assert!(!has(&rt, &stale));
        assert_eq!(lit(&rt), [origin.as_str()]);
        press(&mut rt, &target);
        let mut queues = vec![std::collections::VecDeque::new(); 2];
        let mut asked = Vec::new();
        for k in 0..40 {
            if k == 2 && end == "answers the second" {
                press(&mut rt, &chained);
            }
            if k == 5 {
                if end == "times out" {
                    rt.update(|s, tx| {
                        s.poll_navigation(Instant::now() + Duration::from_secs(31), tx);
                    });
                } else {
                    for (h, arrived) in asked.drain(..) {
                        rt.update(|s, tx| deliver(s, h, arrived, end == "is refused", tx));
                    }
                }
            }
            rt.frame(1. / 60.);
            asked.extend(take_requests(&rx, &mut queues));
            assert!(!has(&rt, &stale), "{end}, frame {k}");
            assert_eq!(boxes(&rt), before, "{end}, frame {k}");
            let rows = lit(&rt);
            if k < 5 {
                assert_eq!(rows, [origin.as_str()], "{end}, frame {k}");
            }
            assert!(
                rows.iter()
                    .all(|r| [&target, &chained, &origin].contains(&r)),
                "{end}, frame {k}: {rows:?}"
            );
        }
        assert!(rt.state.navigation.pending.is_none(), "{end}");
        let (on, active) = match end {
            "answers" => (&target, 1),
            "answers the second" => (&chained, 1),
            _ => (&origin, 0),
        };
        assert_eq!(rt.state.active, active, "{end}");
        assert_eq!(lit(&rt), [on.as_str()], "{end}");
    }
}

/// In a workspace the list lights the tab of every slot, as before: a server's navigation
/// within the focused slot's host lights nothing else while it is on its way.
#[test]
fn a_workspace_lights_its_slots_tabs_while_a_navigation_is_on_its_way() {
    use crate::app::navigation::Visit;
    use rex_rune::slots::SplitAxis;
    let (mut ws, _rx) = super::workspaces_tests::two_hosts((1024., 700.));
    ws.set_tab_position(TabPosition::ByState);
    ws.hosts[1].model.views.insert(
        "s1".into(),
        super::workspaces_tests::view_of(&["w", "second"], 1),
    );
    let tx = &mut rune::Tx::default();
    let to = |window: &str| Visit {
        host: ws.hosts[1].id,
        session: "s1".into(),
        window: Some(window.into()),
    };
    let (w, second) = (to("w"), to("second"));
    ws.open_in_split(w, SplitAxis::Horizontal, tx);
    ws.remote_dispatch = Some(ws.hosts[1].id);
    ws.navigate_remote(second, tx);
    ws.remote_dispatch = None;
    assert!(ws.slots.in_workspace());
    assert!(
        ws.navigation
            .pending
            .as_ref()
            .is_some_and(|p| p.remote && p.dispatch_at.is_none())
    );
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    assert_eq!(lit(&rt), ["terminal:0:s0:w", "terminal:1:s1:w"]);
}

/// Text keeps to three left edges, 12, 24 and 36 from the sidebar's edge: the outer level, a
/// repository's terminals, and a delegate in a repository. Each row's fill starts 6 left of
/// its text and ends 6 in from the right edge, so it stays clear of the 1 pt guide it hangs
/// from, under its repository's name at 12 or under its agent's text at 24. Every machine's
/// icon stands on one axis, a number beside it or not, and a terminal with nothing to say is
/// one line, shorter than one that says something.
#[test]
fn the_list_keeps_three_text_edges_and_each_fill_clear_of_its_guide() {
    let (mut ws, _rx, _base) = by_state();
    for (block, name, value) in [
        ("other-1-0", "repo", "atlas"),
        ("s-1-0", "opener", "other-1-0"),
        ("third-0-0", "repo", "atlas"),
    ] {
        report(&mut ws, 1, block, fact(name, value, 7));
    }
    ws.settings.running_unfolded = true;
    let mut rt = runtime_at(ws, (1024., 1400.));
    settle(&mut rt);
    click_delegates(&mut rt, &format!("1:{}", window_id("other", 1)));
    let sidebar = super::pane_verb_tests::rect(&rt, "sidebar");
    let (x0, width) = (sidebar[0], rt.state.sidebar.width());
    let rect = |key: String| super::pane_verb_tests::rect(&rt, &key);
    // (row, text edge): a loose terminal, a repository's two, and the delegate in it.
    for (h, s, i, edge) in [
        (1, "s", 0, 12.),
        (1, "other", 1, 24.),
        (1, "third", 0, 24.),
        (1, "s", 1, 36.),
    ] {
        let id = format!("{h}:{}", window_id(s, i));
        let row = rect(format!("terminal:{h}:{s}:{}", window_id(s, i)));
        let name = rect(format!("terminal-name:{id}"));
        assert_eq!(name[0] - x0, edge, "{id}: its title");
        assert_eq!(row[0] - x0, edge - 6., "{id}: its fill");
        assert_eq!(
            row[0] + row[2] - x0,
            width - 6.,
            "{id}: its fill's right end"
        );
        if has(&rt, &format!("terminal-said:{id}")) {
            assert_eq!(rect(format!("terminal-said:{id}"))[0], name[0], "{id}");
        }
    }
    assert_eq!(rect("terminal-repo:done:atlas".into())[0] - x0 + 6., 12.);
    // The guides: atlas's under its name's first letter, the delegate's under its agent's text,
    // each clear of the fills that hang from it.
    let guide = crate::app::theme::rgb(crate::app::theme::list_inks().guide);
    let mut guides: Vec<f32> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.rect[2] == 1. && e.fill == guide)
        .map(|e| e.rect[0] - x0)
        .collect();
    guides.sort_by(f32::total_cmp);
    guides.dedup();
    assert_eq!(guides, [12., 24.]);
    // One axis for every machine's icon, numbered rows and the rows past nine alike.
    let icons: Vec<[f32; 4]> = keys(&rt, "terminal-machine:")
        .into_iter()
        .map(&rect)
        .collect();
    let numbered = keys(&rt, "terminal-jump:").len();
    assert!(
        numbered == 9 && icons.len() > numbered,
        "{numbered} of {}",
        icons.len()
    );
    assert!(
        icons
            .iter()
            .all(|r| r[0] + r[2] - x0 == width - 12. - 7. - 6.),
        "{icons:?}"
    );
    // A terminal with nothing to say is one line.
    let silent = rect(format!("terminal:1:third:{}", window_id("third", 1)));
    let says = rect(format!("terminal:0:other:{}", window_id("other", 0)));
    assert_eq!(
        (silent[3], says[3]),
        (4. + 17. + 4., 4. + 17. + 2. + 15. + 4.)
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}

/// The rows of the open sections take the numbers 1 to 9 in the list's order, what waits
/// first, each number on its title's first baseline on one right edge; Ctrl and the digit go
/// to them.
#[test]
fn the_list_numbers_its_open_rows_and_ctrl_and_a_digit_go_to_them() {
    let (ws, rx, _base) = by_state();
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    let numbers = |rt: &Runtime<Workspace>| {
        let mut jumps: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("terminal-jump:"))
            })
            .map(|e| {
                let id = e.key.unwrap()["terminal-jump:".len()..].to_owned();
                (e.rect, e.text.unwrap_or_default(), id)
            })
            .collect();
        jumps.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
        jumps
    };
    let jumps = numbers(&rt);
    let w = |h: usize, s: &str, i: usize| format!("{h}:{}", window_id(s, i));
    // Needs you's two, then Done's five and Idle's first two: eleven rows, nine numbers.
    assert_eq!(
        jumps
            .iter()
            .map(|j| (j.1.as_str(), j.2.clone()))
            .collect::<Vec<_>>(),
        [
            ("1", w(0, "other", 0)),
            ("2", w(0, "third", 0)),
            ("3", w(1, "other", 1)),
            ("4", w(1, "s", 1)),
            ("5", w(1, "third", 0)),
            ("6", w(1, "s", 0)),
            ("7", w(1, "other", 0)),
            ("8", w(0, "s", 0)),
            ("9", w(0, "s", 1)),
        ]
    );
    let header = super::pane_verb_tests::rect(&rt, "terminal-section-header:done");
    for (rect, _, id) in &jumps {
        // The right edge of the chevrons, 6 inside a header's box.
        assert_eq!(rect[0] + rect[2], header[0] + header[2] - 6., "{id}");
        let name = super::pane_verb_tests::rect(&rt, &format!("terminal-name:{id}"));
        // Inter's ascent and descent: a line's baseline is half its height and half their
        // difference times the size under its top.
        let baseline =
            |top: f32, size: f32, line: f32| top + (line + (0.96875 - 0.2421875) * size) / 2.;
        assert!(
            (baseline(rect[1], 11., 15.) - baseline(name[1], 13., 17.)).abs() < 0.01,
            "{id}: {rect:?} by {name:?}"
        );
    }
    // Ctrl 3 goes to Done's first row, on host 1.
    rx[1].try_iter().count();
    rt.update(|s, tx| {
        assert!(crate::app::actions::run(
            s,
            "client.terminal.goto",
            &json!({"index": 3}),
            tx
        ))
    });
    assert!(rx[1].try_iter().any(
        |c| matches!(c, HostCommand::Navigate { session, window, .. }
        if session == "other" && window == Some(window_id("other", 1)))
    ));
    // Done folded, its rows take no number, and Idle's and Paused's move up.
    click(&mut rt, "terminal-section-header:done");
    settle(&mut rt);
    let ids: Vec<String> = numbers(&rt).into_iter().map(|j| j.2).collect();
    assert_eq!(
        ids,
        [
            w(0, "other", 0),
            w(0, "third", 0),
            w(0, "s", 0),
            w(0, "s", 1),
            w(0, "other", 1),
            w(1, "third", 1),
        ]
    );
    // Past the last number, nothing happens.
    rx[0].try_iter().count();
    rt.update(|s, tx| {
        crate::app::actions::run(s, "client.terminal.goto", &json!({"index": 7}), tx);
    });
    assert!(
        !rx[0]
            .try_iter()
            .chain(rx[1].try_iter())
            .any(|c| matches!(c, HostCommand::Navigate { .. }))
    );
    // Ctrl and the digits 1 to 9 are bound to it, Command on a Mac.
    for (command, key) in [(false, "ctrl"), (true, "cmd")] {
        let layer = rex_rune::keymap::defaults_on(command);
        for n in 1..=9 {
            assert!(
                layer
                    .bindings
                    .iter()
                    .any(|b| b.keys == [format!("{key}+{n}")]
                        && b.action == "client.terminal.goto"
                        && b.args == Some(json!({"index": n}))),
                "{key}+{n}"
            );
        }
    }
    std::fs::remove_file(&rt.state.settings_path).ok();
}

/// A section with no terminals shows nothing, not even its header; with nothing that needs
/// the person, nothing leads the list and no line parts it.
#[test]
fn the_list_hides_its_empty_sections() {
    let (mut ws, _rx, _base) = by_state();
    // A terminal that shows no activity waits in Idle, so Idle is all there is.
    ws.settings.notifications.show_in_tabs = false;
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    assert!(has(&rt, "terminal-section-header:idle"));
    assert!(!has(&rt, "terminal-waiting") && !has(&rt, "waiting-line"));
    for gone in ["needs-you", "done", "paused", "running", "background"] {
        assert!(
            !has(&rt, &format!("terminal-section-header:{gone}")),
            "{gone}"
        );
        assert!(!has(&rt, &format!("terminal-section:{gone}")), "{gone}");
    }
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn done_lists_every_terminal_newest_first_by_its_last_update() {
    let (mut ws, _rx, base) = by_state();
    let done = |ws: &Workspace| -> Vec<String> {
        let listed = ws.terminals_by_state(base);
        let (_, rows) = listed.iter().find(|(s, _)| *s == Section::Done).unwrap();
        let ages: Vec<Duration> = rows
            .iter()
            .map(|l| l.terminal.age.unwrap().elapsed(base))
            .collect();
        assert!(ages.is_sorted(), "the order is the age's: {ages:?}");
        rows.iter()
            .map(|l| {
                format!(
                    "terminal:{}:{}:{}",
                    l.host, l.terminal.session, l.terminal.window
                )
            })
            .collect()
    };
    let key = |s: &str, i: usize| format!("terminal:1:{s}:{}", window_id(s, i));
    // An unseen finish keeps its place by age.
    ws.unseen_done.insert((ws.hosts[1].id, window_id("s", 0)));
    ws.track_activity(1);
    assert_eq!(
        done(&ws),
        [
            key("other", 1),
            key("s", 1),
            key("third", 0),
            key("s", 0),
            key("other", 0)
        ]
    );
    // A newer report moves its terminal to the top.
    record(
        &mut ws,
        1,
        "other-0-1",
        (ProgramState::Done, "Index rebuilt"),
        base,
        10,
    );
    ws.track_activity(1);
    let order = done(&ws);
    assert_eq!(order[0], key("other", 0));
    // The list draws every one of them, in that order.
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    let tops: Vec<f32> = order
        .iter()
        .map(|k| super::pane_verb_tests::rect(&rt, k)[1])
        .collect();
    assert!(tops.is_sorted(), "{tops:?}");
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn ctrl_k_finds_the_terminals_of_the_list_by_state() {
    let (ws, rx, _base) = by_state();
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    // The list has no find field and no title: Ctrl K finds.
    assert!(!has(&rt, "session-search") && !has(&rt, "terminal-search"));
    rt.update(|s, _| s.switch_or_find());
    settle(&mut rt);
    // Its rows show ages, which redraw once a minute as the Activity list's do.
    rt.update(|s, tx| {
        crate::app::poll(s, 0., tx);
    });
    let panel = rt.state.panel.as_ref().unwrap();
    assert!(matches!(panel.kind, PanelKind::Terminals));
    assert!(panel.activity_refresh.is_some());
    // Every terminal the list has, Running's folded ones too, under its sections and in its
    // order, opening on the one on screen.
    let entries = rt.state.entries();
    assert_eq!(entries.len(), 12);
    let mut groups: Vec<&str> = entries.iter().map(|e| e.group.as_str()).collect();
    groups.dedup();
    assert_eq!(groups, ["Needs you", "Done", "Idle", "Paused", "Running"]);
    let paused = entries.iter().find(|e| e.group == "Paused").unwrap();
    assert_eq!(paused.detail, "40%", "as the list says it");
    assert!(matches!(&entries[panel.selected].action,
        Intent::ActivityTab(t) if t.window == Some(window_id("s", 0))));
    // By title, by machine, by message.
    let found = |rt: &mut Runtime<Workspace>, query: &str| {
        rt.state.panel.as_mut().unwrap().inputs[0].text = query.into();
        rt.state.query_changed();
        settle(rt);
        rt.state.entries()
    };
    let title = find(&rt.state.terminals(1, Instant::now()), "third", 1)
        .name
        .clone();
    assert!(found(&mut rt, &title).iter().any(|e| e.label == title));
    let host1 = rt.state.hosts[1].id;
    let on_host1 = |entries: &[Entry]| {
        entries
            .iter()
            .filter(|e| matches!(&e.action, Intent::ActivityTab(t) if t.host == host1))
            .count()
    };
    let machine = found(&mut rt, "test-1");
    assert_eq!((on_host1(&machine), machine.len()), (6, 6));
    let message = found(&mut rt, "migration");
    assert_eq!(message.len(), 1);
    assert_eq!(message[0].group, "Needs you");
    assert!(found(&mut rt, "nothing like this").is_empty());
    // A row opens its terminal on its own host, typed and clicked as a person would.
    found(&mut rt, "");
    rt.ime(rune::Ime::Commit("migration".into()));
    settle(&mut rt);
    rx[0].try_iter().count();
    let first = rt.state.entries()[0].id.clone().unwrap();
    click(&mut rt, &format!("entry:{first}"));
    assert!(rx[0].try_iter().any(|c| {
        matches!(c, HostCommand::Navigate { session, window, .. }
            if session == "third" && window == Some(window_id("third", 0)))
    }));
    // Its key, the switcher's, opens it too, and Commands names it so.
    let ctrl_k = KeyEvent {
        key: Key::Command('k'),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    };
    let switch_row = |ws: &Workspace| {
        let commands = ws.commands();
        let row = commands.iter().find(|c| c.id == "session.switch").unwrap();
        row.entry.label.clone()
    };
    assert!(rt.state.panel.is_none());
    rt.key(ctrl_k.clone());
    settle(&mut rt);
    let open = |rt: &Runtime<Workspace>, terminals: bool| {
        rt.state.panel.as_ref().is_some_and(|p| match p.kind {
            PanelKind::Terminals => terminals,
            PanelKind::Picker(true) => !terminals,
            _ => false,
        })
    };
    assert!(open(&rt, true));
    assert_eq!(switch_row(&rt.state), "Find a terminal…");
    assert_eq!(rt.state.switch_session_help(), "Switch session");
    rt.update(|s, tx| s.close_panel(tx));
    // Sidebar keeps the session switcher and its shortcut, which its chip drops beside the
    // host filter at this width.
    rt.update(|s, _| s.set_tab_position(TabPosition::Sidebar));
    settle(&mut rt);
    assert_eq!(element_text(&rt, "session-search")[0], "Find a session");
    assert!(has(&rt, "sidebar-host-filter") && !has(&rt, "terminal-search"));
    rt.key(ctrl_k);
    settle(&mut rt);
    assert!(open(&rt, false));
    assert_eq!(switch_row(&rt.state), "Switch session…");
    assert_eq!(rt.state.switch_session_help(), "Switch session · Ctrl K");
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn the_find_field_keeps_the_keyboards_terminal_when_a_hold_ends() {
    let (mut ws, _rx, _base) = by_state();
    ws.find_terminals();
    // The keyboard picks the paused terminal, under the running one.
    let paused = ws
        .entries()
        .iter()
        .position(|e| e.group == "Paused")
        .unwrap();
    ws.select_row(paused);
    let picked = ws.entries()[paused].id.clone();
    // The run above it stopped 2 s ago, so it leaves Running with no host event to say so.
    let stop = Instant::now() - RUNNING_HOLD;
    ws.hosts[0].model.apply_block_event(
        "third",
        "third-1-0".into(),
        status(ProgramState::Done, None),
    );
    ws.track_activity_times_at(0, stop);
    ws.poll_terminal_list(stop);
    assert_ne!(ws.entries()[paused].id, picked, "the rows moved up");
    // The wake at the hold's end follows the keyboard's row, so Enter opens what is lit.
    assert!(ws.poll_terminal_list(Instant::now()).0);
    let selected = ws.panel.as_ref().unwrap().selected;
    assert_eq!(ws.entries()[selected].id, picked);
}

#[test]
fn the_list_by_state_reads_the_sessions_of_collapsed_hosts_too() {
    let (mut ws, _rx) = fixture();
    ws.settings.hosts[1].collapsed = true;
    ws.set_tab_position(TabPosition::Sidebar);
    ws.sync_prefetch();
    assert!(ws.hosts[1].prefetch.is_empty(), "a folded host in the tree");
    ws.set_tab_position(TabPosition::ByState);
    ws.sync_prefetch();
    assert_eq!(ws.hosts[1].prefetch.len(), SESSIONS.len());
    std::fs::remove_file(&ws.settings_path).ok();
}

/// Host 0's third session is its background one: its question stays in Needs you, tagged
/// Background, and its run leaves Running for Background, the list's last section, folded.
fn with_background() -> (Workspace, Vec<flume::Receiver<HostCommand>>, Instant) {
    let (mut ws, rx, base) = by_state();
    ws.hosts[0].model.sessions[2].label = BACKGROUND.into();
    (ws, rx, base)
}

#[test]
fn background_terminals_sit_folded_at_the_bottom_unless_they_need_you() {
    let (mut ws, _rx, base) = with_background();
    // Host 1's too, where it finished one and paused another.
    ws.hosts[1].model.sessions[2].label = BACKGROUND.into();
    let listed = ws.terminals_by_state(base);
    let ids = |section: Section| -> Vec<(usize, String)> {
        listed
            .iter()
            .find(|(s, _)| *s == section)
            .map(|(_, rows)| {
                rows.iter()
                    .map(|l| (l.host, l.terminal.window.clone()))
                    .collect()
            })
            .unwrap_or_default()
    };
    assert_eq!(listed.last().unwrap().0, Section::Background);
    assert_eq!(
        ids(Section::Background),
        [
            (0, window_id("third", 1)),
            (1, window_id("third", 0)),
            (1, window_id("third", 1))
        ]
    );
    assert!(ids(Section::NeedsYou).contains(&(0, window_id("third", 0))));
    assert!(!ids(Section::Running).contains(&(0, window_id("third", 1))));

    report(&mut ws, 0, "third-0-0", fact("model", "opus", 7));
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    let top = |rt: &Runtime<Workspace>, key: &str| super::pane_verb_tests::rect(rt, key)[1];
    assert!(
        top(&rt, "terminal-section-header:done") < top(&rt, "terminal-section-header:background")
            && top(&rt, "terminal-section-header:background") < top(&rt, "machine:0"),
        "Background comes last in the list, above the pinned machines"
    );
    assert_eq!(
        element_text(&rt, "terminal-section-header:background"),
        ["Background"]
    );
    // Folded: its header alone.
    let run = format!("terminal:0:third:{}", window_id("third", 1));
    assert!(!has(&rt, &run));
    // What needs the person asks its question in the card.
    let question = format!("0:{}", window_id("third", 0));
    assert_eq!(
        element_text(&rt, &format!("terminal-said:{question}")),
        ["Run the migration?"]
    );
    // Its header unfolds it, a line a terminal, saves that, and folds it again.
    click(&mut rt, "terminal-section-header:background");
    settle(&mut rt);
    assert!(has(&rt, &run));
    assert!(rt.state.settings.background_unfolded);
    let paused = format!("1:{}", window_id("third", 1));
    assert!(has(&rt, &format!("terminal-name:{paused}")));
    click(&mut rt, "terminal-section-header:background");
    settle(&mut rt);
    assert!(!has(&rt, &run));
    // Folded, it keeps the terminal on screen.
    rt.update(|s, _| {
        let m = &mut s.hosts[0].model;
        m.selected = Some("third".into());
        m.local_tabs.clear();
        m.views.get_mut("third").unwrap().active_window_id = Some(window_id("third", 1));
    });
    settle(&mut rt);
    assert!(rt.state.tab_in_front(0, "third", &window_id("third", 1)));
    assert!(has(&rt, &run));
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn a_long_list_pins_a_folded_background_with_running_above_the_machines() {
    let (mut ws, _rx, base) = with_background();
    record(
        &mut ws,
        0,
        "s-0-0",
        (ProgramState::Working, "Building"),
        base,
        30,
    );
    ws.track_activity(0);
    let mut rt = runtime_at(ws, (1024., 600.));
    settle(&mut rt);
    let tops = |rt: &Runtime<Workspace>| {
        ["done", "running", "background"]
            .map(|k| super::pane_verb_tests::rect(rt, &format!("terminal-section-header:{k}"))[1])
    };
    let before = tops(&rt);
    scroll_list(&mut rt, -10000.);
    let after = tops(&rt);
    assert!(after[0] < before[0], "the list scrolls");
    assert_eq!(after[1..], before[1..], "Running and Background stay put");
    let machines = super::pane_verb_tests::rect(&rt, "machine:0")[1];
    assert!(before[2] < machines);
    // Opened from there, Background stays where it is, and the list goes on under it.
    still(&mut rt, "terminal-section-header:background", None);
    assert!(rt.state.settings.background_unfolded);
    std::fs::remove_file(&rt.state.settings_path).ok();
}

fn entry_labels(ws: &Workspace, host: usize, session: &str, window: &str) -> Vec<(String, bool)> {
    let target = ws.tab_target(host, session, window).unwrap();
    ws.tab_entries(&target)
        .into_iter()
        .map(|e| (e.label.to_string(), e.enabled))
        .collect()
}

fn transfers(rx: &flume::Receiver<HostCommand>) -> Vec<HostCommand> {
    rx.try_iter()
        .filter(|c| {
            matches!(
                c,
                HostCommand::LayoutDrop { .. } | HostCommand::TransferToLabelledSession { .. }
            )
        })
        .collect()
}

#[test]
fn a_tab_moves_to_background_and_back_by_its_menu() {
    let (mut ws, rx, _base) = with_background();
    for h in 0..2 {
        ws.hosts[h].model.protocol.api_revision = Some(22);
        ws.hosts[h].model.connection_epoch = 7;
    }
    let mut tx = rune::Tx::default();
    // Beside the moves within its session.
    let labels = entry_labels(&ws, 0, "s", &window_id("s", 1));
    let place = labels.iter().position(|(l, _)| l == "Move to Background");
    assert_eq!(place, Some(4), "{labels:?}");
    assert!(labels[4].1);
    // From a host with a background session and from one without: its worker finds the
    // session, or makes one (`layout_drop_tests.rs`).
    for (h, rx) in rx.iter().enumerate() {
        let target = ws.tab_target(h, "s", &window_id("s", 1)).unwrap();
        ws.tab_action(target, TabAction::ToBackground, &mut tx);
        let sent = transfers(rx);
        let [
            HostCommand::TransferToLabelledSession {
                epoch: 7,
                session,
                window,
                label,
            },
        ] = &sent[..]
        else {
            panic!("host {h}: {} commands", sent.len());
        };
        assert_eq!(
            (session.as_str(), window.as_str(), label.as_str()),
            ("s", window_id("s", 1).as_str(), BACKGROUND)
        );
    }
    // In Background, Move back takes it to the session last in front on its host, else to
    // the host's first other session.
    let labels = entry_labels(&ws, 0, "third", &window_id("third", 1));
    assert!(labels.contains(&("Move back".into(), true)), "{labels:?}");
    assert!(!labels.iter().any(|(l, _)| l == "Move to Background"));
    let back = |ws: &mut Workspace, tx: &mut rune::Tx| {
        let target = ws.tab_target(0, "third", &window_id("third", 1)).unwrap();
        ws.tab_action(target, TabAction::MoveBack, tx);
        match &transfers(&rx[0])[..] {
            [HostCommand::LayoutDrop { operation, .. }] => {
                operation.wire().1["to_session_id"].clone()
            }
            sent => panic!("{} commands", sent.len()),
        }
    };
    assert_eq!(back(&mut ws, &mut tx), "s");
    let endpoint = ws.settings.hosts[0].endpoint.clone();
    ws.last_sessions.insert(endpoint.clone(), "other".into());
    assert_eq!(back(&mut ws, &mut tx), "other");
    ws.hosts[0]
        .model
        .sessions
        .retain(|s| s.session_id != "other");
    assert_eq!(
        back(&mut ws, &mut tx),
        "s",
        "a session that ended is skipped"
    );
    // Below the transfer's API revision, both wait.
    ws.hosts[0].model.protocol.api_revision = Some(21);
    let labels = entry_labels(&ws, 0, "s", &window_id("s", 1));
    assert!(labels.contains(&("Move to Background".into(), false)));
    // Top and Sidebar keep their menus.
    for position in [TabPosition::Sidebar, TabPosition::Top] {
        ws.set_tab_position(position);
        let labels = entry_labels(&ws, 0, "third", &window_id("third", 1));
        assert!(
            !labels
                .iter()
                .any(|(l, _)| l == "Move back" || l == "Move to Background"),
            "{position:?}: {labels:?}"
        );
    }
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn move_back_remembers_the_last_session_in_front_that_isnt_background() {
    let (mut ws, _rx, _base) = with_background();
    let id = ws.hosts[0].id;
    let mut tx = rune::Tx::default();
    let endpoint = ws.settings.hosts[0].endpoint.clone();
    let show = |ws: &mut Workspace, tx: &mut rune::Tx, session: &str| {
        let mut shared = ws.hosts[0].connection.model.lock().unwrap();
        *shared = ws.hosts[0].model.clone();
        shared.selected = Some(session.into());
        drop(shared);
        ws.sync_host(id, tx);
    };
    show(&mut ws, &mut tx, "other");
    assert_eq!(
        ws.last_sessions.get(&endpoint).map(String::as_str),
        Some("other")
    );
    show(&mut ws, &mut tx, "third");
    assert_eq!(
        ws.last_sessions.get(&endpoint).map(String::as_str),
        Some("other"),
        "the background session is never where a tab goes back to"
    );
    assert_eq!(ws.return_session(0), Some("other"));
    std::fs::remove_file(&ws.settings_path).ok();
}

/// The made-up terminals the list's pictures show: two machines, each running its third
/// session's work in the background, their programs' titles and folders.
fn drawn_terminals() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx, _base) = by_state();
    ws.settings.hosts[0].label = "laptop".into();
    ws.settings.hosts[1].label = "build-server".into();
    // Each host runs its third session's work in the background.
    for h in 0..2 {
        ws.hosts[h].model.sessions[2].label = BACKGROUND.into();
        ws.hosts[h].model.protocol.api_revision = Some(22);
    }
    // Every tab keeps the server's name, so its program's title shows.
    for h in 0..2 {
        for view in ws.hosts[h].model.views.values_mut() {
            view.windows[1].label = Some("Window 0000abc1".into());
        }
    }
    for (h, block, name, program, cwd) in [
        (0, "s-0-0", "Shell", "zsh", "/home/me/src/app"),
        (0, "s-1-0", "Notes", "nvim", "/home/me/notes"),
        (
            0,
            "other-0-1",
            "Run the test suite",
            "cargo",
            "/home/me/src/app",
        ),
        (0, "other-1-0", "Logs", "zsh", "/var/log"),
        (
            0,
            "third-0-0",
            "Plan the schema change",
            "claude",
            "/home/me/src/api",
        ),
        (
            0,
            "third-1-0",
            "Fix the parser",
            "claude",
            "/home/me/src/parser",
        ),
        (1, "s-0-0", "Nightly backup", "zsh", "/srv/backup"),
        (
            1,
            "s-1-0",
            "Review the release notes",
            "claude",
            "/srv/site",
        ),
        (1, "other-0-1", "Rotate the logs", "zsh", "/var/log"),
        (
            1,
            "other-1-0",
            "Rebuild the search index",
            "claude",
            "/srv/search",
        ),
        (1, "third-0-0", "Resize the images", "zsh", "/srv/media"),
        (
            1,
            "third-1-0",
            "Upload the archive",
            "rsync",
            "/srv/archive",
        ),
    ] {
        report(&mut ws, h, block, process(program, cwd));
        report(&mut ws, h, block, title(name));
    }
    // A new program clears the old one's bar.
    ws.hosts[1]
        .model
        .progress
        .insert("third-1-0".into(), TerminalProgress::Paused(Some(40)));
    ws.unseen_done
        .insert((ws.hosts[1].id, window_id("other", 1)));
    (ws, rx)
}

/// The list by state with made-up terminals, at 1024x1180 and twice the scale.
/// Run individually with REX_TEST_SNAP_DIR; real fonts must not leak into parallel tests.
#[test]
fn terminal_list_draw() {
    let Some(mut camera) = super::pane_verb_tests::Camera::new() else {
        return;
    };
    let fonts = crate::app::fonts::load("IBM Plex Mono", &[]);
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    let (mut ws, _rx) = drawn_terminals();
    let size = (1024., 1180.);
    ws.viewport = [size.0, size.1];
    let mut rt = Runtime::with_text(
        ws,
        crate::app::view,
        size,
        Env::new(true, 2.),
        rune::text::TextSystem::new(fonts.files, fonts.families),
    );
    settle(&mut rt);
    camera.snap(&mut rt, "terminal-list");
    // Background unfolded, and a tab's menu, which moves it there.
    click(&mut rt, "terminal-section-header:background");
    settle(&mut rt);
    camera.snap(&mut rt, "terminal-list-background");
    let row = format!("terminal:0:s:{}", window_id("s", 1));
    let [x, y, w, h] = super::pane_verb_tests::rect(&rt, &row);
    rt.update(|s, _| s.tab_menu(0, "s", &window_id("s", 1), (x + w * 0.6, y + h * 0.5)));
    settle(&mut rt);
    camera.snap(&mut rt, "terminal-menu");
    rt.update(|s, tx| s.close_panel(tx));
    // Its find field, with every terminal under the same sections.
    rt.update(|s, _| s.switch_or_find());
    settle(&mut rt);
    camera.snap(&mut rt, "terminal-finder");
    rt.ime(rune::Ime::Commit("logs".into()));
    settle(&mut rt);
    camera.snap(&mut rt, "terminal-finder-logs");
    rt.update(|s, tx| s.close_panel(tx));
    // The same terminals under their sessions, as the Sidebar position lists them.
    rt.update(|s, _| s.set_tab_position(TabPosition::Sidebar));
    settle(&mut rt);
    camera.snap(&mut rt, "terminal-list-sidebar");
    std::fs::remove_file(&rt.state.settings_path).ok();
}

/// What a host's connection delivers, in its order: a tab gone from its session (closed by
/// another client, or by this one), a pane whose program exited, and the end of a navigation.
#[derive(Clone, Debug)]
enum Delivery {
    Closed {
        session: String,
        window: String,
        asked: bool,
    },
    Exited {
        block: String,
    },
    Arrived {
        id: u64,
        session: String,
        window: String,
    },
}

/// Take `window` out of `session`, as Rex does: the session stays, empty or not, and its
/// active tab moves on to the next.
fn close_window(m: &mut rex_rune::connection::HostModel, session: &str, window: &str) {
    let Some(view) = m.views.get_mut(session) else {
        return;
    };
    let Some(at) = view
        .windows
        .iter()
        .position(|w| w.window_id.as_deref() == Some(window))
    else {
        return;
    };
    view.windows.remove(at);
    if view.active_window_id.as_deref() == Some(window) {
        view.active_window_id = view
            .windows
            .get(at)
            .or(view.windows.last())
            .and_then(|w| w.window_id.clone());
    }
}

/// Host `h`'s worker applies `delivery` to its model, and the client wakes for it. A
/// navigation the server `refused`, because its tab closed there, fails even while the
/// client's layout still lists the tab.
fn deliver(ws: &mut Workspace, h: usize, delivery: Delivery, refused: bool, tx: &mut rune::Tx) {
    let shared = ws.hosts[h].connection.model.clone();
    {
        let mut m = shared.lock().unwrap();
        match delivery {
            Delivery::Closed {
                session, window, ..
            } => close_window(&mut m, &session, &window),
            Delivery::Exited { block } => {
                let session = session_of(&block).to_owned();
                let tab = m.views.get_mut(&session).and_then(|v| {
                    v.windows.iter_mut().find(|w| {
                        w.layers
                            .iter()
                            .flat_map(|l| &l.blocks)
                            .any(|b| b.block_id.as_deref() == Some(block.as_str()))
                    })
                });
                if let Some(tab) = tab {
                    for layer in &mut tab.layers {
                        layer
                            .blocks
                            .retain(|b| b.block_id.as_deref() != Some(block.as_str()));
                    }
                    // A tab closes with its last pane.
                    if tab.layers.iter().all(|l| l.blocks.is_empty()) {
                        let window = tab.window_id.clone().unwrap();
                        close_window(&mut m, &session, &window);
                    }
                }
            }
            Delivery::Arrived {
                id,
                session,
                window,
            } => {
                let at = m.views.get(&session).filter(|_| !refused).and_then(|v| {
                    v.windows
                        .iter()
                        .position(|w| w.window_id.as_deref() == Some(window.as_str()))
                });
                if let Some(index) = at {
                    m.selected = Some(session.clone());
                    // As the worker's own tab choice counts it.
                    let choice_seq = m
                        .local_tabs
                        .get(&session)
                        .map_or(1, |tab| tab.choice_seq.saturating_add(1));
                    m.local_tabs.insert(
                        session,
                        rex_rune::connection::LocalTab {
                            window_id: window,
                            index,
                            choice_seq,
                        },
                    );
                }
                m.navigation_result = Some((id, at.is_some()));
            }
        }
        m.settle_tabs();
    }
    ws.sync(h, tx);
}

/// What the client asked its hosts for since the last look: the server's side of each close
/// and navigation joins its host's queue. It never closes a session.
fn take_requests(
    rx: &[flume::Receiver<HostCommand>],
    queues: &mut [std::collections::VecDeque<Delivery>],
) -> Vec<(usize, Delivery)> {
    let mut navigations = Vec::new();
    for (h, rx) in rx.iter().enumerate() {
        for command in rx.try_iter() {
            match command {
                HostCommand::Close { kind, payload, .. } => {
                    assert_eq!(
                        kind,
                        rex_rune::connection::HumanClose::Tab,
                        "only the tab the person closed"
                    );
                    queues[h].push_back(Delivery::Closed {
                        session: payload["session_id"].as_str().unwrap().into(),
                        window: payload["window_id"].as_str().unwrap().into(),
                        asked: true,
                    });
                }
                HostCommand::Navigate {
                    id,
                    session,
                    window: Some(window),
                    ..
                } => {
                    let arrived = Delivery::Arrived {
                        id,
                        session,
                        window,
                    };
                    navigations.push((h, arrived.clone()));
                    queues[h].push_back(arrived);
                }
                _ => {}
            }
        }
    }
    navigations
}

/// The person's terminal: where a navigation takes the screen, else what it shows.
fn aimed_terminal(ws: &Workspace) -> Option<Row> {
    match &ws.navigation.pending {
        Some(p) => Row::aimed(&p.visit),
        None => ws.row_on_screen(),
    }
}

fn same(a: &Row, b: &Row) -> bool {
    a.host == b.host && a.window == b.window
}

/// The row below `mine` in the list as it last stood around it, else the row above, of those
/// still listed; else the first listed.
fn row_after(mine: &Row, around: &[Row], rows: &[Row]) -> Option<Row> {
    let alive = |old: &Row| rows.iter().find(|r| same(r, old)).cloned();
    let at = around.iter().position(|r| same(r, mine));
    at.and_then(|i| {
        around[i + 1..]
            .iter()
            .find_map(alive)
            .or_else(|| around[..i].iter().rev().find_map(alive))
    })
    .or_else(|| rows.first().cloned())
}

#[test]
fn the_screen_follows_the_list_when_its_terminal_closes_in_any_order() {
    use rex_rune::settings::interface::CloseConfirm;
    let mut rng = Rng(0x0c10_5ed7_ab5e_9e11);
    // How often each case came up, so the property can't pass by never meeting one: the
    // person's terminal closed by them, by another client, by its program, and while a
    // navigation to it was under way; a move up the list, a move to the other host, runs that
    // closed every terminal, and a close the person's machine pick kept from moving the screen.
    let mut seen = [0usize; 8];
    for run in 0..150 {
        let (mut ws, rx, _base) = by_state();
        ws.settings.interface.close_confirm = CloseConfirm::Never;
        ws.settings.running_unfolded = rng.below(2) == 0;
        let mut tx = rune::Tx::default();
        let mut queues: Vec<std::collections::VecDeque<Delivery>> = vec![Default::default(); 2];
        for h in 0..2 {
            *ws.hosts[h].connection.model.lock().unwrap() = ws.hosts[h].model.clone();
            ws.sync(h, &mut tx);
        }
        take_requests(&rx, &mut queues);
        // The person's terminal, and the list as it last stood around it; none once they
        // picked a machine with nothing on screen.
        let mut mine = Some(aimed_terminal(&ws).expect("a terminal on screen"));
        let mut around = ws.shown_rows(Instant::now());
        // Tabs the servers closed whose layouts haven't reached the client yet.
        let mut closed_there: Vec<std::collections::HashSet<String>> = vec![Default::default(); 2];
        let mut steps = 0;
        let budget = 10 + rng.below(70);
        loop {
            steps += 1;
            let waiting: Vec<usize> = (0..2).filter(|h| !queues[*h].is_empty()).collect();
            let acting = steps <= budget;
            if !acting && waiting.is_empty() {
                break;
            }
            let pick = if acting { rng.below(9) } else { 8 };
            match pick {
                // Another client closes a tab, or a pane's program exits.
                0 | 1 => {
                    let h = rng.below(2);
                    let mut blocks: Vec<String> = ws.hosts[h]
                        .connection
                        .model
                        .lock()
                        .unwrap()
                        .views
                        .values()
                        .flat_map(|v| &v.windows)
                        .flat_map(|w| w.layers.iter().flat_map(|l| &l.blocks))
                        .filter_map(|b| b.block_id.clone())
                        .collect();
                    if blocks.is_empty() {
                        continue;
                    }
                    blocks.sort();
                    let block = blocks[rng.below(blocks.len())].clone();
                    queues[h].push_back(if pick == 0 {
                        let session = session_of(&block).to_owned();
                        let i: usize = block.split('-').nth(1).unwrap().parse().unwrap();
                        Delivery::Closed {
                            window: window_id(&session, i),
                            session,
                            asked: false,
                        }
                    } else {
                        Delivery::Exited { block }
                    });
                }
                // The person closes the tab on screen.
                2 => {
                    if let Some(on) = ws.row_on_screen()
                        && let Some(target) = ws.tab_target(ws.active, &on.session, &on.window)
                    {
                        ws.perform(Intent::Window(target, TabAction::Close), &mut tx);
                    }
                }
                // The person picks a row.
                3 => {
                    let rows = ws.shown_rows(Instant::now());
                    if rows.is_empty() {
                        continue;
                    }
                    let row = rows[rng.below(rows.len())].clone();
                    let index = ws.host_index(row.host).unwrap();
                    ws.select_window(index, row.session, row.window, &mut tx);
                }
                // The person picks a machine, which shows what it last showed, or nothing.
                4 => {
                    ws.activate_host(rng.below(2), &mut tx);
                    if aimed_terminal(&ws).is_none() {
                        mine = None;
                    }
                }
                // A host's next delivery, and the wake it brings.
                _ => {
                    if waiting.is_empty() {
                        continue;
                    }
                    let h = waiting[rng.below(waiting.len())];
                    let delivery = queues[h].pop_front().unwrap();
                    // The layout a close changed is read after the close, so a reply the
                    // server sent later, such as a refused navigation, can come first.
                    if let Delivery::Closed { window, .. } = &delivery
                        && !closed_there[h].contains(window)
                        && rng.below(3) == 0
                    {
                        closed_there[h].insert(window.clone());
                        queues[h].push_back(delivery);
                        continue;
                    }
                    let refused = matches!(&delivery, Delivery::Arrived { window, .. }
                        if closed_there[h].contains(window));
                    let kind = match &delivery {
                        Delivery::Closed { asked: true, .. } => 0,
                        Delivery::Closed { .. } => 1,
                        Delivery::Exited { .. } => 2,
                        Delivery::Arrived { .. } => 3,
                    };
                    let shown = ws.row_on_screen();
                    deliver(&mut ws, h, delivery, refused, &mut tx);
                    let rows = ws.shown_rows(Instant::now());
                    let jumps = take_requests(&rx, &mut queues);
                    let settled = ws.navigation.pending.is_none() || !jumps.is_empty();
                    let gone = |r: &Row| {
                        !rows.iter().any(|l| same(l, r))
                            && ws.hosts.iter().filter(|h| h.id == r.host).all(|h| {
                                !h.model
                                    .views
                                    .values()
                                    .flat_map(|v| &v.windows)
                                    .any(|w| w.window_id.as_deref() == Some(r.window.as_str()))
                            })
                    };
                    match &mine {
                        Some(mine) if gone(mine) && settled => {
                            seen[kind] += 1;
                            let expected = row_after(mine, &around, &rows);
                            match jumps.as_slice() {
                                [] => assert!(
                                    expected.is_none()
                                        || ws
                                            .row_on_screen()
                                            .zip(expected.as_ref())
                                            .is_some_and(|(on, e)| same(&on, e)),
                                    "run {run} step {steps}: {mine:?} closed, so the screen \
                                     goes to {expected:?}, not {:?}",
                                    ws.row_on_screen()
                                ),
                                [
                                    (
                                        h,
                                        Delivery::Arrived {
                                            session, window, ..
                                        },
                                    ),
                                ] => {
                                    let e = expected.as_ref().expect("a row to go to");
                                    let at = |r: &Row| around.iter().position(|a| same(a, r));
                                    seen[4] += usize::from(at(e) < at(mine));
                                    seen[5] += usize::from(e.host != mine.host);
                                    assert_eq!(
                                        (ws.hosts[*h].id, session, window),
                                        (e.host, &e.session, &e.window),
                                        "run {run} step {steps}: the row after {mine:?}"
                                    );
                                }
                                more => panic!("run {run} step {steps}: one move, not {more:?}"),
                            }
                        }
                        _ => {
                            // What the screen showed before the person's pick closed, and
                            // stayed where they put it.
                            seen[7] += usize::from(
                                shown
                                    .as_ref()
                                    .is_some_and(|s| gone(s) && Some(s) != mine.as_ref()),
                            );
                            assert!(
                                jumps.is_empty(),
                                "run {run} step {steps}: nothing of theirs closed, yet {jumps:?}"
                            );
                        }
                    }
                }
            }
            take_requests(&rx, &mut queues);
            if let Some(now) = aimed_terminal(&ws) {
                let rows = ws.shown_rows(Instant::now());
                if rows.iter().any(|r| same(r, &now)) {
                    (mine, around) = (Some(now), rows);
                }
            }
        }
        // Once every host has answered, the person is in a terminal whenever one is left,
        // unless they picked a machine with nothing on screen.
        assert!(ws.navigation.pending.is_none(), "run {run}");
        let rows = ws.shown_rows(Instant::now());
        match ws.row_on_screen() {
            Some(on) => assert!(rows.iter().any(|r| same(r, &on)), "run {run}"),
            None => assert!(
                rows.is_empty() || mine.is_none(),
                "run {run}: {rows:?} left, yet nothing on screen"
            ),
        }
        seen[6] += usize::from(rows.is_empty());
    }
    assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
}

/// Top and Sidebar keep the empty session a close leaves, with New tab and Close session, and
/// never move the screen for it.
#[test]
fn top_and_sidebar_stay_on_the_session_its_last_tab_left() {
    for position in [TabPosition::Top, TabPosition::Sidebar] {
        let (mut ws, rx) = fixture();
        ws.set_tab_position(position);
        let mut tx = rune::Tx::default();
        let mut queues: Vec<std::collections::VecDeque<Delivery>> = vec![Default::default(); 2];
        for h in 0..2 {
            *ws.hosts[h].connection.model.lock().unwrap() = ws.hosts[h].model.clone();
            ws.sync(h, &mut tx);
        }
        for i in 0..2 {
            let closed = Delivery::Closed {
                session: "s".into(),
                window: window_id("s", i),
                asked: false,
            };
            deliver(&mut ws, 0, closed, false, &mut tx);
        }
        assert!(take_requests(&rx, &mut queues).is_empty(), "{position:?}");
        assert_eq!(ws.hosts[0].model.selected.as_deref(), Some("s"));
        assert!(ws.model().window().is_none(), "{position:?}");
    }
}

/// The terminal on screen that moves, to Background or back, leaves the screen to the row
/// below it, as its close would, before its host moves it. Another terminal's move leaves the
/// screen alone.
#[test]
fn a_move_leaves_the_screen_to_the_next_row() {
    let setup = || {
        let (mut ws, rx, _base) = with_background();
        for h in 0..2 {
            ws.hosts[h].model.protocol.api_revision = Some(22);
            ws.hosts[h].model.connection_epoch = 7;
        }
        (ws, rx, rune::Tx::default())
    };
    let aimed = |ws: &Workspace| {
        ws.navigation
            .pending
            .as_ref()
            .and_then(|p| Row::aimed(&p.visit))
    };
    // The terminal on screen, and the row below it, else above.
    let below = |ws: &Workspace| {
        let on = ws.row_on_screen().expect("a terminal on screen");
        let rows = ws.shown_rows(Instant::now());
        let at = rows.iter().position(|r| *r == on).unwrap();
        let next = rows.get(at + 1).unwrap_or_else(|| &rows[at - 1]).clone();
        (on, next)
    };
    // To Background.
    let (mut ws, rx, mut tx) = setup();
    let (on, next) = below(&ws);
    let target = ws.tab_target(0, &on.session, &on.window).unwrap();
    ws.tab_action(target, TabAction::ToBackground, &mut tx);
    assert_eq!(aimed(&ws), Some(next));
    assert!(matches!(
        &transfers(&rx[0])[..],
        [HostCommand::TransferToLabelledSession { window, .. }] if *window == on.window
    ));
    // Another terminal goes: the screen stays.
    let (mut ws, rx, mut tx) = setup();
    let other = ws
        .shown_rows(Instant::now())
        .into_iter()
        .find(|r| r.host == ws.hosts[0].id && r.window != on.window)
        .unwrap();
    let target = ws.tab_target(0, &other.session, &other.window).unwrap();
    ws.tab_action(target, TabAction::ToBackground, &mut tx);
    assert!(ws.navigation.pending.is_none());
    assert_eq!(transfers(&rx[0]).len(), 1);
    // Back out of Background, the list's last row, so the screen goes up.
    let (mut ws, rx, mut tx) = setup();
    let m = &mut ws.hosts[0].model;
    m.selected = Some("third".into());
    m.local_tabs.clear();
    m.views.get_mut("third").unwrap().active_window_id = Some(window_id("third", 1));
    let (on, next) = below(&ws);
    assert_eq!(on.window, window_id("third", 1));
    let target = ws.tab_target(0, "third", &on.window).unwrap();
    ws.tab_action(target, TabAction::MoveBack, &mut tx);
    assert_eq!(aimed(&ws), Some(next));
    assert!(matches!(
        &transfers(&rx[0])[..],
        [HostCommand::LayoutDrop { .. }]
    ));
}

/// When the person's only terminal moves out of the session on screen, as with Move back, the
/// screen waits while the move looks like a close, and follows it to the session its host lists
/// it in.
#[test]
fn the_only_terminal_is_followed_out_of_the_session_on_screen() {
    let (mut ws, rx, _base) = with_background();
    let mut tx = rune::Tx::default();
    ws.hosts[1].model.connected = false;
    let on = window_id("s", 0);
    let shared = ws.hosts[0].connection.model.clone();
    {
        let mut m = ws.hosts[0].model.clone();
        for (session, view) in m.views.iter_mut() {
            view.windows
                .retain(|w| session == "s" && w.window_id.as_ref() == Some(&on));
        }
        *shared.lock().unwrap() = m;
    }
    ws.sync(0, &mut tx);
    assert_eq!(ws.shown_rows(Instant::now()).len(), 1);
    assert_eq!(ws.row_on_screen().map(|r| r.window), Some(on.clone()));
    // It leaves "s", and its new session doesn't list it yet.
    let tab = {
        let mut m = shared.lock().unwrap();
        let view = m.views.get_mut("s").unwrap();
        let tab = view.windows.remove(0);
        view.active_window_id = None;
        m.settle_tabs();
        tab
    };
    ws.sync(0, &mut tx);
    assert!(ws.navigation.pending.is_none());
    assert_eq!(ws.row_on_screen(), None);
    // Its new session lists it: the screen goes there.
    shared
        .lock()
        .unwrap()
        .views
        .get_mut("third")
        .unwrap()
        .windows
        .push(tab);
    rx[0].try_iter().for_each(drop);
    ws.sync(0, &mut tx);
    let sent: Vec<HostCommand> = rx[0].try_iter().collect();
    assert!(
        sent.iter().any(|c| matches!(
            c,
            HostCommand::Navigate { session, window: Some(w), .. }
                if session == "third" && *w == on
        )),
        "{} commands, none to it",
        sent.len()
    );
}

/// The made-up output of host `h`'s pane `block` in a run: a few lines that some searches
/// find and others don't.
fn shown_text(rng: &mut Rng) -> String {
    const LINES: [&str; 10] = [
        "$ cargo build --release",
        "error: disk full",
        "   Compiling demo v0.1.0",
        "deploy ok in 41s",
        "warning: unused import",
        "All tests passed",
        "ERROR 503 from upstream",
        "rsync done, 12 files",
        "Zürich 4°C, light rain",
        "the error is gone now",
    ];
    (0..rng.below(6))
        .map(|_| LINES[rng.below(LINES.len())])
        .collect::<Vec<_>>()
        .join("\n")
}

/// The terminal panes of host `h`'s tab `window` of `session`, in layout order.
fn tab_panes(ws: &Workspace, h: usize, session: &str, window: &str) -> Vec<String> {
    ws.hosts[h]
        .model
        .views
        .get(session)
        .into_iter()
        .flat_map(|v| &v.windows)
        .filter(|w| w.window_id.as_deref() == Some(window))
        .flat_map(|w| w.layers.iter().flat_map(|l| &l.blocks))
        .filter_map(|b| b.block_id.clone())
        .collect()
}

/// Whether a terminal the list finds by its name (`lit`) or else by its machine or message
/// also shows the search in a pane that was read.
fn named_and_shown(
    ws: &Workspace,
    shown: &std::collections::HashMap<(usize, String), String>,
    lit: bool,
) -> bool {
    let folded = ws.query().to_ascii_lowercase();
    folded.chars().count() >= crate::app::terminal_search::MIN_QUERY
        && ws.entries().iter().any(|e| match &e.action {
            Intent::ActivityTab(t) if e.highlights.is_empty() != lit => {
                ws.host_index(t.host).is_some_and(|h| {
                    let m = &ws.hosts[h].model;
                    tab_panes(ws, h, &t.session, t.window.as_deref().unwrap_or_default())
                        .iter()
                        .any(|b| {
                            m.texts.read.contains_key(b)
                                && shown[&(h, b.clone())]
                                    .to_ascii_lowercase()
                                    .contains(&folded)
                        })
                })
            }
            _ => false,
        })
}

/// The matching lines Find a terminal lists, as (host, tab, pane, line), after checking each
/// against what its pane shows and the search typed, and the list against what was read.
fn checked_lines(
    ws: &Workspace,
    shown: &std::collections::HashMap<(usize, String), String>,
) -> Vec<(usize, String, String, String)> {
    use crate::app::terminal_search::{GROUP, MIN_QUERY};
    let entries = ws.entries();
    let query = ws.query();
    let folded = query.to_ascii_lowercase();
    let holds = |text: &str| text.to_ascii_lowercase().contains(&folded);
    let id = ws.panel.as_ref().unwrap().text_reads.as_ref().map(|r| r.id);
    let listed = ws.terminals_by_state(Instant::now());
    let first = entries
        .iter()
        .position(|e| e.text_match.is_some())
        .unwrap_or(entries.len());
    let mut lines = Vec::new();
    for entry in &entries[first..] {
        assert_eq!(entry.group, GROUP, "the lines follow the names");
        let Intent::TerminalText(target) = &entry.action else {
            panic!("a line runs its own intent: {:?}", entry.action)
        };
        assert!(query.chars().count() >= MIN_QUERY);
        assert_eq!(target.needle, query, "a line of the search typed last");
        let h = ws.host_index(target.tab.host).unwrap();
        let m = &ws.hosts[h].model;
        assert!(m.connected && Some(m.texts.id) == id, "read for this list");
        assert!(
            listed.iter().flat_map(|(_, rows)| rows).any(|l| l.host == h
                && l.terminal.session == target.tab.session
                && Some(&l.terminal.window) == target.tab.window.as_ref()),
            "a terminal the list holds"
        );
        let window = target.tab.window.as_deref().unwrap();
        assert!(tab_panes(ws, h, &target.tab.session, window).contains(&target.block));
        let newest = shown[&(h, target.block.clone())]
            .lines()
            .rev()
            .find(|l| holds(l))
            .expect("the pane shows the search");
        let line = &entry.text_match.as_ref().unwrap().line;
        assert_eq!(
            line.text,
            newest.trim_start(),
            "its newest line with the search"
        );
        assert!(!line.marks.is_empty());
        lines.push((
            h,
            window.to_owned(),
            target.block.clone(),
            line.text.clone(),
        ));
    }
    // Every terminal of the list whose read pane shows the search, once, at its first such
    // pane, in the list's order, unless its name matched (lit letters) and lists it.
    let named: Vec<(usize, String)> = entries[..first]
        .iter()
        .filter(|e| !e.highlights.is_empty())
        .filter_map(|e| match &e.action {
            Intent::ActivityTab(t) => Some((ws.host_index(t.host)?, t.window.clone()?)),
            _ => None,
        })
        .collect();
    let mut expected = Vec::new();
    for l in listed.iter().flat_map(|(_, rows)| rows) {
        let m = &ws.hosts[l.host].model;
        if query.chars().count() < MIN_QUERY
            || !m.connected
            || Some(m.texts.id) != id
            || named.contains(&(l.host, l.terminal.window.clone()))
        {
            continue;
        }
        let pane = tab_panes(ws, l.host, &l.terminal.session, &l.terminal.window)
            .into_iter()
            .find(|b| m.texts.read.contains_key(b) && holds(&shown[&(l.host, b.clone())]));
        if let Some(pane) = pane {
            expected.push((l.host, l.terminal.window.clone(), pane));
        }
    }
    let found: Vec<_> = lines
        .iter()
        .map(|(h, w, b, _)| (*h, w.clone(), b.clone()))
        .collect();
    assert_eq!(found, expected);
    lines
}

#[test]
fn find_a_terminal_lists_the_lines_of_what_it_read_for_the_search_typed_in_any_order() {
    use crate::app::terminal_search::MIN_QUERY;
    use rex_rune::{connection::texts::Texts, terminal_text::Text};
    use std::collections::{HashMap, HashSet};
    let mut rng = Rng(0x5ea7_c4ed_1157_0b0e);
    // How often each case came up, so the property can't pass by never meeting one: a line
    // listed, a key typed while reads were out, a pane closed before its read answered, a
    // machine dropped mid-read, a list closed mid-read, a run that ended with lines, a
    // terminal whose name and text both match, and one whose message and text both match.
    let mut seen = [0usize; 8];
    const SEARCHES: [&str; 7] = ["error", "ok", "Zü", "TESTS", "rsync done", "xyz", "build"];
    for _ in 0..200 {
        let (mut ws, rx, _base) = by_state();
        let mut tx = rune::Tx::default();
        let mut shown = HashMap::new();
        for h in 0..2 {
            for s in SESSIONS {
                for i in 0..2 {
                    for b in panes(s, i) {
                        shown.insert((h, b), shown_text(&mut rng));
                    }
                }
            }
            *ws.hosts[h].connection.model.lock().unwrap() = ws.hosts[h].model.clone();
            ws.sync(h, &mut tx);
        }
        ws.find_terminals();
        // What each host's worker is still reading for the search it was last asked.
        let mut reading: Vec<Vec<String>> = vec![Vec::new(); 2];
        let mut typed = String::new();
        let mut aim = SEARCHES[rng.below(SEARCHES.len())];
        let budget = 10 + rng.below(80);
        let mut step = 0;
        loop {
            step += 1;
            let acting = step <= budget;
            let busy = (0..2).any(|h| !rx[h].is_empty() || !reading[h].is_empty());
            if !acting && !busy {
                break;
            }
            let h = rng.below(2);
            let shared = ws.hosts[h].connection.model.clone();
            match if acting {
                rng.below(12)
            } else {
                4 + rng.below(5)
            } {
                // The person types toward a search, or takes a letter back.
                0..=2 => {
                    if typed.len() < aim.len() && aim.starts_with(typed.as_str()) {
                        typed.push(aim[typed.len()..].chars().next().unwrap());
                    } else if typed == aim {
                        aim = SEARCHES[rng.below(SEARCHES.len())];
                        continue;
                    } else {
                        typed.pop();
                    }
                    if reading.iter().any(|r| !r.is_empty()) {
                        seen[1] += 1;
                    }
                    ws.panel.as_mut().unwrap().inputs[0].text = typed.clone();
                    ws.query_changed();
                }
                3 => {
                    typed.pop();
                    ws.panel.as_mut().unwrap().inputs[0].text = typed.clone();
                    ws.query_changed();
                }
                // A worker takes the commands sent to it: a dropped connection loses them.
                4 | 5 => {
                    for command in rx[h].try_iter() {
                        let mut m = shared.lock().unwrap();
                        match command {
                            // More for the same search, or a new search in place of the
                            // last; each pane is read once per search.
                            HostCommand::ReadTexts { id, blocks } if m.connected => {
                                if m.texts.id != id {
                                    m.texts = Texts {
                                        id,
                                        ..Default::default()
                                    };
                                    reading[h].clear();
                                }
                                let t = &mut m.texts;
                                for (_, block) in blocks {
                                    if !t.read.contains_key(&block)
                                        && !t.failed.contains(&block)
                                        && t.reading.insert(block.clone())
                                    {
                                        reading[h].push(block);
                                    }
                                }
                            }
                            HostCommand::StopTexts if m.connected => {
                                m.texts = Texts::default();
                                reading[h].clear();
                            }
                            _ => {}
                        }
                    }
                    ws.sync(h, &mut tx);
                }
                // A read answers: the pane's text, or a failure for a pane gone meanwhile.
                6..=8 => {
                    if reading[h].is_empty() {
                        continue;
                    }
                    let at = rng.below(reading[h].len());
                    let block = reading[h].remove(at);
                    {
                        let mut m = shared.lock().unwrap();
                        let open = m
                            .views
                            .values()
                            .flat_map(|v| &v.windows)
                            .flat_map(|w| w.layers.iter().flat_map(|l| &l.blocks))
                            .any(|b| b.block_id.as_deref() == Some(block.as_str()));
                        if m.texts.reading.remove(&block) {
                            if open {
                                let text = Text::new(shown[&(h, block.clone())].clone());
                                m.texts.read.insert(block, std::sync::Arc::new(text));
                            } else {
                                seen[2] += 1;
                                m.texts.failed.insert(block);
                            }
                        }
                    }
                    ws.sync(h, &mut tx);
                }
                // A pane's program exits, and its tab closes with its last pane.
                9 => {
                    let mut blocks: Vec<String> = shared
                        .lock()
                        .unwrap()
                        .views
                        .values()
                        .flat_map(|v| &v.windows)
                        .flat_map(|w| w.layers.iter().flat_map(|l| &l.blocks))
                        .filter_map(|b| b.block_id.clone())
                        .collect();
                    if blocks.is_empty() {
                        continue;
                    }
                    blocks.sort();
                    let block = blocks[rng.below(blocks.len())].clone();
                    deliver(&mut ws, h, Delivery::Exited { block }, false, &mut tx);
                }
                // A machine drops, which ends its reads, or comes back.
                10 => {
                    {
                        let mut m = shared.lock().unwrap();
                        if m.connected && !reading[h].is_empty() {
                            seen[3] += 1;
                        }
                        m.connected = !m.connected;
                        m.activity_epoch += 1;
                        m.texts = Texts::default();
                        reading[h].clear();
                    }
                    ws.sync(h, &mut tx);
                }
                // The person closes the list and opens it again.
                _ => {
                    if reading.iter().any(|r| !r.is_empty()) {
                        seen[4] += 1;
                    }
                    ws.close_panel(&mut tx);
                    ws.find_terminals();
                    typed.clear();
                }
            }
            if !checked_lines(&ws, &shown).is_empty() {
                seen[0] += 1;
            }
            if named_and_shown(&ws, &shown, true) {
                seen[6] += 1;
            }
            if named_and_shown(&ws, &shown, false) {
                seen[7] += 1;
            }
        }
        // Every read ended: the list says nothing is being read, and while it searches, each
        // connected machine read every pane the list holds there, also after it came back.
        assert!(!ws.text_reading());
        assert!(
            ws.text_coverage()
                .is_none_or(|c| c.ends_with("couldn't be read.")),
        );
        let id = ws.panel.as_ref().unwrap().text_reads.as_ref().map(|r| r.id);
        for l in ws
            .terminals_by_state(Instant::now())
            .iter()
            .flat_map(|(_, rows)| rows)
        {
            let m = &ws.hosts[l.host].model;
            if m.connected && id.is_some() && typed.chars().count() >= MIN_QUERY {
                assert_eq!(Some(m.texts.id), id, "the machine reads for this list");
                let panes = tab_panes(&ws, l.host, &l.terminal.session, &l.terminal.window);
                assert!(panes.iter().all(|b| m.texts.read.contains_key(b)));
            }
        }
        let open: HashSet<_> = (0..2).filter(|h| ws.hosts[*h].model.connected).collect();
        if !checked_lines(&ws, &shown).is_empty() && !open.is_empty() {
            seen[5] += 1;
        }
    }
    assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
}

#[test]
fn a_pane_that_comes_after_the_search_started_is_read_too() {
    let (mut ws, rx, _base) = by_state();
    let mut tx = rune::Tx::default();
    for h in 0..2 {
        *ws.hosts[h].connection.model.lock().unwrap() = ws.hosts[h].model.clone();
        ws.sync(h, &mut tx);
    }
    ws.find_terminals();
    ws.panel.as_mut().unwrap().inputs[0].text = "disk".into();
    ws.query_changed();
    let asked = |rx: &flume::Receiver<HostCommand>| -> Vec<String> {
        rx.try_iter()
            .filter_map(|command| match command {
                HostCommand::ReadTexts { blocks, .. } => Some(blocks),
                _ => None,
            })
            .flatten()
            .map(|(_, block)| block)
            .collect()
    };
    assert!(asked(&rx[0]).contains(&"s-0-0".to_owned()));
    {
        let mut m = ws.hosts[0].connection.model.lock().unwrap();
        let window = &mut m.views.get_mut("s").unwrap().windows[0];
        let mut split = window.layers[0].blocks[0].clone();
        split.block_id = Some("s-0-9".into());
        window.layers[0].blocks.push(split);
    }
    ws.sync(0, &mut tx);
    assert_eq!(asked(&rx[0]), ["s-0-9"]);
}

/// Find a terminal on host 0 with a search whose line was read in "other"'s first tab, behind
/// its focused pane, and Enter pressed on that line.
fn enter_on_a_matching_line() -> (
    Workspace,
    Vec<flume::Receiver<HostCommand>>,
    Vec<std::collections::VecDeque<Delivery>>,
    rune::Tx,
) {
    use rex_rune::{connection::texts::Texts, terminal_text::Text};
    let (mut ws, rx, _base) = by_state();
    let mut tx = rune::Tx::default();
    let queues: Vec<std::collections::VecDeque<Delivery>> = vec![Default::default(); 2];
    for h in 0..2 {
        *ws.hosts[h].connection.model.lock().unwrap() = ws.hosts[h].model.clone();
        ws.sync(h, &mut tx);
    }
    ws.find_terminals();
    ws.panel.as_mut().unwrap().inputs[0].text = "disk FULL".into();
    ws.query_changed();
    let id = ws
        .panel
        .as_ref()
        .unwrap()
        .text_reads
        .as_ref()
        .expect("reads out")
        .id;
    ws.hosts[0].connection.model.lock().unwrap().texts = Texts {
        id,
        read: [(
            "other-0-0".to_owned(),
            std::sync::Arc::new(Text::new("error: disk full\n$ df -h".into())),
        )]
        .into(),
        ..Default::default()
    };
    ws.sync(0, &mut tx);
    let entries = ws.entries();
    let at = entries.iter().position(|e| e.text_match.is_some()).unwrap();
    assert_eq!(
        entries[at].text_match.as_ref().unwrap().line.text,
        "error: disk full"
    );
    ws.select_row(at);
    ws.submit(&mut tx);
    assert!(ws.panel.is_none());
    (ws, rx, queues, tx)
}

/// The pane focus requests sent to host 0.
fn focus_requests(rx: &[flume::Receiver<HostCommand>]) -> Vec<Value> {
    rx[0]
        .try_iter()
        .filter_map(|c| match c {
            HostCommand::Request { method, payload } if method == "session.focus_block" => {
                Some(payload["block_id"].clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn enter_on_a_matching_line_opens_its_terminal_and_its_find_bar_on_the_search() {
    use rex_rune::connection::{Command, Connection, TerminalSender};
    let (mut ws, rx, mut queues, mut tx) = enter_on_a_matching_line();
    let shared = ws.hosts[0].connection.model.clone();
    for (_, delivery) in take_requests(&rx, &mut queues) {
        deliver(&mut ws, 0, delivery, false, &mut tx);
    }
    // On screen: the pane is asked to take the focus, once.
    assert!(!ws.poll_pending_find(Instant::now(), &mut tx));
    assert!(!ws.poll_pending_find(Instant::now(), &mut tx));
    assert_eq!(focus_requests(&rx), [json!("other-0-0")]);
    {
        let mut m = shared.lock().unwrap();
        let view = m.views.get_mut("other").unwrap();
        view.windows[0].focused_block_id = Some("other-0-0".into());
    }
    ws.sync(0, &mut tx);
    // Its terminal comes: the find bar opens on the search, which takes it to the match.
    assert!(!ws.poll_pending_find(Instant::now(), &mut tx));
    let (sender, sent) = flume::unbounded();
    let connection = Connection {
        model: Default::default(),
        commands: TerminalSender::new(sender, "other".into(), "other-0-0".into()),
        wake: flume::unbounded().1,
    };
    let key = ws.term_key("other-0-0");
    ws.terminals
        .insert(key.clone(), crate::app::term::Term::new(connection));
    assert!(ws.poll_pending_find(Instant::now(), &mut tx));
    let search = ws.terminals[&key].search.as_ref().unwrap();
    assert_eq!((search.text.as_str(), search.focused), ("disk FULL", true));
    // The search starts over, so it selects the newest match even if it was open already.
    let searches: Vec<_> = sent
        .try_iter()
        .filter_map(|c| match c {
            HostCommand::Terminal {
                command: Command::Search(needle),
                ..
            } => Some(needle),
            _ => None,
        })
        .collect();
    assert_eq!(searches, ["", "disk FULL"]);
    assert!(ws.pending_find.is_none(), "once");
}

#[test]
fn a_matching_line_opens_no_find_bar_once_the_person_went_elsewhere() {
    let (mut ws, rx, mut queues, mut tx) = enter_on_a_matching_line();
    // Another tab is picked before the line's tab is on screen.
    ws.select_window(0, "s".into(), window_id("s", 0), &mut tx);
    for (_, delivery) in take_requests(&rx, &mut queues) {
        deliver(&mut ws, 0, delivery, false, &mut tx);
    }
    assert!(!ws.poll_pending_find(Instant::now(), &mut tx));
    assert!(ws.pending_find.is_none());
    assert_eq!(focus_requests(&rx), Vec::<Value>::new());
}

/// Both hosts by state, where two agents wait for an answer: host 1's first "other" tab asks
/// for a permission in its split's back pane, newer than the question in its pane in front,
/// and host 0's first "third" tab asks a question. Host 0's failed tests also need the
/// person, but wait for no answer.
fn two_waiting() -> (Workspace, Vec<flume::Receiver<HostCommand>>, rune::Tx) {
    let (mut ws, rx, base) = by_state();
    let mut tx = rune::Tx::default();
    for (block, message, ago) in [
        ("other-0-0", "Allow the edit?", 120),
        ("other-0-1", "Which branch?", 600),
    ] {
        record(
            &mut ws,
            1,
            block,
            (ProgramState::Blocked, message),
            base,
            ago,
        );
    }
    for (h, block, kind) in [
        (1, "other-0-0", BlockedKind::Permission),
        (1, "other-0-1", BlockedKind::Question),
        (0, "third-0-0", BlockedKind::Question),
    ] {
        let records = ws.hosts[h].model.activity.get_mut(block).unwrap();
        records.values_mut().for_each(|r| r.kind = Some(kind));
        ws.track_activity(h);
    }
    for h in 0..2 {
        *ws.hosts[h].connection.model.lock().unwrap() = ws.hosts[h].model.clone();
        ws.sync(h, &mut tx);
    }
    (ws, rx, tx)
}

/// What the client asked host `h` for since the last look: the tabs it went to and the panes
/// it focused. It never types into a terminal.
fn asked_of(rx: &flume::Receiver<HostCommand>) -> (Vec<(String, String)>, Vec<Value>) {
    let (mut tabs, mut panes) = (Vec::new(), Vec::new());
    for command in rx.try_iter() {
        match command {
            HostCommand::Navigate {
                session,
                window: Some(window),
                ..
            } => tabs.push((session, window)),
            HostCommand::Request { method, payload } if method == "session.focus_block" => {
                panes.push(payload["block_id"].clone())
            }
            HostCommand::Terminal { .. } => panic!("no input"),
            _ => {}
        }
    }
    (tabs, panes)
}

/// The tab a navigation is on its way to.
fn heading_to(ws: &Workspace) -> Option<(crate::app::workspace::HostId, String)> {
    let visit = &ws.navigation.pending.as_ref()?.visit;
    Some((visit.host, visit.window.clone()?))
}

#[test]
fn next_waiting_agent_goes_through_every_host_in_the_lists_order_to_the_waiting_pane() {
    let (ws, rx, _tx) = two_waiting();
    let (h0, h1) = (ws.hosts[0].id, ws.hosts[1].id);
    let waiting: Vec<_> = ws
        .terminals_by_state(Instant::now())
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .filter(|l| l.terminal.waiting())
        .map(|l| (l.host, l.terminal.window))
        .collect();
    assert_eq!(
        waiting,
        [(1, window_id("other", 0)), (0, window_id("third", 0))],
        "Needs you's order, without the failed tests"
    );
    let mut rt = runtime(ws);
    rt.frame(1. / 60.);
    // From a terminal outside the list: its first, on host 1. Repeats while it settles go on
    // from there, and wrap.
    ctrl_shift(&mut rt, 'j');
    assert_eq!(heading_to(&rt.state), Some((h1, window_id("other", 0))));
    ctrl_shift(&mut rt, 'j');
    assert_eq!(heading_to(&rt.state), Some((h0, window_id("third", 0))));
    ctrl_shift(&mut rt, 'j');
    assert_eq!(heading_to(&rt.state), Some((h1, window_id("other", 0))));
    assert_eq!(asked_of(&rx[0]), (vec![], vec![]));
    assert_eq!(asked_of(&rx[1]), (vec![], vec![]), "settling");
    // Only where the keys stopped is asked for.
    rt.update(|s, tx| {
        s.poll_navigation(Instant::now() + Duration::from_millis(200), tx);
    });
    let (tabs, panes) = asked_of(&rx[1]);
    assert_eq!(tabs, [("other".to_owned(), window_id("other", 0))]);
    assert!(panes.is_empty() && asked_of(&rx[0]) == (vec![], vec![]));
    let arrived = Delivery::Arrived {
        id: rt.state.navigation.pending.as_ref().unwrap().id,
        session: "other".into(),
        window: window_id("other", 0),
    };
    rt.update(|s, tx| deliver(s, 1, arrived, false, tx));
    assert_eq!(rt.state.active, 1);
    // On screen, the pane whose question the row shows takes the focus, once: the newer one,
    // behind the pane in front that waits too.
    rt.update(|s, tx| {
        assert!(!s.poll_pending_find(Instant::now(), tx));
        assert!(!s.poll_pending_find(Instant::now(), tx));
    });
    assert_eq!(asked_of(&rx[1]), (vec![], vec![json!("other-0-0")]));
    // While the only waiting tab, on screen, takes the focus, a repeat asks for nothing again.
    let third = crate::app::tabs::TabTarget {
        host: 0,
        session: "third".into(),
        window: window_id("third", 0),
        name: String::new(),
    };
    rt.update(|s, _| {
        s.set_tab_muted(&third, true);
    });
    ctrl_shift(&mut rt, 'j');
    rt.update(|s, tx| {
        assert!(s.navigation.pending.is_none());
        assert!(!s.poll_pending_find(Instant::now(), tx));
        s.set_tab_muted(&third, false);
    });
    assert_eq!(asked_of(&rx[1]), (vec![], vec![]));
    rt.update(|s, tx| {
        let shared = s.hosts[1].connection.model.clone();
        let mut m = shared.lock().unwrap();
        m.views.get_mut("other").unwrap().windows[0].focused_block_id = Some("other-0-0".into());
        drop(m);
        s.sync(1, tx);
        assert!(s.poll_pending_find(Instant::now(), tx));
        assert!(s.pending_find.is_none());
    });
    // From there, the next: back on host 0, whose one pane already has the focus.
    ctrl_shift(&mut rt, 'j');
    assert_eq!(heading_to(&rt.state), Some((h0, window_id("third", 0))));
    rt.update(|s, tx| {
        s.poll_navigation(Instant::now() + Duration::from_millis(200), tx);
    });
    let (tabs, _) = asked_of(&rx[0]);
    assert_eq!(tabs, [("third".to_owned(), window_id("third", 0))]);
    let arrived = Delivery::Arrived {
        id: rt.state.navigation.pending.as_ref().unwrap().id,
        session: "third".into(),
        window: window_id("third", 0),
    };
    rt.update(|s, tx| {
        deliver(s, 0, arrived, false, tx);
        assert!(s.poll_pending_find(Instant::now(), tx));
    });
    assert_eq!(rt.state.active, 0);
    assert_eq!(asked_of(&rx[0]), (vec![], vec![]));
    assert!(rt.state.pending_find.is_none());
}

#[test]
fn next_waiting_agent_passes_over_what_waits_for_no_answer() {
    let (mut ws, rx, mut tx) = two_waiting();
    let press = |ws: &mut Workspace, tx: &mut rune::Tx| {
        assert!(crate::app::actions::run(
            ws,
            crate::app::actions::NEXT_WAITING,
            &Value::Null,
            tx
        ));
    };
    // A bell, a failed run, a finish, a run or a pause is not an agent waiting; nor is a muted
    // one, or one on a host that went offline.
    let rung = (ws.hosts[1].id, window_id("s", 1));
    ws.unseen_bells.insert(rung.clone());
    ws.hosts[1].model.connected = false;
    let third = crate::app::tabs::TabTarget {
        host: 0,
        session: "third".into(),
        window: window_id("third", 0),
        name: String::new(),
    };
    ws.set_tab_muted(&third, true);
    let listed = ws.terminals_by_state(Instant::now());
    assert_eq!(listed[0].0, Section::NeedsYou);
    assert!(
        listed
            .iter()
            .flat_map(|(_, r)| r)
            .all(|l| !l.terminal.waiting())
    );
    press(&mut ws, &mut tx);
    assert!(ws.navigation.pending.is_none() && ws.pending_find.is_none());
    assert_eq!(asked_of(&rx[0]), (vec![], vec![]));
    // A bell under Needs you is still not an agent waiting.
    ws.hosts[1].model.connected = true;
    let bell = ws
        .terminals_by_state(Instant::now())
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .find(|l| (ws.hosts[l.host].id, l.terminal.window.clone()) == rung)
        .unwrap();
    assert_eq!(
        (bell.terminal.section, bell.terminal.waiting()),
        (Section::NeedsYou, false)
    );
    // The one left waiting, when on screen, keeps the screen.
    ws.hosts[1].model.connected = false;
    ws.set_tab_muted(&third, false);
    press(&mut ws, &mut tx);
    assert_eq!(
        heading_to(&ws),
        Some((ws.hosts[0].id, window_id("third", 0)))
    );
    ws.navigation.cancel();
    ws.pending_find = None;
    {
        let m = &mut ws.hosts[0].model;
        m.selected = Some("third".into());
        m.views.get_mut("third").unwrap().active_window_id = Some(window_id("third", 0));
        m.settle_tabs();
    }
    assert_eq!(
        ws.row_on_screen().map(|r| r.window),
        Some(window_id("third", 0))
    );
    press(&mut ws, &mut tx);
    assert!(ws.navigation.pending.is_none());
    assert!(
        ws.pending_find.is_some(),
        "its waiting pane takes the focus"
    );
}

/// The list's rows as it shows them: each section, then its rows' hosts and windows.
fn listed_rows(ws: &Workspace) -> Vec<(Section, Vec<(usize, String)>)> {
    ws.terminals_by_state(Instant::now())
        .into_iter()
        .map(|(section, rows)| {
            let rows = rows
                .into_iter()
                .map(|l| (l.host, l.terminal.window))
                .collect();
            (section, rows)
        })
        .collect()
}

/// A double-click on a row opens its rename form, whose switch highlights the terminal on
/// Save. A highlighted terminal keeps its section, its place and its jump number, one that
/// waits stays in Needs you, and only the highlighted rows and the row on screen have a fill.
/// The highlight outlives a relaunch, and Highlight tab in Commands, unbound and only for the
/// person at this computer, turns it off for the terminal on screen.
#[test]
fn a_highlighted_terminal_stands_out_where_it_is() {
    use crate::app::theme::{list_inks, rgb};
    let (ws, rx, _base) = by_state();
    let before = listed_rows(&ws);
    let mut rt = runtime_at(ws, (1024., 1200.));
    // The one that waits follows its program's title: its form opens empty, and Save still
    // highlights it.
    let waiting_window = window_id("third", 0);
    for w in &mut rt.state.hosts[0]
        .model
        .views
        .get_mut("third")
        .unwrap()
        .windows
    {
        if w.window_id.as_deref() == Some(&waiting_window) {
            w.label = None;
        }
    }
    settle(&mut rt);
    let jumps = |rt: &Runtime<Workspace>| {
        keys(rt, "terminal-jump:")
            .into_iter()
            .map(|k| (element_text(rt, &k), k))
            .collect::<Vec<_>>()
    };
    let numbers = jumps(&rt);
    let waiting = (0, "third", window_id("third", 0));
    let done = (1, "other", window_id("other", 1));
    for (host, session, window) in [&waiting, &done] {
        let row = format!("terminal:{host}:{session}:{window}");
        let r = super::pane_verb_tests::rect(&rt, &row);
        let (x, y) = (r[0] + 2., r[1] + r[3] / 2.);
        for _ in 0..2 {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        }
        settle(&mut rt);
        let panel = rt.state.panel.as_ref().expect("the rename form");
        assert!(
            matches!(&panel.kind, PanelKind::Form(Form::RenameWindow(id)) if id == window),
            "{row}"
        );
        assert!(!panel.highlight && has(&rt, "highlight-tab"));
        assert_eq!(panel.inputs[0].text.is_empty(), *window == waiting_window);
        click(&mut rt, "highlight-tab");
        click(&mut rt, "save-form");
        settle(&mut rt);
        assert!(rt.state.tab_highlighted(*host, window), "{row}");
        // The name stayed as it was, so Save asks nothing of the host: a rename made
        // elsewhere meanwhile stands.
        let sent = super::requests(&rx[*host]);
        assert!(
            sent.iter()
                .all(|(method, ..)| method != "session.set_window_label"),
            "{row}: {sent:?}"
        );
    }
    assert_eq!(listed_rows(&rt.state), before, "no row moved");
    assert_eq!(jumps(&rt), numbers, "every number stayed");
    let waits = rt
        .state
        .terminals_by_state(Instant::now())
        .into_iter()
        .find(|(section, _)| *section == Section::NeedsYou)
        .unwrap()
        .1;
    assert!(
        waits
            .iter()
            .any(|l| l.terminal.window == waiting.2 && l.terminal.highlighted),
        "what waits stays in Needs you, highlighted there"
    );
    let l = list_inks();
    let drawn = |rt: &Runtime<Workspace>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
    };
    for (host, session, window) in [&waiting, &done] {
        let row = format!("terminal:{host}:{session}:{window}");
        let row = drawn(&rt, &row).unwrap();
        assert!(
            [l.highlighted.fill, l.highlighted.on]
                .map(rgb)
                .contains(&row.fill),
            "{:?}: {:?}",
            row.key,
            row.fill
        );
    }
    let lit_rows = lit(&rt);
    assert_eq!(
        lit_rows.len(),
        3,
        "two highlights and the row on screen: {lit_rows:?}"
    );

    // A second launch remembers them.
    let again = super::relaunch(&rt.state);
    assert!(again.tab_highlighted(0, &waiting.2) && again.tab_highlighted(1, &done.2));

    // Commands offers it for the terminal on screen, without a key, while the sidebar lists
    // terminals by state.
    let action = crate::app::actions::HIGHLIGHT_TAB;
    let spec = crate::app::actions::find(action).unwrap();
    assert!(matches!(
        spec.remote(),
        crate::app::actions::Remote::Never(_)
    ));
    assert!(rt.state.shortcut_chords(action, &Value::Null).is_empty());
    let row = |ws: &Workspace| {
        ws.commands()
            .into_iter()
            .find(|row| row.id == "tab.highlight")
            .map(|row| row.entry.label)
    };
    std::fs::remove_file(&rt.state.settings_path).ok();
    let (mut ws, _rx, _base) = by_state();
    let on_screen = ws.active_tab().unwrap();
    assert_eq!(row(&ws).as_deref(), Some("Highlight tab"));
    let mut tx = rune::Tx::default();
    crate::app::actions::run(&mut ws, action, &Value::Null, &mut tx);
    assert!(ws.tab_highlighted(on_screen.host, &on_screen.window));
    assert_eq!(row(&ws).as_deref(), Some("Unhighlight tab"));
    crate::app::actions::run(&mut ws, action, &Value::Null, &mut tx);
    assert!(!ws.tab_highlighted(on_screen.host, &on_screen.window));
    // The toolbar's tabs show no highlight, so there the row waits, and the key says why.
    ws.set_tab_position(TabPosition::Top);
    let waits = ws
        .commands()
        .into_iter()
        .find(|row| row.id == "tab.highlight")
        .unwrap();
    assert!(!waits.entry.enabled);
    crate::app::actions::run(&mut ws, action, &Value::Null, &mut tx);
    assert!(!ws.tab_highlighted(on_screen.host, &on_screen.window));
    std::fs::remove_file(&ws.settings_path).ok();
}

/// A highlight lasts until its terminal closes: a layout that no longer lists it, or a session
/// the connected host no longer lists. Offline, the host's list says nothing. A terminal that
/// moves to another session keeps it, also in the gap between the source's layout and the
/// destination's when this client moved it.
#[test]
fn a_highlight_lasts_until_its_terminal_closes() {
    let (mut ws, _rx, _base) = by_state();
    let mut tx = rune::Tx::default();
    for (session, i) in [("s", 1), ("other", 1), ("third", 1)] {
        let target = ws.tab_target(0, session, &window_id(session, i)).unwrap();
        assert!(ws.set_tab_highlighted(&target, true));
    }
    let take = |ws: &mut Workspace, session: &str, window: &str| {
        let view = ws.hosts[0].model.views.get_mut(session).unwrap();
        let at = view
            .windows
            .iter()
            .position(|w| w.window_id.as_deref() == Some(window))
            .unwrap();
        view.windows.remove(at)
    };
    // Moved by this client: the source's layout comes first, the destination's after it.
    let moved = window_id("s", 1);
    let id = ws.hosts[0].id;
    ws.moving_tabs.insert((id, moved.clone()), "s".into());
    // The host may answer something else first, its source's layout still listing the tab.
    ws.sync_tabs(0, &mut tx);
    assert!(ws.moving_tabs.contains_key(&(id, moved.clone())));
    let tab = take(&mut ws, "s", &moved);
    ws.sync_tabs(0, &mut tx);
    assert!(ws.tab_highlighted(0, &moved), "a move is not a close");
    ws.hosts[0]
        .model
        .views
        .get_mut("other")
        .unwrap()
        .windows
        .push(tab);
    ws.sync_tabs(0, &mut tx);
    assert!(ws.tab_highlighted(0, &moved) && ws.moving_tabs.is_empty());
    // Closed: no layout lists it any more.
    take(&mut ws, "other", &moved);
    ws.sync_tabs(0, &mut tx);
    assert!(!ws.tab_highlighted(0, &moved));
    assert!(ws.tab_highlighted(0, &window_id("other", 1)));
    // Offline, nothing ended; connected without its session, the session ended.
    let third = window_id("third", 1);
    ws.hosts[0].model.connected = false;
    ws.hosts[0].model.views.remove("third");
    ws.hosts[0]
        .model
        .sessions
        .retain(|s| s.session_id != "third");
    ws.sync_tabs(0, &mut tx);
    assert!(ws.tab_highlighted(0, &third));
    ws.hosts[0].model.connected = true;
    ws.sync_tabs(0, &mut tx);
    assert!(!ws.tab_highlighted(0, &third));
    // Host 1's tabs share the windows' IDs; their marks were never these.
    assert!(!ws.tab_highlighted(1, &window_id("other", 1)));
    let saved = rex_rune::settings::Settings::load(&ws.settings_path).unwrap();
    let windows: Vec<_> = saved
        .highlighted_tabs
        .iter()
        .map(|m| m.window.as_str())
        .collect();
    assert_eq!(windows, [window_id("other", 1)]);
    std::fs::remove_file(&ws.settings_path).ok();
}

/// The list by state with two terminals highlighted, one of them waiting for you: on the dark
/// palette and on a light one, 200 pt wide, overflowing with Running and Background open, and
/// the rename form with its switch. Run individually with REX_TEST_SNAP_DIR.
#[test]
fn highlighted_terminals_draw() {
    let Some(mut camera) = super::pane_verb_tests::Camera::new() else {
        return;
    };
    let fonts = crate::app::fonts::load("IBM Plex Mono", &[]);
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    let light = rex_rune::chrome_theme::BUILTINS
        .iter()
        .find(|b| !b.palette.dark)
        .unwrap()
        .chrome
        .clone();
    let dark = rex_rune::settings::ChromeTheme::default();
    for (name, chrome, width, height, open) in [
        ("dark", dark.clone(), 256., 1180., false),
        ("light", light, 256., 1180., false),
        ("narrow", dark.clone(), 200., 1180., false),
        ("busy", dark, 256., 560., true),
    ] {
        let (mut ws, _rx) = drawn_terminals();
        ws.settings.chrome_theme = chrome;
        ws.sync_chrome(&mut rune::Tx::default());
        ws.sidebar = rune_kit::PaneState::new(236.)
            .range(200., 360.)
            .with_width(width);
        ws.settings.running_unfolded = open;
        ws.settings.background_unfolded = open;
        // Busy also highlights the terminal on screen.
        let on_screen = (name == "busy").then_some((0, "s", 0));
        for (host, session, i) in [(0, "third", 0), (1, "other", 1)]
            .into_iter()
            .chain(on_screen)
        {
            let target = ws
                .tab_target(host, session, &window_id(session, i))
                .unwrap();
            ws.set_tab_highlighted(&target, true);
        }
        let size = (1024., height);
        ws.viewport = [size.0, size.1];
        let mut rt = Runtime::with_text(
            ws,
            crate::app::view,
            size,
            Env::new(true, 2.),
            rune::text::TextSystem::new(fonts.files, fonts.families),
        );
        settle(&mut rt);
        camera.snap(&mut rt, &format!("highlight-{name}"));
        if name == "dark" {
            let target = rt
                .state
                .tab_target(1, "other", &window_id("other", 1))
                .unwrap();
            rt.update(|s, tx| s.perform(Intent::Window(target, TabAction::Rename), tx));
            settle(&mut rt);
            camera.snap(&mut rt, "highlight-rename");
        }
        std::fs::remove_file(&rt.state.settings_path).ok();
    }
}
