//! Every terminal of every session, opened or not, with its name, folder, program, state and
//! how long it has been in that state.
use super::*;
use crate::app::terminals::{State, Terminal};
use rex_rune::connection::activity::{
    self, BlockEvent, BlockedKind, ProgramState, StatusRecord, time::Age,
};
use serde_json::{Value, json};
use std::time::Instant;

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
    activity::parse_process(&json!({"foreground":{"pid":7,"name":program,"cwd":cwd},
        "home":"/home/me"}))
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
    let quiet = find(&terminals, "other", 0);
    assert_eq!(quiet.name, "Window 0000abc0");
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
            let event = match rng.below(5) {
                0 => title(&format!("{pane} title {n}")),
                1 => process(&format!("tool{n}"), &format!("/home/me/{pane}/{n}")),
                2 => BlockEvent::StatusRemoved {
                    ids: vec![String::new()],
                },
                _ => status(states[rng.below(states.len())], None),
            };
            (pane, event)
        })
        .collect()
}

/// What the terminals show, with whether each knows its age and how, but not the clock
/// readings, which are taken at different times.
fn shown(ws: &Workspace, h: usize) -> Vec<(Terminal, Option<bool>)> {
    ws.terminals(h, Instant::now())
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
/// stated after what its panes reported last; never an unseen Done in front.
fn check(ws: &Workspace, run: usize) {
    for h in 0..2 {
        let model = &ws.hosts[h].model;
        let terminals = ws.terminals(h, Instant::now());
        assert_eq!(terminals.len(), SESSIONS.len() * 2, "run {run}");
        for (n, t) in terminals.iter().enumerate() {
            let (session, i) = (SESSIONS[n / 2], n % 2);
            assert_eq!(t.window, window_id(session, i), "run {run}");
            let front = panes(session, i).pop().unwrap();
            let front = &front;
            let name = match (i, model.title(front)) {
                (0, Some(title)) => title.to_owned(),
                (0, None) => format!("Window 0000abc{i}"),
                _ => "Build".into(),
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
                .flat_map(|r| r.values().map(|r| r.state))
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
        }
    }
}
