//! Every terminal of every session, opened or not, with its name, folder, program, state and
//! how long it has been in that state.
use super::*;
#[path = "../own_tests/block_panes.rs"]
mod block_pane_tests;
#[path = "list_tabs_tests.rs"]
mod list_tabs_tests;
#[path = "../project_tests.rs"]
mod project_tests;
#[path = "../server_usage_tests.rs"]
mod server_usage_tests;
#[path = "../snooze_tests.rs"]
mod snooze_tests;
#[path = "../own_tests/steady_rows.rs"]
mod steady_rows;
#[path = "../own_tests/tab_names.rs"]
mod tab_names;
#[path = "../terminal_search/topics_tests.rs"]
mod topics_tests;
#[cfg(target_os = "linux")]
#[path = "../voice_task_tests.rs"]
mod voice_task_tests;
#[path = "../own_tests/watching.rs"]
mod watching;
use crate::app::list_tabs::ListTab;
use crate::app::panel::Entry;
use crate::app::tabs::TabAction;
use crate::app::terminal_list::{Group, Row};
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
    // Most shells here do nothing, and their rows are what the tests look at.
    ws.settings.idle_open = true;
    // And every section with its heading, which a short window has under All.
    ws.terminal_list.tab = ListTab::All;
    let receivers = (0..2).map(|h| capture_host(&mut ws, h)).collect();
    for (h, machine) in ws.hosts.iter_mut().enumerate() {
        let m = &mut machine.model;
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

/// The results of host `h` came while the person looked elsewhere, so they are in Ready.
fn unread(ws: &mut Workspace, h: usize) {
    let id = ws.hosts[h].id;
    let model = &ws.hosts[h].model;
    for window in model.views.values().flat_map(|view| &view.windows) {
        if crate::app::activity::blocks(window).any(|b| model.done(b).is_some()) {
            ws.unseen_done
                .insert((id, window.window_id.clone().unwrap()));
        }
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
fn running_omits_the_program_spinner_but_preserves_personal_labels_and_other_states() {
    let (mut ws, _rx) = fixture();
    let block = "s-0-0";
    let label = "⠋ Check search";
    report(&mut ws, 0, block, title(label));
    let row = |ws: &Workspace| find(&ws.terminals(0, Instant::now()), "s", 0).name.clone();
    assert_eq!(row(&ws), label);
    report(&mut ws, 0, block, status(ProgramState::Working, None));
    for frame in "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏".chars() {
        report(&mut ws, 0, block, title(&format!("{frame} Check search")));
        assert_eq!(row(&ws), "Check search");
    }
    report(&mut ws, 0, block, title("⠏"));
    assert_eq!(row(&ws), "⠏");
    report(&mut ws, 0, block, title(label));
    ws.hosts[0].model.views.get_mut("s").unwrap().windows[0].label = Some(label.into());
    assert_eq!(row(&ws), label);
}

#[test]
fn a_named_tab_shows_only_the_current_programs_topic() {
    let (mut ws, _rx, now) = by_state();
    let block = "other-1-0";
    let topic = |ws: &Workspace| {
        find(&ws.terminals(1, now), "other", 1)
            .description()
            .map(str::to_owned)
    };
    report(&mut ws, 1, block, process("fish", "/home/me/Work/editor"));
    report(&mut ws, 1, block, title("~/W/editor"));
    assert_eq!(topic(&ws), None);
    report(&mut ws, 1, block, process("codex", "/home/me/Work/editor"));
    report(&mut ws, 1, block, fact("model", "default", 7));
    for placeholder in ["me@host:~/Work", "default", "⠋ Build | editor"] {
        report(&mut ws, 1, block, title(placeholder));
        assert_eq!(topic(&ws), None);
    }
    report(&mut ws, 1, block, title("Files | Recent"));
    assert_eq!(topic(&ws).as_deref(), Some("Files | Recent"));
    report(&mut ws, 1, block, fact("repo", "tools/editor", 7));
    report(&mut ws, 1, block, title("⠦ Fix tab width | editor"));
    assert_eq!(topic(&ws).as_deref(), Some("Fix tab width"));
    assert_eq!(ws.terminal_entries("Fix tab width")[0].label, "Build");

    let target = ws.tab_target(1, "other", &window_id("other", 1)).unwrap();
    ws.set_tab_muted(&target, true);
    assert_eq!(topic(&ws), None);
    ws.set_tab_muted(&target, false);
    report(&mut ws, 1, block, fact("title", "Edit files", 7));
    ws.set_tab_muted(&target, true);
    assert_eq!(topic(&ws).as_deref(), Some("Edit files"));
    ws.set_tab_muted(&target, false);
    report(&mut ws, 1, block, process_as(8, "sh", "/home/me"));
    assert_eq!(topic(&ws), None);
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn descriptions_have_room_for_two_lines_under_the_title() {
    let (mut ws, _rx, now) = by_state();
    report(&mut ws, 1, "other-1-0", title("⠦ Fix tab width | editor"));
    report(&mut ws, 1, "other-1-0", fact("repo", "editor", 7));
    let short = window_id("other", 1);
    let long = window_id("third", 0);
    record(
        &mut ws,
        0,
        "third-0-0",
        (
            ProgramState::Blocked,
            "Check the changes to the file and confirm the publication for tomorrow.",
        ),
        now,
        20,
    );
    report(&mut ws, 0, "third-0-0", title("A lower priority title"));
    let mut rt = runtime_at(ws, (1024., 900.));
    settle(&mut rt);
    let rect = |key: &str| super::pane_verb_tests::rect(&rt, key);
    let rows = [
        (1, "other", short, "Fix tab width"),
        (0, "third", long, "Check the changes"),
    ]
    .map(|(h, session, w, expected)| {
        let key = format!("terminal-topic:{h}:{w}");
        let text = element_text(&rt, &key);
        assert!(text[0].starts_with(expected), "{text:?}");
        let card = rect(&format!("terminal:{h}:{session}:{w}"));
        let title = rect(&format!("terminal-name:{h}:{w}"));
        let icon = rect(&format!("terminal-project:{h}:{w}"));
        let topic = rect(&key);
        assert!(icon[0] + icon[2] < title[0]);
        assert_eq!(title[0], topic[0]);
        assert!((icon[1] + icon[3] / 2. - title[1] - title[3] / 2.).abs() < 0.5);
        assert!(topic[1] + topic[3] <= card[1] + card[3]);
        card[3]
    });
    assert_eq!(rows, [60., 60.]);
}

#[test]
fn a_shared_work_folder_keeps_task_initials_and_saved_icons_distinct() {
    let (mut ws, _rx, now) = by_state();
    let message = "✅ Tickets and hotel details are saved.";
    for (i, label) in ["Home: lighting", "Personal: travel"]
        .into_iter()
        .enumerate()
    {
        let block = panes("other", i).pop().unwrap();
        ws.hosts[1].model.views.get_mut("other").unwrap().windows[i].label = Some(label.into());
        report(&mut ws, 1, &block, process("codex", "/home/me/Work"));
        record(&mut ws, 1, &block, (ProgramState::Done, message), now, 10);
    }
    unread(&mut ws, 1);
    let mut rt = runtime_at(ws, (1024., 1000.));
    settle(&mut rt);
    let key = |i| format!("terminal-project:1:{}", window_id("other", i));
    let detail = format!("terminal-topic:1:{}", window_id("other", 1));
    assert_eq!(element_text(&rt, &key(0)), ["H"]);
    assert_eq!(element_text(&rt, &key(1)), ["P"]);
    assert_eq!(
        element_text(&rt, &detail),
        ["Tickets and hotel details are saved."]
    );
    assert_eq!(
        find(&rt.state.terminals(1, now), "other", 1).description(),
        Some(message)
    );
    click(&mut rt, &key(1));
    settle(&mut rt);
    assert!(element_text(&rt, "dialog").contains(&"Personal".into()));
    click(&mut rt, "hue:Violet");
    click(&mut rt, "icon-save");
    settle(&mut rt);
    assert_eq!(element_text(&rt, &key(1)), ["P"]);
    click(&mut rt, &key(1));
    settle(&mut rt);
    click(&mut rt, "shape:layers");
    click(&mut rt, "icon-save");
    settle(&mut rt);
    assert_eq!(element_text(&rt, &key(0)), ["H"]);
    assert!(element_text(&rt, &key(1)).is_empty());
    click(&mut rt, "terminal-section-header:ready");
    settle(&mut rt);
    assert!(!has(&rt, &detail));
    assert_eq!(element_text(&rt, &key(0)), ["H"]);
    assert!(has(&rt, &key(1)));

    // A repository named after the group has separate artwork.
    rt.update(|s, _| report(s, 1, "other-1-0", fact("repo", "personal", 7)));
    settle(&mut rt);
    assert_eq!(element_text(&rt, &key(1)), ["P"]);
    std::fs::remove_file(&rt.state.settings_path).ok();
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
    // A result read back on connecting came while this client was away.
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
    let kept = std::mem::take(&mut ws.settings.results_read);
    ws.track_activity(0);
    assert_eq!(
        state(&ws, "third", 0),
        State::Done { unseen: false },
        "a host that is new here has no news"
    );
    ws.settings.results_read = kept;
    ws.track_activity(0);
    let terminals = ws.terminals(0, Instant::now());
    let away = find(&terminals, "third", 0);
    assert_eq!(away.state, State::Done { unseen: true });
    assert!(away.age.is_some_and(|a| a.reported));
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

/// Puts pane `pane` of the tab with two panes in front.
fn focus(ws: &mut Workspace, h: usize, pane: usize) {
    let view = ws.hosts[h].model.views.get_mut("other").unwrap();
    view.windows[0].focused_block_id = Some(panes("other", 0)[pane].clone());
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
                if rng.below(3) == 0 {
                    focus(&mut ws, rng.below(2), rng.below(2));
                }
                if rng.below(4) == 0 {
                    check(&ws, run);
                }
            }
            for h in 0..2 {
                focus(&mut ws, h, run % 2);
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
        let age = |l: &crate::app::terminals::Listed| {
            l.terminal.age.map_or(Duration::MAX, |a| a.elapsed(now))
        };
        let (asking, others): (Vec<_>, Vec<_>) = rows.iter().partition(|l| l.terminal.waiting());
        assert!(
            asking.iter().rev().is_sorted_by_key(|l| age(l)),
            "run {run}: the oldest question first"
        );
        assert!(
            others.iter().is_sorted_by_key(|l| age(l)),
            "run {run}: newest first in {section:?}"
        );
        assert!(
            rows.iter().map(|l| !l.terminal.waiting()).is_sorted(),
            "run {run}: questions before trouble"
        );
        // The random script's opener values are never real block IDs.
        assert!(rows.iter().all(|r| r.terminal.facts.opener.is_none()));
    }
    for h in 0..2 {
        let model = &ws.hosts[h].model;
        let terminals = ws.terminals(h, now);
        assert_eq!(terminals.len(), SESSIONS.len() * 2, "run {run}");
        for (n, t) in terminals.iter().enumerate() {
            let (session, i) = (SESSIONS[n / 2], n % 2);
            assert_eq!(t.window, window_id(session, i), "run {run}");
            // Facts only from the program in front now, or one it runs under; they say
            // nothing about the state.
            let live_in = |block: &str, slot: &str| {
                let chain = model.foreground.get(block);
                (model.activity.get(block))
                    .and_then(|r| r.get(&format!("{}/{slot}", activity::FACTS)))
                    .filter(|r| r.owner.zip(chain).is_none_or(|(o, c)| c.contains(&o)))
                    .and_then(|r| r.title.clone())
            };
            // A tab goes by the pane in front, or by its agent when that pane has none.
            let agent = |b: &String| live_in(b, "model").or(live_in(b, "repo")).is_some();
            let mut panes = panes(session, i);
            let focused = model.views[session].windows[i].focused_block_id.clone();
            panes.sort_by_key(|b| (!agent(b), Some(b) != focused.as_ref()));
            let front = &panes[0];
            let live = |slot: &str| live_in(front, slot);
            let own = match (i, model.title(front)) {
                (0, title) => title.map(str::to_owned),
                _ => Some("Build".to_owned()),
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
            let fold = panes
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
                Section::Running => {
                    !matches!(t.state, State::NeedsYou(_) | State::Error)
                        && (t.state == State::Working || t.running || held)
                }
                Section::Ready => t.state == State::Done { unseen: true } && !held,
                Section::Idle => {
                    matches!(t.state, State::Done { unseen: false } | State::Idle) && !held
                }
                Section::Tools | Section::Watching | Section::Snoozed => false, // None is in this run.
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
        .entry(block.into())
        .or_default()
        .insert(String::new(), record);
}

/// Both hosts listed by state. Host 0, the one on screen, has a question, an error, a run and
/// three plain shells; host 1 has five finished terminals and a paused one.
fn by_state() -> (Workspace, Vec<flume::Receiver<HostCommand>>, Instant) {
    let (mut ws, rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    ws.settings.running_open = true;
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
            (Section::NeedsYou, vec![w(0, "third", 0), w(0, "other", 0)]),
            (Section::Ready, vec![w(1, "third", 1)]),
            (Section::Running, vec![w(0, "third", 1)]),
            (
                Section::Idle,
                vec![
                    w(1, "other", 1),
                    w(1, "s", 1),
                    w(1, "third", 0),
                    w(1, "s", 0),
                    w(1, "other", 0),
                    w(0, "s", 0),
                    w(0, "s", 1),
                    w(0, "other", 1),
                ]
            ),
        ]
    );
    assert_eq!(
        listed[0].1[0].terminal.message.as_deref(),
        Some("Run the migration?")
    );
    // A paused bar says Paused, also while its program reports Working, and doesn't run.
    ws.hosts[0]
        .model
        .progress
        .insert("third-1-0".into(), TerminalProgress::Paused(Some(70)));
    ws.track_activity(0);
    let paused = find(&ws.terminals(0, base), "third", 1).clone();
    assert_eq!(paused.state, State::Working);
    assert_eq!((paused.section, paused.running), (Section::Ready, false));
    ws.hosts[0].model.progress.remove("third-1-0");
    ws.track_activity(0);
    // A terminal that shows no activity, muted or with activity in tabs off, waits in Idle.
    ws.settings.notifications.show_in_tabs = false;
    let quiet = ws.terminals_by_state(base);
    assert_eq!(quiet.len(), 1);
    assert_eq!((quiet[0].0, quiet[0].1.len()), (Section::Ready, 12));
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
    assert_eq!(section(&ws, stop + RUNNING_HOLD), Section::Ready);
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
        Section::Ready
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

fn delegates_at(rt: &Runtime<Workspace>, id: &str) -> (f32, f32) {
    let r = super::pane_verb_tests::rect(rt, &format!("terminal-helpers:{id}"));
    (r[0] + r[2] / 2., r[1] + r[3] / 2.)
}
fn click_delegates(rt: &mut Runtime<Workspace>, id: &str) {
    let (x, y) = delegates_at(rt, id);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn the_grid_groups_by_attention_and_keeps_the_selected_tab_visible() {
    let (ws, rx, _base) = by_state();
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    assert!(!has(&rt, "tab-track"), "the tabs left the toolbar");
    assert!(keys(&rt, "sidebar-tab:").is_empty(), "no session tree");
    let top = |rt: &Runtime<Workspace>, key: &str| super::pane_verb_tests::rect(rt, key)[1];
    let heads = ["needs-you", "ready", "running"]
        .map(|k| top(&rt, &format!("terminal-section-header:{k}")));
    assert!(heads.is_sorted());
    assert!(keys(&rt, "machine:").is_empty());
    assert_eq!(keys(&rt, "terminal:").len(), 12);
    assert!(keys(&rt, "terminal-said:").is_empty());
    let run = format!("terminal:0:third:{}", window_id("third", 1));
    assert!(has(&rt, &run));
    click(&mut rt, "terminal-section-header:running");
    settle(&mut rt);
    assert!(!has(&rt, &run));
    assert!(!rt.state.settings.running_open);
    let saved: Value =
        serde_json::from_slice(&std::fs::read(&rt.state.settings_path).unwrap()).unwrap();
    assert_eq!(saved.get("running_open"), None);
    click(&mut rt, "terminal-section-header:ready");
    settle(&mut rt);
    assert_eq!(keys(&rt, "terminal:").len(), 11);
    assert!(has(&rt, &format!("terminal:0:s:{}", window_id("s", 0))));
    click(&mut rt, "terminal-section-header:ready");
    settle(&mut rt);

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
    rt.update(|s, _| s.hosts[0].model.connected = false);
    settle(&mut rt);
    assert!(keys(&rt, "terminal:0:").is_empty());
    assert!(!has(&rt, "machine-count:0"));
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn children_stay_under_the_caller_and_a_question_brings_up_the_family() {
    let (mut ws, _rx) = drawn_terminals();
    let mut camera = super::pane_verb_tests::Camera::new();
    let child = "s-1-0";
    report(&mut ws, 1, child, title("Council"));
    report(&mut ws, 1, child, fact("opener", "other-1-0", 7));
    let mut rt =
        super::pane_verb_tests::studio(ws, (900., 850.), Env::new(true, 1.), camera.is_some());
    let child_row = format!("terminal:1:s:{}", window_id("s", 1));
    let parent = format!("1:{}", window_id("other", 1));
    let chip = |s: &Workspace| s.activity_chip().map(|c| c.breakdown());
    let initial_chip = chip(&rt.state);
    rt.update(|s, _| report(s, 1, child, status(ProgramState::Working, None)));
    settle(&mut rt);
    let order = rt.state.shown_rows(Instant::now());
    rt.update(|s, _| report(s, 1, child, status(ProgramState::Error, None)));
    settle(&mut rt);
    if let Some(c) = &mut camera {
        c.snap(&mut rt, "automated-child");
    }
    assert!(!has(&rt, &child_row), "the failed child took its own row");
    assert_eq!(order, rt.state.shown_rows(Instant::now()));
    assert_eq!(chip(&rt.state), initial_chip);
    assert_eq!(
        find(&rt.state.terminals(1, Instant::now()), "s", 1).state,
        State::Error
    );
    click_delegates(&mut rt, &parent);
    assert!(has(&rt, &child_row));
    click_delegates(&mut rt, &parent);
    rt.update(|s, _| {
        report(
            s,
            1,
            "other-1-0",
            status(ProgramState::Blocked, Some(BlockedKind::Question)),
        )
    });
    settle(&mut rt);
    assert!(has(&rt, &format!("terminal-helpers:{parent}")));
    assert!(!has(&rt, &child_row));
    // A child that asks shows under its parent and brings it to Needs you, whether that one
    // asks, works or rests. Both go back once it has its answer.
    let asks = |s: &Workspace| {
        s.terminals_by_state(Instant::now())
            .iter()
            .filter(|(section, _)| *section == Section::NeedsYou)
            .flat_map(|(_, rows)| rows)
            .any(|l| l.host == 1 && l.terminal.window == window_id("s", 1) && l.terminal.waiting())
    };
    for parent_state in [
        ProgramState::Working,
        ProgramState::Blocked,
        ProgramState::Done,
    ] {
        rt.update(|s, _| report(s, 1, "other-1-0", status(parent_state, None)));
        settle(&mut rt);
        let quiet = chip(&rt.state);
        rt.update(|s, _| {
            report(s, 1, child, status(ProgramState::Blocked, None));
            let records = s.hosts[1].model.activity.get_mut(child).unwrap();
            records.get_mut("").unwrap().msg = Some("Which layout do you want?".into());
        });
        settle(&mut rt);
        if let Some(c) = &mut camera {
            rt.pointer_move(700., 500.);
            settle(&mut rt);
            c.snap(&mut rt, &format!("asking-child-{parent_state:?}"));
        }
        assert!(has(&rt, &child_row) && asks(&rt.state), "{parent_state:?}");
        assert!(has(&rt, &format!("terminal-helpers:{parent}")));
        let shown = rt.state.shown_rows(Instant::now());
        let at = |session: &str| {
            let window = window_id(session, 1);
            shown
                .iter()
                .position(|r| r.host == rt.state.hosts[1].id && r.window == window)
        };
        assert_eq!(
            at("s"),
            at("other").map(|i| i + 1),
            "right under its parent"
        );
        assert_ne!(chip(&rt.state), quiet);
        rt.update(|s, _| report(s, 1, child, status(ProgramState::Working, None)));
        settle(&mut rt);
        assert!(!has(&rt, &child_row) && !asks(&rt.state));
        assert_eq!(chip(&rt.state), quiet);
    }
    // Once its parent has closed it stands for itself, and says nothing once muted.
    let (mut ws, _, _) = by_state();
    report(&mut ws, 1, child, fact("opener", "gone", 7));
    for (state, section) in [
        (ProgramState::Working, Section::Running),
        (ProgramState::Error, Section::NeedsYou),
        (ProgramState::Blocked, Section::NeedsYou),
    ] {
        report(&mut ws, 1, child, status(state, None));
        let listed = ws.terminals_by_state(Instant::now());
        let own = |l: &super::super::terminals::Listed| {
            l.host == 1 && l.terminal.window == window_id("s", 1)
        };
        let place = listed.iter().find(|(_, rows)| rows.iter().any(own));
        assert_eq!(place.unwrap().0, section);
    }
    // A layout that isn't known yet may still hold the parent.
    let third = ws.hosts[1].model.views.remove("third").unwrap();
    assert!(
        find(&ws.terminals(1, Instant::now()), "s", 1)
            .facts
            .opener
            .is_some()
    );
    ws.hosts[1].model.views.insert("third".into(), third);
    assert!(asks(&ws));
    let tab = ws.tab_target(1, "s", &window_id("s", 1)).unwrap();
    ws.set_tab_muted(&tab, true);
    assert!(!asks(&ws));
    // Its parent and a tab that it opened come along while it asks. A pinned child keeps its
    // whole family in Pinned, also then.
    let (mut ws, _, _) = by_state();
    let place = |s: &Workspace, session: &str, i: usize| {
        let window = window_id(session, i);
        let group = s.sidebar_sections(Instant::now()).into_iter();
        let mut group = group
            .filter(|(_, rows)| (rows.iter()).any(|l| l.host == 1 && l.terminal.window == window));
        group.next().unwrap().0
    };
    report(&mut ws, 1, "other-1-0", status(ProgramState::Working, None));
    report(&mut ws, 1, child, fact("opener", "other-1-0", 7));
    report(&mut ws, 1, "s-0-0", fact("opener", child, 7));
    report(&mut ws, 1, "s-0-0", status(ProgramState::Error, None));
    let running = Group::Activity(Section::Running);
    assert!(place(&ws, "s", 0) == running);
    report(&mut ws, 1, child, status(ProgramState::Blocked, None));
    let asking = Group::Activity(Section::NeedsYou);
    for (session, i) in [("s", 0), ("s", 1), ("other", 1)] {
        assert!(place(&ws, session, i) == asking, "{session} {i}");
    }
    ws.toggle_pin_in_rail(&tab);
    for (session, i) in [("s", 0), ("s", 1), ("other", 1)] {
        assert!(place(&ws, session, i) == Group::Pinned, "{session} {i}");
    }
    // Regardless of which report arrives first, a failed child never displaces
    // the parent's question.
    for child_first in [true, false] {
        let (mut ws, _, _) = by_state();
        report(&mut ws, 1, child, fact("opener", "other-1-0", 7));
        for child_update in [child_first, !child_first] {
            if child_update {
                report(&mut ws, 1, child, status(ProgramState::Error, None));
            } else {
                report(&mut ws, 1, "other-1-0", status(ProgramState::Blocked, None));
            }
            assert!(
                !ws.shown_rows(Instant::now())
                    .iter()
                    .any(|row| row.host == ws.hosts[1].id && row.window == window_id("s", 1))
            );
        }
    }
}

/// The sidebar, Next waiting agent and Answer Stack go through the questions in one order, and
/// a question keeps its line whether its text is there or not.
#[test]
fn a_question_of_a_child_keeps_its_place_and_its_room() {
    let (mut ws, _rx) = drawn_terminals();
    let child = "s-1-0";
    let row = format!("terminal:1:s:{}", window_id("s", 1));
    report(&mut ws, 1, "other-1-0", status(ProgramState::Working, None));
    report(&mut ws, 1, child, fact("opener", "other-1-0", 7));
    report(&mut ws, 1, "s-0-0", fact("opener", "other-1-0", 7));
    report(&mut ws, 1, "s-0-0", status(ProgramState::Working, None));
    report(&mut ws, 1, child, status(ProgramState::Blocked, None));
    let parent = ws.tab_target(1, "other", &window_id("other", 1)).unwrap();
    let later = ws.tab_target(0, "third", &window_id("third", 0)).unwrap();
    for pin in [None, Some(&later), Some(&parent)] {
        if let Some(tab) = pin {
            ws.toggle_pin_in_rail(tab);
        }
        let now = Instant::now();
        let asked = ws.waiting_panes(now).into_iter();
        let asked: Vec<_> = asked.map(|w| (w.place.host, w.place.window)).collect();
        let shown = ws.shown_rows(now).into_iter();
        let mut shown: Vec<_> = shown.map(|r| (r.host, r.window)).collect();
        shown.retain(|tab| asked.contains(tab));
        assert!(asked.len() > 1);
        assert_eq!(asked, shown);
    }
    let mut rt = runtime_at(ws, (1024., 1000.));
    settle(&mut rt);
    let dot = |rt: &Runtime<Workspace>, session: &str| {
        has(
            rt,
            &format!("terminal-attention:1:{}", window_id(session, 1)),
        )
    };
    assert!(dot(&rt, "s") && !dot(&rt, "other"), "only the child asks");
    let height = super::pane_verb_tests::rect(&rt, &row)[3];
    rt.update(|s, _| {
        let records = s.hosts[1].model.activity.get_mut(child).unwrap();
        records.get_mut("").unwrap().msg = Some("Which layout do you want?".into());
    });
    settle(&mut rt);
    assert_eq!(super::pane_verb_tests::rect(&rt, &row)[3], height);
}

/// A child on screen never looks like a task of its own, also while its section is folded.
#[test]
fn a_child_on_screen_stays_under_its_parent_in_a_folded_section() {
    let (mut ws, _rx) = drawn_terminals();
    ws.settings.running_open = false;
    ws.settings.idle_open = false;
    report(&mut ws, 1, "other-1-0", status(ProgramState::Working, None));
    for block in ["s-1-0", "s-0-0"] {
        report(&mut ws, 1, block, fact("opener", "other-1-0", 7));
        report(&mut ws, 1, block, status(ProgramState::Working, None));
    }
    let rows = |s: &Workspace| -> Vec<String> {
        let rows = s.shown_rows(Instant::now()).into_iter();
        rows.filter(|r| r.host == s.hosts[1].id)
            .map(|r| r.window)
            .collect()
    };
    let (parent, child) = (window_id("other", 1), window_id("s", 1));
    assert!(!rows(&ws).contains(&parent));
    ws.active = 1;
    let m = &mut ws.hosts[1].model;
    m.selected = Some("s".into());
    m.local_tabs.clear();
    m.views.get_mut("s").unwrap().active_window_id = Some(child.clone());
    let shown = rows(&ws);
    let at = shown.iter().position(|w| *w == parent).unwrap();
    assert_eq!(shown[at..], [parent, child]);
}

/// Opening and folding Running at the foot scrolls nothing. Too long for the foot, it stays
/// under the pointer.
#[test]
fn running_opens_at_the_foot_without_scrolling_the_rest() {
    let top = |rt: &Runtime<Workspace>, section: &str| {
        super::pane_verb_tests::rect(rt, &format!("terminal-section-header:{section}"))[1]
    };
    for (height, fits) in [(600., true), (420., false)] {
        let (mut ws, _rx) = drawn_terminals();
        ws.settings.running_open = false;
        ws.settings.idle_open = false;
        unread(&mut ws, 1);
        let mut rt = runtime_at(ws, (1024., height));
        settle(&mut rt);
        scroll_list(&mut rt, -60.);
        let before = ["ready", "running"].map(|k| top(&rt, k));
        for open in [true, false] {
            click(&mut rt, "terminal-section-header:running");
            settle(&mut rt);
            settle(&mut rt);
            if fits {
                assert_eq!(top(&rt, "ready"), before[0], "open: {open}");
            }
            assert_eq!(top(&rt, "running") < before[1], fits && open);
        }
    }
}

#[test]
fn a_chevron_folds_helpers_in_every_section() {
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
    let text = |rt: &Runtime<Workspace>, kind: &str, s: &str, i: usize| {
        element_text(rt, &format!("terminal-{kind}:{}", id(s, i)))[..1].to_vec()
    };
    let left = |rt: &Runtime<Workspace>, s: &str, i: usize| {
        super::pane_verb_tests::rect(rt, &format!("terminal-name:{}", id(s, i)))[0]
    };
    let top = |rt: &Runtime<Workspace>, s: &str, i: usize| {
        super::pane_verb_tests::rect(rt, &format!("terminal:1:{s}:{}", window_id(s, i)))[1]
    };
    assert!(keys(&rt, "terminal-repo:").is_empty());
    assert!(!has(&rt, &format!("terminal:1:s:{}", window_id("s", 1))));
    assert_eq!(text(&rt, "name", "other", 1), ["Build"]);
    // Showing a topic never moves a title sideways.
    assert_eq!(left(&rt, "other", 1), left(&rt, "s", 0));
    assert!(
        top(&rt, "other", 1) < top(&rt, "third", 0)
            && top(&rt, "third", 0) < top(&rt, "s", 0)
            && top(&rt, "s", 0) < top(&rt, "other", 0)
    );
    assert_eq!(text(&rt, "name", "s", 0), ["Benchmark the parser"]);
    assert!(!has(&rt, &format!("terminal-said:{}", id("other", 0))));
    // Middle clicking the title still asks to close the parent.
    let r = super::pane_verb_tests::rect(&rt, &format!("terminal-name:{}", id("other", 1)));
    let (x, y) = (r[0] + 10., r[1] + 4.);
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
    // The chevron lists the helpers under their agent, a step in, and folds them again.
    click_delegates(&mut rt, &id("other", 1));
    settle(&mut rt);
    assert_eq!(left(&rt, "s", 1), left(&rt, "other", 1) + 20.);
    assert!(has(&rt, &format!("terminal-name:{}", id("s", 1))));
    click_delegates(&mut rt, &id("other", 1));
    settle(&mut rt);
    assert!(!has(&rt, &format!("terminal:1:s:{}", window_id("s", 1))));
    // A change of program in the parent leaves the opener link on its child intact.
    rt.update(|s, _| {
        s.hosts[1].model.apply_block_event(
            "other",
            "other-1-0".into(),
            process_as(9, "zsh", "/home/me"),
        );
        s.track_activity(1);
    });
    settle(&mut rt);
    assert!(has(&rt, &format!("terminal-helpers:{}", id("other", 1))));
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
    let rows = &rt
        .state
        .terminal_list
        .screen_terminal
        .as_ref()
        .unwrap()
        .rows;
    let at = rows.iter().position(|r| *r == row("other", 1)).unwrap();
    assert_eq!(rows[at + 1], row("s", 1));
    // A child that asks shows under its parent while the others are folded.
    rt.update(|ws, _| report(ws, 0, "third-0-0", fact("opener", "other-0-1", 7)));
    settle(&mut rt);
    assert_eq!(
        rt.state.hosts[0].model.facts("third-0-0").opener.as_deref(),
        Some("other-0-1")
    );
    let child = format!("0:{}", window_id("third", 0));
    let parent = format!("0:{}", window_id("other", 0));
    assert!(has(&rt, &format!("terminal-name:{child}")));
    assert!(has(&rt, &format!("terminal-topic:{child}")), "its question");
    // With an error it folds away under the parent in Needs you.
    rt.update(|ws, _| report(ws, 0, "third-0-0", status(ProgramState::Error, None)));
    settle(&mut rt);
    assert!(!has(&rt, &format!("terminal-name:{child}")));
    click_delegates(&mut rt, &parent);
    assert!(has(&rt, &format!("terminal-name:{child}")));
    assert!(!has(&rt, &format!("terminal-topic:{child}")));
    let close = format!("terminal-close:{child}");
    assert!(
        !has(&rt, &close),
        "a tap on the machine icon must select the tab"
    );
    let r = super::pane_verb_tests::rect(&rt, &format!("terminal-name:{child}"));
    rt.pointer_move(r[0] + 4., r[1] + 4.);
    settle(&mut rt);
    assert!(has(&rt, &close));
    rt.window_focus(false);
    settle(&mut rt);
    rt.window_focus(true);
    settle(&mut rt);
    // Rune sends pointer_leave on blur. The first move inside the same row restores it.
    assert!(!has(&rt, &close));
    rt.pointer_move(r[0] + 5., r[1] + 4.);
    settle(&mut rt);
    assert!(has(&rt, &close));
    rt.pointer_move(700., 500.);
    settle(&mut rt);
    assert!(!has(&rt, &close));
    // A sibling pane can supply an opener without creating a child tab.
    rt.update(|ws, _| report(ws, 0, "other-0-1", fact("opener", "other-0-0", 7)));
    settle(&mut rt);
    assert!(has(&rt, &format!("terminal-helpers:{parent}")));
    std::fs::remove_file(&rt.state.settings_path).ok();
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

#[test]
fn questions_pin_only_when_the_rest_can_scroll() {
    for (height, pinned) in [(440., true), (160., false)] {
        let (ws, _rx, _base) = by_state();
        let mut rt = runtime_at(ws, (1024., height));
        settle(&mut rt);
        let tops = |rt: &Runtime<Workspace>| {
            ["needs-you", "ready"].map(|k| {
                super::pane_verb_tests::rect(rt, &format!("terminal-section-header:{k}"))[1]
            })
        };
        let before = tops(&rt);
        scroll_list(&mut rt, -10000.);
        let after = tops(&rt);
        assert!(after[1] < before[1]);
        assert_eq!(after[0] == before[0], pinned);
        std::fs::remove_file(&rt.state.settings_path).ok();
    }
}
/// A press on a part of the list that stays put is that part's, between its rows too: it
/// never reaches a row scrolled under it.
#[test]
fn a_press_on_a_part_that_stays_put_never_reaches_a_row_under_it() {
    let (ws, rx, _base) = by_state();
    // Short enough for the list to scroll a row under what waits.
    let mut rt = runtime_at(ws, (1024., 440.));
    settle(&mut rt);
    let card = super::pane_verb_tests::rect(&rt, "terminal-section:needs-you");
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
    let mut rt = runtime_at(ws, (1024., 344.));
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

#[test]
fn ready_folds_in_place_without_moving_questions() {
    // The list fits, overflows, or does one while folded and the other while open.
    for height in [500., 650., 800., 1000.] {
        let (ws, _rx, _base) = by_state();
        let mut rt = runtime_at(ws, (1024., height));
        settle(&mut rt);
        for folded in [true, false] {
            still(
                &mut rt,
                "terminal-section-header:ready",
                Some("terminal-section-header:needs-you"),
            );
            assert_eq!(rt.state.settings.ready_folded, folded);
        }
        std::fs::remove_file(&rt.state.settings_path).ok();
    }
}
#[test]
fn selecting_a_row_moves_no_row() {
    let (mut ws, rx, _base) = by_state();
    // Keep a helper open while selecting each terminal.
    for (block, name, value) in [
        ("other-1-0", "repo", "atlas"),
        ("s-1-0", "opener", "other-1-0"),
        ("third-0-0", "repo", "atlas"),
    ] {
        report(&mut ws, 1, block, fact(name, value, 7));
    }
    for machine in &mut ws.hosts {
        *machine.connection.model.lock().unwrap() = machine.model.clone();
    }
    let mut rt = runtime_at(ws, (1024., 1400.));
    settle(&mut rt);
    click_delegates(&mut rt, &format!("1:{}", window_id("other", 1)));
    let delegate = format!("terminal:1:s:{}", window_id("s", 1));
    assert!(has(&rt, "terminal-section:needs-you") && has(&rt, &delegate));
    let boxes = |rt: &Runtime<Workspace>| {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| {
                let key = e.key?;
                [
                    "terminal:",
                    "terminal-section:needs-you",
                    "terminal-section-header:",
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
        // Press the row clear of the icon editor and wait for the host's answer.
        let r = super::pane_verb_tests::rect(&rt, row);
        rt.pointer_down(r[0] + r[2] / 2., r[1] + r[3] / 2.);
        rt.pointer_up(r[0] + r[2] / 2., r[1] + r[3] / 2.);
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
/// fill rises to the fill of the row on screen without dropping on any frame, while the
/// running title keeps its normal ink. With the pointer leaving the frame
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
        ws.settings.chrome_theme = chrome;
        ws.sync_chrome(&mut rune::Tx::default());
        for host in &mut ws.hosts {
            *host.connection.model.lock().unwrap() = host.model.clone();
        }
        let mut rt = runtime_at(ws, (1024., 1000.));
        settle(&mut rt);
        let l = list_inks();
        let mut painted = Painted::new(&mut rt);
        // Running titles keep their ink even when the pointer leaves.
        let window = window_id("third", 1);
        let keys = (
            &*format!("terminal:0:third:{window}"),
            &*format!("terminal-name:0:{window}"),
        );
        let r = super::pane_verb_tests::rect(&rt, keys.0);
        let (x, y) = (r[0] + 10., r[1] + r[3] / 2.);
        let c = rgb(l.ink);
        let ink = [c.r, c.g, c.b];
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2e-3);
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
        }
        assert!(left.last().unwrap().0 < 1e-3);
        assert!(left.iter().all(|t| near(t.1, ink)), "dark={dark}");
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

/// The tab that host 1 had in front before isn't on screen while the person goes to another of
/// its tabs, so its new result stays unread.
#[test]
fn going_to_another_host_reads_no_result_on_the_way() {
    let (mut ws, _rx) = delegate_shown_last();
    let before = window_id("s", 1);
    for state in [ProgramState::Working, ProgramState::Done] {
        report(&mut ws, 1, "s-1-0", watching::status_from(state, 7));
    }
    *ws.hosts[1].connection.model.lock().unwrap() = ws.hosts[1].model.clone();
    assert!(ws.unseen_on(1, &before));
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    click(
        &mut rt,
        &format!("terminal:1:third:{}", window_id("third", 0)),
    );
    let ws = &mut rt.state;
    assert_eq!(ws.active, 1);
    ws.track_activity(1);
    assert!(ws.unseen_on(1, &before));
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
                ["terminal:", "terminal-section-header:", "sidebar-content"]
                    .iter()
                    .any(|p| key.starts_with(p))
                    .then_some((key, e.rect))
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let press = |rt: &mut Runtime<Workspace>, key: &str| {
        let r = rect(rt, key);
        rt.pointer_down(r[0] + r[2] / 2., r[1] + r[3] / 2.);
        rt.pointer_up(r[0] + r[2] / 2., r[1] + r[3] / 2.);
    };
    for end in ["times out", "is refused", "answers", "answers the second"] {
        let (mut ws, rx) = delegate_shown_last();
        // Paused, host 0's terminal keeps its place in Ready also once it is off the screen.
        let paused = TerminalProgress::Paused(Some(40));
        ws.hosts[0].model.progress.insert("s-0-0".into(), paused);
        *ws.hosts[0].connection.model.lock().unwrap() = ws.hosts[0].model.clone();
        ws.settings.running_open = false;
        ws.settings.idle_open = false;
        unread(&mut ws, 1);
        let mut rt = runtime_at(ws, (1024., 640.));
        settle(&mut rt);
        scroll_list(&mut rt, -20.);
        assert!(
            rect(&rt, "sidebar-content")[1] < rect(&rt, "sidebar-list")[1],
            "scrolled"
        );
        assert_eq!(
            keys(&rt, "cover").len(),
            3,
            "Needs you, Running and Idle pinned"
        );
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
    ws.terminal_list.tab = ListTab::All;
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

#[test]
fn long_titles_keep_project_marks_aligned_and_result_dots_centered() {
    let (mut ws, _rx, _base) = by_state();
    ws.settings.hosts[1].label = "build-server".into();
    let window = window_id("other", 1);
    ws.unseen_done.insert((ws.hosts[1].id, window.clone()));
    ws.hosts[1].model.views.get_mut("other").unwrap().windows[1].label =
        Some("A very long title ".repeat(20));
    ws.track_activity(1);
    let mut rt = runtime_at(ws, (1024., 800.));
    settle(&mut rt);
    let rect = |key: &str| super::pane_verb_tests::rect(&rt, key);
    let mark = rect(&format!("terminal-fresh:1:{window}"));
    let name = rect(&format!("terminal-name:1:{window}"));
    let host = rect(&format!("terminal-project:1:{window}"));
    let short = rect(&format!("terminal-project:0:{}", window_id("s", 0)));
    assert_eq!(
        host[2], short[2],
        "host names must not take space from titles"
    );
    assert_eq!(host[2], 18.);
    let key = format!("terminal:1:other:{window}");
    let tab = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&key))
        .unwrap();
    assert!(tab.label.unwrap().contains("build-server"));
    assert!((mark[1] + mark[3] * 0.5 - name[1] - name[3] * 0.5).abs() < 0.5);
    assert!(
        name[0] + name[2] <= mark[0] && mark[0] + mark[2] <= rect(&key)[0] + rect(&key)[2],
        "{name:?} {mark:?} {host:?}"
    );
    for key in keys(&rt, "terminal-project:") {
        let r = rect(&key);
        assert_eq!(r[0] + r[2], host[0] + host[2]);
    }
    std::fs::remove_file(&rt.state.settings_path).ok();
}
#[test]
fn the_list_numbers_its_open_rows_and_ctrl_and_a_digit_go_to_them() {
    let (ws, rx, _base) = by_state();
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    assert!(keys(&rt, "terminal-jump:").is_empty());
    let first = format!("terminal-name:0:{}", window_id("other", 0));
    let at = super::pane_verb_tests::rect(&rt, &first);
    let icon = super::pane_verb_tests::rect(
        &rt,
        &format!("terminal-project:0:{}", window_id("other", 0)),
    );
    rt.update(|s, _| s.terminal_list.show_terminal_keys = true);
    settle(&mut rt);
    assert_eq!(at, super::pane_verb_tests::rect(&rt, &first));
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
    // Needs you's two, one in Ready, one in Running, then the first five in Idle.
    assert_eq!(
        jumps
            .iter()
            .map(|j| (j.1.trim_start_matches(['⌘', '⌃']), j.2.clone()))
            .collect::<Vec<_>>(),
        [
            ("1", w(0, "third", 0)),
            ("2", w(0, "other", 0)),
            ("3", w(1, "third", 1)),
            ("4", w(0, "third", 1)),
            ("5", w(1, "other", 1)),
            ("6", w(1, "s", 1)),
            ("7", w(1, "third", 0)),
            ("8", w(1, "s", 0)),
            ("9", w(1, "other", 0)),
        ]
    );
    for (rect, _, id) in &jumps {
        assert!(
            (rect[0] + rect[2] / 2. - icon[0] - icon[2] / 2.).abs() < 0.5,
            "{id}"
        );
        let label = super::pane_verb_tests::rect(&rt, &format!("terminal-name:{id}"));
        assert!(
            (rect[1] + rect[3] / 2. - label[1] - label[3] / 2.).abs() < 1.,
            "{id}: {rect:?} {label:?}"
        );
    }
    // Ctrl 3 goes to Ready's first row, on host 1.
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
        if session == "third" && window == Some(window_id("third", 1)))
    ));
    // Compact tasks keep their jump numbers.
    click(&mut rt, "terminal-section-header:ready");
    settle(&mut rt);
    let ids: Vec<String> = numbers(&rt).into_iter().map(|j| j.2).collect();
    assert_eq!(ids, jumps.iter().map(|j| j.2.clone()).collect::<Vec<_>>());
    // Past the last number, nothing happens.
    rx[0].try_iter().count();
    rt.update(|s, tx| {
        crate::app::actions::run(s, "client.terminal.goto", &json!({"index": 10}), tx);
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
    rt.update(|s, tx| {
        super::super::terminal_list::modifiers(
            s,
            rune::Mods {
                ctrl: true,
                shift: true,
                ..Default::default()
            },
            tx,
        )
    });
    settle(&mut rt);
    assert!(numbers(&rt).is_empty());
    rt.update(|s, tx| {
        s.local_keymap = Default::default();
        super::super::terminal_list::modifiers(
            s,
            rune::Mods {
                ctrl: true,
                ..Default::default()
            },
            tx,
        );
    });
    settle(&mut rt);
    assert!(rt.state.terminal_list.show_terminal_keys && numbers(&rt).is_empty());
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
    assert!(has(&rt, "terminal-section-header:ready"));
    assert!(!has(&rt, "terminal-section:needs-you") && !has(&rt, "waiting-line"));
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
        let (_, rows) = listed.iter().find(|(s, _)| *s == Section::Ready).unwrap();
        let rows: Vec<_> = rows
            .iter()
            .filter(|l| matches!(l.terminal.state, State::Done { .. }))
            .collect();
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
    unread(&mut ws, 1);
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
    assert_eq!(groups, ["Needs you", "Ready", "Running", "Idle"]);
    assert!(
        entries
            .iter()
            .any(|e| e.detail.contains("40%") && e.group == "Ready")
    );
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
    rt.key(ctrl_k.clone());
    settle(&mut rt);
    assert!(open(&rt, false));
    assert_eq!(switch_row(&rt.state), "Switch session…");
    assert_eq!(rt.state.switch_session_help(), "Switch session · Ctrl K");

    rt.update(|s, tx| {
        s.close_panel(tx);
        s.settings.interface.sidebar_mode = rex_rune::settings::interface::SidebarMode::Focus;
    });
    settle(&mut rt);
    rt.key(ctrl_k);
    settle(&mut rt);
    assert!(open(&rt, true));
    assert_eq!(switch_row(&rt.state), "Find a terminal…");
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn terminal_jump_prefers_a_name_to_a_more_urgent_hit_in_another_section() {
    let (mut ws, _rx, _) = by_state();
    ws.hosts[0].model.views.get_mut("third").unwrap().windows[0].label = Some("Builder".into());
    ws.find_terminals();
    for (query, expected) in [("buILd", "Build"), ("builde", "Builder")] {
        ws.panel.as_mut().unwrap().inputs[0].text = query.into();
        ws.query_changed();
        let rows = ws.entries();
        assert_eq!(rows[ws.highlighted_row(&rows).unwrap()].label, expected);
    }
}

#[test]
fn terminal_jump_returns_to_the_last_other_tab_across_hosts() {
    let (mut ws, _rx, _) = by_state();
    ws.observe_navigation();
    ws.active = 1;
    ws.hosts[1].model.selected = Some("s".into());
    ws.observe_navigation();
    ws.switch_or_find();
    let chosen = |ws: &Workspace| {
        let rows = ws.entries();
        let index = ws.highlighted_row(&rows).unwrap();
        let Intent::ActivityTab(tab) = &rows[index].action else {
            panic!()
        };
        (tab.host, tab.window.clone())
    };
    assert_eq!(chosen(&ws), (ws.hosts[0].id, Some(window_id("s", 0))));
    ws.hosts[0].model.connected = false;
    ws.find_terminals();
    assert_eq!(chosen(&ws), (ws.hosts[1].id, Some(window_id("s", 0))));
}

/// The person looks at these tabs, one after the other.
fn look_at(ws: &mut Workspace, tabs: &[(usize, &str, usize)]) {
    for (host, session, window) in tabs {
        ws.active = *host;
        let model = &mut ws.hosts[*host].model;
        model.selected = Some((*session).into());
        model.views.get_mut(*session).unwrap().active_window_id = Some(window_id(session, *window));
        ws.observe_navigation();
    }
}

#[test]
fn the_find_field_starts_with_the_terminals_seen_last_and_numbers_go_to_them() {
    let (ws, _rx, _) = by_state();
    let mut rt = runtime(ws);
    rt.update(|s, _| {
        look_at(
            s,
            &[
                (0, "s", 0),
                (0, "other", 0),
                (1, "s", 1),
                (0, "third", 1),
                (0, "other", 0),
                (0, "other", 1),
            ],
        );
        s.find_terminals();
    });
    settle(&mut rt);
    let found = |ws: &Workspace| -> Vec<(String, usize, Option<String>)> {
        ws.entries()
            .into_iter()
            .map(|e| match e.action {
                Intent::ActivityTab(t) => (e.group, ws.host_index(t.host).unwrap(), t.window),
                _ => panic!("a terminal"),
            })
            .collect()
    };
    let recent =
        |host, session, window| ("Recent".to_owned(), host, Some(window_id(session, window)));
    // Each once, the newest first, without the one on screen, which stays in its section.
    let rows = found(&rt.state);
    assert_eq!(
        rows[..4],
        [
            recent(0, "other", 0),
            recent(0, "third", 1),
            recent(1, "s", 1),
            recent(0, "s", 0),
        ]
    );
    assert!(rows[4..].iter().all(|(group, ..)| group != "Recent"));
    let places: std::collections::HashSet<_> = rows
        .iter()
        .map(|(_, host, window)| (host, window))
        .collect();
    assert_eq!(places.len(), rows.len(), "no terminal is listed twice");
    assert!(places.contains(&(&0, &Some(window_id("other", 1)))));
    // Enter goes back, as before.
    assert_eq!(rt.state.highlighted_row(&rt.state.entries()), Some(0));

    let went_to = |rt: &Runtime<Workspace>| {
        assert!(rt.state.panel.is_none(), "the list closed");
        rt.state
            .navigation
            .pending
            .as_ref()
            .map(|p| p.visit.window.clone())
    };
    let press = |rt: &mut Runtime<Workspace>, digit: char, ctrl: bool| {
        rt.key(KeyEvent {
            key: if ctrl {
                Key::Command(digit)
            } else {
                Key::Text(digit.into())
            },
            mods: Mods {
                ctrl,
                ..Mods::default()
            },
        });
        settle(rt);
    };
    press(&mut rt, '2', false);
    assert_eq!(went_to(&rt), Some(Some(window_id("third", 1))));

    // During a search a digit is text, and Ctrl goes to the row with that number.
    rt.update(|s, _| {
        s.navigation.cancel();
        s.find_terminals();
    });
    settle(&mut rt);
    rt.ime(rune::Ime::Commit("s".into()));
    settle(&mut rt);
    press(&mut rt, '1', false);
    assert!(rt.state.panel.is_some());
    rt.update(|s, _| {
        s.panel.as_mut().unwrap().inputs[0].text = "s".into();
        s.query_changed();
    });
    settle(&mut rt);
    let (_, _, third) = found(&rt.state)[2].clone();
    press(&mut rt, '3', true);
    assert_eq!(went_to(&rt), Some(third));
}

#[test]
fn a_terminal_left_with_back_is_still_seen() {
    let (mut ws, _rx, _) = by_state();
    look_at(&mut ws, &[(0, "s", 0), (0, "s", 1), (0, "other", 0)]);
    let mut tx = rune::Tx::default();
    ws.navigate_history(-1, &mut tx);
    let id = ws.navigation.pending.as_ref().unwrap().id;
    ws.hosts[0].model.navigation_result = Some((id, true));
    look_at(&mut ws, &[(0, "s", 1), (0, "third", 0)]);
    let seen: Vec<_> = ws.navigation.recent().map(|v| v.window.clone()).collect();
    assert_eq!(
        seen,
        [
            Some(window_id("third", 0)),
            Some(window_id("s", 1)),
            Some(window_id("other", 0)),
            Some(window_id("s", 0)),
        ]
    );
}

#[test]
fn terminal_jump_never_retargets_a_held_key_or_types_during_the_jump() {
    use crate::app::input;
    use rex_rune::connection::Command;
    // The worker may acknowledge or reject a jump before a press, while the
    // key is down or after release. A stale reply never unlocks the old tab.
    for success in [false, true] {
        for down in 0..=2 {
            for up in down..=2 {
                let (mut ws, _rx, _) = by_state();
                let (sender, sent) = flume::unbounded();
                for block in ["s-0-0", "s-1-0"] {
                    live_terminal(&mut ws, block, &sender);
                }
                let mut tx = rune::Tx::default();
                let key = KeyEvent {
                    key: Key::Text("x".into()),
                    mods: Mods::default(),
                };
                let mut held = None;
                for phase in 0..=2 {
                    if phase == 1 {
                        ws.select_window(0, "s".into(), window_id("s", 1), &mut tx);
                        let id = ws.navigation.pending.as_ref().unwrap().id;
                        ws.hosts[0].model.navigation_result = Some((id + 1, true));
                        ws.observe_navigation();
                    } else if phase == 2 {
                        let id = ws.navigation.pending.as_ref().unwrap().id;
                        let model = &mut ws.hosts[0].model;
                        if success {
                            model.views.get_mut("s").unwrap().active_window_id =
                                Some(window_id("s", 1));
                        }
                        model.navigation_result = Some((id, success));
                        ws.observe_navigation();
                    }
                    let target = match phase {
                        1 => None,
                        2 if success => Some("s-1-0"),
                        _ => Some("s-0-0"),
                    };
                    let mut expected = Vec::new();
                    if down == phase {
                        input::on_key(&mut ws, &key, &mut tx);
                        held = target;
                        expected.extend(held.map(|b| (b, "press")));
                    }
                    input::on_ime(&mut ws, &rune::Ime::Commit("ü".into()), &mut tx);
                    expected.extend(target.map(|b| (b, "paste")));
                    if up == phase {
                        input::on_key_up(&mut ws, &key, &mut tx);
                        expected.extend(held.map(|b| (b, "release")));
                    }
                    let commands = sent.try_iter().collect::<Vec<_>>();
                    let actual = commands
                        .iter()
                        .filter_map(|c| match c {
                            HostCommand::Terminal {
                                block,
                                command: Command::Key(key),
                                ..
                            } => Some((block.as_str(), key["action"].as_str().unwrap())),
                            HostCommand::Terminal {
                                block,
                                command: Command::Paste(_),
                                ..
                            } => Some((block.as_str(), "paste")),
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    assert_eq!(actual, expected, "{success} {down} {up} {phase}");
                }
            }
        }
    }
}

#[test]
fn the_find_field_keeps_the_keyboards_terminal_when_a_hold_ends() {
    let (mut ws, _rx, _base) = by_state();
    record(
        &mut ws,
        1,
        "s-1-0",
        (ProgramState::Working, "Indexing"),
        Instant::now(),
        700,
    );
    ws.activity_times.clear();
    ws.track_activity(0);
    ws.track_activity(1);
    ws.find_terminals();
    // The keyboard picks the second terminal in Running.
    let row = (ws.entries().iter())
        .rposition(|e| e.group == "Running")
        .unwrap();
    ws.select_row(row);
    let picked = ws.entries()[row].id.clone();
    // The run above it stopped 2 s ago, so it leaves Running with no host event to say so.
    let stop = Instant::now() - RUNNING_HOLD;
    ws.hosts[0].model.apply_block_event(
        "third",
        "third-1-0".into(),
        status(ProgramState::Done, None),
    );
    ws.track_activity_times_at(0, stop);
    ws.poll_terminal_list(stop);
    assert_ne!(ws.entries()[row].id, picked, "the rows moved");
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

fn with_background() -> (Workspace, Vec<flume::Receiver<HostCommand>>, Instant) {
    let (mut ws, rx, base) = by_state();
    ws.hosts[0].model.sessions[2].label = BACKGROUND.into();
    (ws, rx, base)
}

#[test]
fn background_tabs_follow_their_activity_and_fold_with_the_other_tabs() {
    let (mut ws, _rx, base) = with_background();
    ws.hosts[1].model.sessions[2].label = BACKGROUND.into();
    for (host, expected) in [
        (0, [Section::NeedsYou, Section::Running]),
        (1, [Section::Idle, Section::Ready]),
    ] {
        let tasks = ws.terminals(host, base);
        for (i, section) in expected.into_iter().enumerate() {
            assert_eq!(find(&tasks, "third", i).section, section);
        }
    }
    let mut rt = runtime_at(ws, (1024., 1200.));
    settle(&mut rt);
    let run = format!("terminal:0:third:{}", window_id("third", 1));
    assert!(has(&rt, &run));
    click(&mut rt, "terminal-section-header:running");
    settle(&mut rt);
    assert!(!has(&rt, &run));
    assert!(has(
        &rt,
        &format!("terminal-name:0:{}", window_id("third", 0))
    ));
    rt.update(|s, _| {
        let m = &mut s.hosts[0].model;
        m.selected = Some("third".into());
        m.local_tabs.clear();
        m.views.get_mut("third").unwrap().active_window_id = Some(window_id("third", 1));
    });
    settle(&mut rt);
    assert!(
        has(&rt, &run),
        "a folded section keeps the current terminal"
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn server_icons_stay_centred_below_the_scrolling_rows() {
    use super::pane_verb_tests::rect;
    let (ws, _rx, _) = with_background();
    let mut rt = runtime_at(ws, (1024., 386.));
    settle(&mut rt);
    let footer = rect(&rt, "project-servers");
    let top = rect(&rt, "terminal-section-header:ready")[1];
    scroll_list(&mut rt, -10000.);
    assert!(rect(&rt, "terminal-section-header:ready")[1] < top);
    assert_eq!(rect(&rt, "project-servers"), footer);
    let [x, _, width, _] = footer;
    let buttons = keys(&rt, "open-projects:");
    assert_eq!(buttons.len(), 2);
    let [first, ..] = rect(&rt, &buttons[0]);
    let [last, _, size, _] = rect(&rt, &buttons[1]);
    assert_eq!(first - x, x + width - last - size);
    let [_, y, _, h] = rect(&rt, "sidebar-list");
    assert!(y + h <= footer[1]);
}

fn background_command(ws: &Workspace) -> Option<(String, bool)> {
    ws.commands()
        .into_iter()
        .find(|cmd| cmd.id == "tab.background")
        .map(|c| (c.entry.label, c.entry.enabled))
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
fn a_tab_moves_to_background_and_back_through_commands() {
    let (mut ws, rx, _base) = with_background();
    for machine in &mut ws.hosts {
        machine.model.protocol.api_revision = Some(22);
        machine.model.connection_epoch = 7;
    }
    let mut tx = rune::Tx::default();
    assert_eq!(
        background_command(&ws),
        Some(("Move to Background".into(), true))
    );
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
    ws.hosts[0].model.selected = Some("third".into());
    assert_eq!(background_command(&ws), Some(("Move back".into(), true)));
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
    ws.terminal_list
        .last_sessions
        .insert(endpoint.clone(), "other".into());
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
    assert_eq!(background_command(&ws), Some(("Move back".into(), false)));
    ws.hosts[0].model.selected = Some("s".into());
    assert_eq!(
        background_command(&ws),
        Some(("Move to Background".into(), false))
    );
    for position in [TabPosition::Sidebar, TabPosition::Top] {
        ws.set_tab_position(position);
        assert_eq!(background_command(&ws), None, "{position:?}");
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
        ws.terminal_list
            .last_sessions
            .get(&endpoint)
            .map(String::as_str),
        Some("other")
    );
    show(&mut ws, &mut tx, "third");
    assert_eq!(
        ws.terminal_list
            .last_sessions
            .get(&endpoint)
            .map(String::as_str),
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
    for machine in &mut ws.hosts {
        machine.model.sessions[2].label = BACKGROUND.into();
        machine.model.protocol.api_revision = Some(22);
    }
    // Every tab keeps the server's name, so its program's title shows.
    for machine in &mut ws.hosts {
        for view in machine.model.views.values_mut() {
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

#[test]
fn task_sidebar_draw() {
    let Some(mut camera) = super::pane_verb_tests::Camera::new() else {
        return;
    };
    let fonts = crate::app::fonts::load("IBM Plex Mono", &[]);
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    let (mut ws, _rx) = drawn_terminals();
    for (host, session, index) in [(0, "s", 0), (1, "s", 1), (1, "third", 0)] {
        let target = ws
            .tab_target(host, session, &window_id(session, index))
            .unwrap();
        ws.toggle_pin_in_rail(&target);
    }
    let size = (1024., 900.);
    ws.viewport = [size.0, size.1];
    let mut rt = Runtime::with_text(
        ws,
        crate::app::view,
        size,
        Env::new(true, 2.),
        rune::text::TextSystem::new(fonts.files, fonts.families),
    );
    settle(&mut rt);
    camera.snap(&mut rt, "tasks");
    for section in ["ready", "needs-you"] {
        click(&mut rt, &format!("terminal-section-header:{section}"));
        settle(&mut rt);
    }
    rt.pointer_move(600., 400.);
    settle(&mut rt);
    camera.snap(&mut rt, "tasks-compact");
    rt.update(|s, _| {
        s.settings.hosts[0].icon = Some("laptop".into());
        s.settings.hosts[1].icon = Some("server".into());
        s.settings.ready_folded = false;
        s.settings.needs_you_folded = false;
        let now = Instant::now();
        record(
            s,
            0,
            "third-0-0",
            (
                ProgramState::Blocked,
                "The schema is ready. Run the migration on staging?",
            ),
            now,
            300,
        );
        record(
            s,
            0,
            "other-0-1",
            (
                ProgramState::Error,
                "Two import tests failed after the parser change.",
            ),
            now,
            60,
        );
        record(
            s,
            1,
            "other-1-0",
            (
                ProgramState::Done,
                "Rebuilt the index and checked the search results.",
            ),
            now,
            300,
        );
        record(
            s,
            0,
            "third-1-0",
            (
                ProgramState::Working,
                "Checking the parser against archived logs.",
            ),
            now,
            600,
        );
        let m = &mut s.hosts[0].model;
        m.selected = Some("other".into());
        m.settle_tabs();
        s.relist();
    });
    settle(&mut rt);
    camera.snap(&mut rt, "tasks-detail");
    scroll_list(&mut rt, -10000.);
    camera.snap(&mut rt, "tasks-back");
    rt.update(|s, _| {
        s.hosts[1].model.connected = false;
    });
    settle(&mut rt);
    camera.snap(&mut rt, "tasks-offline");
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn task_pin_follows_waiting_order() {
    let (mut ws, _rx, mut tx) = two_waiting();
    let target = ws.tab_target(0, "third", &window_id("third", 0)).unwrap();
    ws.toggle_pin_in_rail(&target);
    ws.next_waiting(&mut tx);
    assert_eq!(
        heading_to(&ws),
        Some((ws.hosts[0].id, window_id("third", 0)))
    );
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn task_pin_only_advertises_a_working_shortcut() {
    let (ws, _rx) = drawn_terminals();
    let mut menu = ws.tab_entries(&ws.active_tab().unwrap());
    ws.shortcut_details(&mut menu);
    let pin = menu
        .iter()
        .find(|e| matches!(e.action, Intent::Window(_, TabAction::Pin)))
        .unwrap();
    assert!(pin.keys.is_empty());
}

#[test]
fn a_task_pin_can_still_be_removed_while_offline() {
    let (mut ws, _rx) = drawn_terminals();
    let target = ws.tab_target(1, "other", &window_id("other", 1)).unwrap();
    ws.toggle_pin_in_rail(&target);
    let model = &mut ws.hosts[1].model;
    model.connected = false;
    model.views.clear();
    model.sessions.clear();
    ws.sync_tabs(1, &mut rune::Tx::default());
    let mut rt = runtime_at(ws, (1024., 900.));
    settle(&mut rt);
    assert!(has(&rt, "terminal-section-header:pinned"));
    let label = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("unpin-missing:0"))
        .unwrap()
        .label
        .unwrap();
    let pin = &rt.state.settings.pinned_tabs[0];
    assert!(label.contains(&pin.label) && label.contains("Offline"));
    click(&mut rt, "unpin-missing:0");
    settle(&mut rt);
    assert!(rt.state.settings.pinned_tabs.is_empty());
    assert!(!has(&rt, "terminal-section-header:pinned"));
}

#[test]
fn closing_a_session_or_tab_clears_only_its_pins_and_saves_the_change() {
    let (mut ws, _rx) = drawn_terminals();
    let window = window_id("other", 1);
    for host in [0, 1] {
        ws.toggle_pin_in_rail(&ws.tab_target(host, "other", &window).unwrap());
    }
    let keep = ws.settings.pinned_tabs[0].clone();
    let mut rt = runtime_at(ws, (1024., 900.));
    settle(&mut rt);
    assert!(has(&rt, "terminal-section-header:pinned"));
    rt.update(|s, tx| {
        let mut model = s.hosts[1].model.clone();
        model.sessions.retain(|s| s.session_id != "other");
        model.views.remove("other");
        *s.hosts[1].connection.model.lock().unwrap() = model;
        s.sync(1, tx);
    });
    settle(&mut rt);
    assert_eq!(rt.state.settings.pinned_tabs, [keep]);
    assert!(!has(&rt, "unpin-missing:1"));
    rt.update(|s, tx| {
        let mut model = s.hosts[0].model.clone();
        close_window(&mut model, "other", &window);
        *s.hosts[0].connection.model.lock().unwrap() = model;
        s.sync(0, tx);
    });
    settle(&mut rt);
    assert!(!has(&rt, "terminal-section-header:pinned"));
    assert!(rt.state.settings.pinned_tabs.is_empty());
    let saved = rex_rune::settings::Settings::load(&rt.state.settings_path).unwrap();
    assert!(saved.pinned_tabs.is_empty());
}

#[test]
fn a_pin_survives_reloading_a_transferred_tab_in_either_layout_order() {
    for later in ["s", "other"] {
        let (mut ws, _rx) = drawn_terminals();
        let window = window_id("s", 1);
        ws.toggle_pin_in_rail(&ws.tab_target(0, "s", &window).unwrap());
        let views = &mut ws.hosts[0].model.views;
        let moved = views.get_mut("s").unwrap().windows.pop().unwrap();
        views.get_mut("other").unwrap().windows.push(moved);
        let pending = views.remove(later).unwrap();
        let mut tx = rune::Tx::default();
        ws.sync_tabs(0, &mut tx);
        assert_eq!(ws.settings.pinned_tabs.len(), 1);
        ws.hosts[0].model.views.insert(later.into(), pending);
        ws.sync_tabs(0, &mut tx);
        assert_eq!(ws.pin_index(0, "other", &window), Some(0));
    }
}

#[test]
fn a_returning_pin_keeps_its_place_after_a_move_or_undo_until_the_next_edit() {
    for edit in [false, true] {
        let (mut ws, _rx) = drawn_terminals();
        let mut tx = rune::Tx::default();
        let window = window_id("s", 1);
        for host in [0, 1] {
            ws.toggle_pin_in_rail(&ws.tab_target(host, "s", &window).unwrap());
        }
        let original = ws.settings.pinned_tabs.clone();
        // Another client moved the tab. Even with both layouts loaded, the
        // destination can still show the version from before the transfer.
        let mut returning = Vec::new();
        for (host, to) in [(0, "other"), (1, "s")] {
            let views = &mut ws.hosts[host].model.views;
            let tab = views.get_mut("s").unwrap().windows.pop().unwrap();
            returning.push((host, to, tab));
            ws.sync_tabs(host, &mut tx);
            assert_eq!(ws.settings.pinned_tabs, original[host + 1..]);
        }
        if edit {
            ws.toggle_pin_in_rail(&ws.tab_target(0, "s", &window_id("s", 0)).unwrap());
        }
        let expected = if edit {
            ws.settings.pinned_tabs.clone()
        } else {
            original
        };
        for (host, to, tab) in returning {
            let views = &mut ws.hosts[host].model.views;
            views.get_mut(to).unwrap().windows.push(tab);
            ws.sync_tabs(host, &mut tx);
        }
        assert_eq!(ws.settings.pinned_tabs, expected);
        let saved = rex_rune::settings::Settings::load(&ws.settings_path).unwrap();
        assert_eq!(saved.pinned_tabs, expected);
    }
}

#[test]
fn pin_and_unpin_from_the_task_menu() {
    let (ws, _rx) = drawn_terminals();
    let mut rt = runtime_at(ws, (1024., 1180.));
    settle(&mut rt);
    let key = format!("terminal:0:third:{}", window_id("third", 0));
    for (label, pinned) in [("Pin tab", true), ("Unpin tab", false)] {
        secondary_click(&mut rt, &key);
        settle(&mut rt);
        click(&mut rt, &format!("entry:{label}"));
        settle(&mut rt);
        assert_eq!(has(&rt, "terminal-section-header:pinned"), pinned);
        assert_eq!(
            has(
                &rt,
                &format!("terminal-attention:0:{}", window_id("third", 0))
            ),
            pinned
        );
        assert_eq!(keys(&rt, "terminal:").len(), 12);
    }
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn return_to_current_task_only_appears_when_scrolled_away() {
    let (mut ws, _rx) = drawn_terminals();
    unread(&mut ws, 1);
    let paused = TerminalProgress::Paused(Some(40));
    ws.hosts[0].model.progress.insert("s-0-0".into(), paused);
    let mut rt = runtime_at(ws, (1024., 480.));
    settle(&mut rt);
    // The active task starts below the fold. Bring it back, then scroll it
    // under the sticky header. Neither direction changes the active tab.
    let current = rt.state.row_on_screen().unwrap();
    for delta in [0., -10000., 10000.] {
        if delta != 0. {
            scroll_list(&mut rt, delta);
        }
        assert!(has(&rt, "return-to-task"), "scroll {delta}");
        click(&mut rt, "return-to-task");
        settle(&mut rt);
        assert!(!has(&rt, "return-to-task"), "after scroll {delta}");
        assert_eq!(rt.state.row_on_screen().unwrap(), current);
    }
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn compact_sections_keep_their_tasks_and_pins_are_listed_once() {
    let (mut ws, _rx) = drawn_terminals();
    let target = ws.tab_target(0, "s", &window_id("s", 0)).unwrap();
    ws.toggle_pin_in_rail(&target);
    let mut rt = runtime_at(ws, (1024., 1180.));
    settle(&mut rt);
    assert!(has(&rt, "terminal-section-header:pinned"));
    let count = keys(&rt, "terminal:").len();
    assert_eq!(count, 12);
    for section in ["ready", "needs-you"] {
        click(&mut rt, &format!("terminal-section-header:{section}"));
        settle(&mut rt);
        assert_eq!(keys(&rt, "terminal:").len(), count);
    }
    let pinned = format!("terminal:0:s:{}", window_id("s", 0));
    let height = super::pane_verb_tests::rect(&rt, &pinned)[3];
    click(&mut rt, "terminal-section-header:pinned");
    settle(&mut rt);
    assert!(super::pane_verb_tests::rect(&rt, &pinned)[3] > height);
    click(
        &mut rt,
        &format!("terminal-project:0:{}", window_id("s", 0)),
    );
    settle(&mut rt);
    assert!(matches!(
        &rt.state.panel.as_ref().unwrap().kind,
        PanelKind::ProjectIcon(_)
    ));
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn what_he_started_by_voice_stands_with_the_other_tasks() {
    let (mut ws, _rx) = drawn_terminals();
    let now = Instant::now();
    let target = ws.tab_target(0, "s", &window_id("s", 0)).unwrap();
    ws.toggle_pin_in_rail(&target);
    let before = ws.sidebar_sections(now);
    let places = |sections: &[(Group, Vec<crate::app::terminals::Listed>)]| -> Vec<_> {
        let rows = sections.iter().flat_map(|(group, rows)| {
            let key = crate::app::terminal_list::key(*group);
            rows.iter()
                .map(move |l| (key, l.host, l.terminal.window.clone()))
        });
        rows.collect()
    };
    for host in 0..2 {
        for terminal in ws.terminals(host, now) {
            report(&mut ws, host, &terminal.blocks[0], fact("voice", "1", 7));
        }
    }
    let after = ws.sidebar_sections(now);
    let spoken = after.iter().flat_map(|(_, rows)| rows);
    assert!(spoken.filter(|l| l.terminal.facts.voice).count() > 2);
    assert_eq!(places(&after), places(&before));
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
    let row = format!("terminal:0:s:{}", window_id("s", 1));
    let [x, y, w, h] = super::pane_verb_tests::rect(&rt, &row);
    rt.update(|s, _| s.tab_menu(0, "s", &window_id("s", 1), (x + w * 0.6, y + h * 0.5)));
    settle(&mut rt);
    camera.snap(&mut rt, "terminal-menu");
    rt.update(|s, tx| s.close_panel(tx));
    // Its find field: the terminals seen last, then the others under the same sections.
    rt.update(|s, _| {
        look_at(
            s,
            &[
                (0, "third", 0),
                (1, "other", 1),
                (0, "other", 0),
                (1, "s", 1),
                (0, "third", 1),
                (0, "s", 0),
            ],
        );
        s.switch_or_find();
    });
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

#[test]
fn pinned_lists_what_needs_him_then_what_stopped_then_what_runs() {
    let (ws, _rx) = pinned_in_each_state();
    let mut rt = runtime_at(ws, (1024., 900.));
    settle(&mut rt);
    let id = |(h, s, i): (usize, &str, usize)| format!("{h}:{}", window_id(s, i));
    let (checkout, guide, walnut, schema, index) = (
        (0, "third", 1),
        (1, "s", 1),
        (1, "third", 0),
        (0, "third", 0),
        (1, "other", 1),
    );
    let pinned = |ws: &Workspace| -> Vec<String> {
        let (group, rows) = ws.sidebar_sections(Instant::now()).remove(0);
        assert!(group == Group::Pinned);
        rows.iter()
            .map(|l| format!("{}:{}", l.host, l.terminal.window))
            .collect()
    };
    let dot = |rt: &Runtime<Workspace>, tab| has(rt, &format!("terminal-attention:{}", id(tab)));
    assert_eq!(
        pinned(&rt.state),
        [schema, walnut, index, checkout, guide].map(id)
    );
    for (tab, shown) in [
        (schema, true),
        (walnut, true),
        (index, true),
        (checkout, false),
        (guide, false),
    ] {
        assert_eq!(dot(&rt, tab), shown, "{tab:?}");
    }
    assert!(
        !has(&rt, &format!("terminal-fresh:{}", id(index))),
        "one dot says it"
    );

    // Work that starts again loses its dot and goes back to its place among what runs.
    let set = |rt: &mut Runtime<Workspace>, block: &'static str, state| {
        rt.update(move |s, _| {
            record(s, 1, block, (state, ""), Instant::now(), 0);
            s.relist();
        });
        settle(rt);
    };
    set(&mut rt, "third-0-0", ProgramState::Working);
    assert_eq!(
        pinned(&rt.state),
        [schema, index, checkout, guide, walnut].map(id)
    );
    assert!(!dot(&rt, walnut));

    // A task goes on while its subtask works.
    let owner = 7;
    rt.update(move |s, _| {
        report(s, 1, "s-0-0", fact("opener", "other-1-0", owner));
        s.unseen_done
            .remove(&(s.hosts[1].id, window_id("other", 1)));
        s.relist();
    });
    set(&mut rt, "s-0-0", ProgramState::Working);
    assert!(!dot(&rt, index));
    set(&mut rt, "s-0-0", ProgramState::Done);
    assert!(dot(&rt, index));

    // Until its host has told the status, a tab isn't called stopped.
    rt.update(|s, _| {
        let model = &mut s.hosts[1].model;
        model.activity_reading = true;
        model.status_read.remove("other-1-0");
        s.relist();
    });
    settle(&mut rt);
    assert!(!dot(&rt, index));
    rt.update(|s, _| {
        s.hosts[1].model.status_read.insert("other-1-0".into());
        s.relist();
    });
    settle(&mut rt);
    assert!(dot(&rt, index));

    // A pass that couldn't read it doesn't tell either.
    rt.update(|s, _| {
        let model = &mut s.hosts[1].model;
        model.activity_reading = false;
        model.activity_incomplete = true;
        model.status_read.remove("other-1-0");
        s.relist();
    });
    settle(&mut rt);
    assert!(!dot(&rt, index));
    rt.update(|s, _| {
        s.hosts[1].model.activity_incomplete = false;
        s.relist();
    });
    settle(&mut rt);
    assert!(dot(&rt, index));

    // A muted tab says nothing.
    rt.update(|s, tx| {
        let target = s.tab_target(1, "other", &window_id("other", 1)).unwrap();
        s.perform(Intent::Window(target, TabAction::Mute), tx);
        s.relist();
    });
    settle(&mut rt);
    assert!(!dot(&rt, index));
}

/// Pinned with a task in each state, at 1024x640 and twice the scale. Run individually with
/// REX_TEST_SNAP_DIR.
#[test]
fn pinned_status_draw() {
    let Some(mut camera) = super::pane_verb_tests::Camera::new() else {
        return;
    };
    let (mut ws, _rx) = pinned_in_each_state();
    let size = (1024., 640.);
    ws.viewport = [size.0, size.1];
    ws.settings.sidebar_width = 271.;
    let mut rt = super::pane_verb_tests::studio(ws, size, Env::new(true, 2.), true);
    settle(&mut rt);
    camera.snap(&mut rt, "pinned");
    click(&mut rt, "terminal-section-header:pinned");
    rt.pointer_move(700., 300.);
    settle(&mut rt);
    camera.snap(&mut rt, "pinned-open");
}

/// Five pinned tasks, in this order: two that work, a read result, a question and a new result.
fn pinned_in_each_state() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx) = drawn_terminals();
    let now = Instant::now();
    for (host, block, name, state, said) in [
        (
            0,
            "third-1-0",
            "Shop: Speed up checkout",
            ProgramState::Working,
            "Measuring the slow query.",
        ),
        (
            1,
            "s-1-0",
            "Docs: Rewrite the guide",
            ProgramState::Working,
            "Writing the second chapter.",
        ),
        (
            1,
            "third-0-0",
            "Desk: Compare walnut tones",
            ProgramState::Done,
            "The darker stain fits best.",
        ),
        (
            0,
            "third-0-0",
            "Shop: Plan the schema",
            ProgramState::Blocked,
            "Run the migration on staging?",
        ),
        (
            1,
            "other-1-0",
            "Search: Rebuild the index",
            ProgramState::Done,
            "The index is back.",
        ),
    ] {
        report(&mut ws, host, block, title(name));
        record(&mut ws, host, block, (state, said), now, 300);
        let (session, i) = (session_of(block), block.split('-').nth(1).unwrap());
        let window = window_id(session, i.parse().unwrap());
        ws.unseen_done.remove(&(ws.hosts[host].id, window.clone()));
        let target = ws.tab_target(host, session, &window).unwrap();
        ws.toggle_pin_in_rail(&target);
    }
    ws.unseen_done
        .insert((ws.hosts[1].id, window_id("other", 1)));
    ws.relist();
    (ws, rx)
}

/// A task whose subtasks work, are done and ask, at 1024x1000 and twice the scale. Run
/// individually with REX_TEST_SNAP_DIR.
#[test]
fn subtasks_draw() {
    let Some(mut camera) = super::pane_verb_tests::Camera::new() else {
        return;
    };
    for (height, name) in [(1000., "subtasks"), (640., "subtasks-low")] {
        draw_subtasks(&mut camera, height, name);
    }
}

fn draw_subtasks(camera: &mut super::pane_verb_tests::Camera, height: f32, shot: &str) {
    let (mut ws, _rx) = drawn_terminals();
    let size = (1024., height);
    ws.viewport = [size.0, size.1];
    ws.settings.sidebar_width = 271.;
    let tab = ws.tab_target(0, "other", &window_id("other", 1)).unwrap();
    ws.snooze_tab(&tab, crate::app::snooze::When::Hours(2));
    report(&mut ws, 1, "other-1-0", title("Launch: main"));
    report(&mut ws, 1, "other-1-0", status(ProgramState::Working, None));
    for (block, name, state) in [
        ("s-1-0", "Launch: meetings", ProgramState::Working),
        ("s-0-0", "Launch: jobs", ProgramState::Working),
        ("third-0-0", "Launch: search", ProgramState::Done),
        ("other-0-1", "Launch: uploads", ProgramState::Done),
    ] {
        report(&mut ws, 1, block, title(name));
        report(&mut ws, 1, block, fact("opener", "other-1-0", 7));
        report(&mut ws, 1, block, status(state, None));
    }
    let mut rt = super::pane_verb_tests::studio(ws, size, Env::new(true, 2.), true);
    settle(&mut rt);
    camera.snap(&mut rt, &format!("{shot}-work"));
    rt.update(|s, _| {
        report(s, 1, "s-1-0", status(ProgramState::Blocked, None));
        let records = s.hosts[1].model.activity.get_mut("s-1-0").unwrap();
        records.get_mut("").unwrap().msg = Some("Which calendar should I connect first?".into());
    });
    settle(&mut rt);
    camera.snap(&mut rt, &format!("{shot}-ask"));
    click_delegates(&mut rt, &format!("1:{}", window_id("other", 1)));
    camera.snap(&mut rt, &format!("{shot}-open"));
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
fn the_screen_stays_with_an_undone_tab_when_its_host_reports_the_close_late() {
    use rex_rune::settings::interface::CloseConfirm;
    // Whether the screen moves on once the host reports the close of the nth row.
    let moves_on = |nth: usize, undone: bool| -> Option<bool> {
        let (mut ws, rx, _base) = by_state();
        ws.settings.interface.close_confirm = CloseConfirm::Never;
        ws.settings.running_open = true;
        let mut tx = rune::Tx::default();
        let mut queues = vec![std::collections::VecDeque::new(); 2];
        for h in 0..2 {
            let model = &mut ws.hosts[h].model;
            model.protocol.api_revision = Some(37);
            model.attached.extend(model.views.keys().cloned());
            *ws.hosts[h].connection.model.lock().unwrap() = ws.hosts[h].model.clone();
            ws.sync(h, &mut tx);
        }
        let row = ws.shown_rows(Instant::now()).get(nth)?.clone();
        let host = ws.host_index(row.host).unwrap();
        ws.select_window(host, row.session.clone(), row.window.clone(), &mut tx);
        for (h, arrived) in take_requests(&rx, &mut queues) {
            deliver(&mut ws, h, arrived, false, &mut tx);
        }
        let target = ws.tab_target(host, &row.session, &row.window).unwrap();
        ws.perform(Intent::Window(target, TabAction::Close), &mut tx);
        if undone {
            assert!(ws.undo_last_close(&mut tx));
        }
        let closed = Delivery::Closed {
            session: row.session,
            window: row.window,
            asked: true,
        };
        deliver(&mut ws, host, closed, false, &mut tx);
        Some(ws.navigation.pending.is_some())
    };
    let moved: Vec<bool> = (0..).map_while(|nth| moves_on(nth, false)).collect();
    assert!(moved.contains(&true));
    assert!((0..moved.len()).all(|nth| moves_on(nth, true) == Some(false)));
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
        ws.settings.running_open = rng.below(2) == 0;
        let mut tx = rune::Tx::default();
        let mut queues: Vec<std::collections::VecDeque<Delivery>> = vec![Default::default(); 2];
        let pinned = window_id("s", 0);
        if run % 2 == 0 {
            ws.toggle_pin_in_rail(&ws.tab_target(0, "s", &pinned).unwrap());
        }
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
                    let live = ws.hosts[0].model.window_in("s", Some(&pinned)).is_some();
                    assert_eq!(!ws.settings.pinned_tabs.is_empty(), run % 2 == 0 && live);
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

/// Another order of the machines is another order of their rows, and a close goes by that one.
#[test]
fn moving_a_machine_moves_the_rows_a_close_goes_by() {
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    let on = ws.shown_rows(Instant::now()).remove(0);
    ws.aim_screen(Some(on));
    let rows = |ws: &Workspace| ws.terminal_list.screen_terminal.clone().unwrap().rows;
    let before = rows(&ws);
    let [first, second] = [0, 1].map(|i| ws.hosts[i].id);
    ws.move_host(first, second, &mut rune::Tx::default());
    assert_ne!(rows(&ws), before);
    assert_eq!(rows(&ws), ws.shown_rows(Instant::now()));
}

/// The terminal on screen that moves, to Background or back, leaves the screen to the row
/// below it, as its close would, before its host moves it. Another terminal's move leaves the
/// screen alone.
#[test]
fn a_move_leaves_the_screen_to_the_next_row() {
    let setup = || {
        let (mut ws, rx, _base) = with_background();
        for machine in &mut ws.hosts {
            machine.model.protocol.api_revision = Some(22);
            machine.model.connection_epoch = 7;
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
    // Back out of the background session.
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
    let mut combined = 0;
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
        let updates = [
            crate::app::workspace::HostUpdates::default(),
            crate::app::workspace::HostUpdates::default(),
        ];
        let mut queued = [None, None];
        let mut typed = String::new();
        let mut aim = SEARCHES[rng.below(SEARCHES.len())];
        let budget = 10 + rng.below(80);
        let mut step = 0;
        loop {
            step += 1;
            assert!(step < 4096, "a closed or idle search must finish its reads");
            let acting = step <= budget;
            let busy = (0..2).any(|h| !rx[h].is_empty() || !reading[h].is_empty());
            if !acting && !busy && queued.iter().all(Option::is_none) {
                break;
            }
            let h = rng.below(2);
            let shared = ws.hosts[h].connection.model.clone();
            let host = ws.hosts[h].id;
            let mut wake = || {
                if let Some(sync) = updates[h].schedule(host) {
                    assert!(queued[h].replace(sync).is_none());
                } else {
                    combined += 1;
                }
            };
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
                    wake();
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
                    wake();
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
                    wake();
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
            for pending in &mut queued {
                if (!acting || rng.below(3) == 0)
                    && let Some(sync) = pending.take()
                {
                    sync(&mut ws, &mut tx);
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
    assert!(combined > 0, "host replies overlapped before the UI ran");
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
fn a_closed_pane_or_a_click_ends_a_pending_find_without_blocking_typing() {
    use crate::app::{notify::NoteTarget, terminal_search::PendingFind};
    for (click_instead, coalesced) in [(false, false), (true, false), (true, true)] {
        let (mut ws, rx) = tabbed_workspace("split");
        let (sender, sent) = flume::unbounded();
        live_terminal(&mut ws, "block:b", &sender);
        let (other, wrong) = flume::unbounded();
        live_terminal(&mut ws, "block:c", &other);
        let tab = NoteTarget {
            host: ws.hosts[0].id,
            session: "s".into(),
            window: Some("split".into()),
        };
        ws.pending_find = Some(PendingFind::new(tab, "block:c".into(), None));
        let mut rt = polled_runtime(ws);
        settle(&mut rt);
        assert_eq!(
            focus_requests(std::slice::from_ref(&rx)),
            [json!("block:c")]
        );
        if click_instead {
            click(&mut rt, "grid:block:b");
            assert_eq!(
                focus_requests(std::slice::from_ref(&sent)),
                [json!("block:b")]
            );
            let id = rx
                .try_iter()
                .find_map(|cmd| match cmd {
                    HostCommand::FocusSettled(id) => Some(id),
                    _ => None,
                })
                .unwrap();
            if !coalesced {
                rt.update(|s, _| {
                    s.hosts[0].model.views.get_mut("s").unwrap().windows[1].focused_block_id =
                        Some("block:c".into());
                });
                settle(&mut rt);
                press(&mut rt, Key::Text("z".into()));
                assert!(sent_keys(&wrong).is_empty());
            }
            rt.update(|s, _| {
                let model = &mut s.hosts[0].model;
                model.views.get_mut("s").unwrap().windows[1].focused_block_id =
                    Some("block:b".into());
                model.focus_settled = id;
            });
        } else {
            rt.update(|s, _| {
                let layer = &mut s.hosts[0].model.views.get_mut("s").unwrap().windows[1].layers[0];
                layer.blocks.pop();
                layer.layout = serde_json::from_value(json!({"block_id":"block:b"})).unwrap();
            });
        }
        settle(&mut rt);
        assert!(rt.state.pending_find.is_none(), "click={click_instead}");
        press(&mut rt, Key::Text("x".into()));
        assert!(sent_keys(&sent).iter().any(|p| p["text"] == "x"));
    }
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
    for (h, block, message, ago) in [
        (1, "other-0-0", "Allow the edit?", 120),
        (1, "other-0-1", "Which branch?", 600),
        (0, "third-0-0", "Run the migration?", 90),
    ] {
        record(
            &mut ws,
            h,
            block,
            (ProgramState::Blocked, message),
            base,
            ago,
        );
    }
    ws.activity_times.clear();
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
    let next_waiting = |rt: &mut Runtime<Workspace>| {
        rt.update(|s, tx| {
            assert!(crate::app::actions::run(
                s,
                crate::app::actions::NEXT_WAITING,
                &Value::Null,
                tx
            ));
        });
    };
    // From a terminal outside the list: its first, on host 1. Repeats while it settles go on
    // from there, and wrap.
    next_waiting(&mut rt);
    assert_eq!(heading_to(&rt.state), Some((h1, window_id("other", 0))));
    next_waiting(&mut rt);
    assert_eq!(heading_to(&rt.state), Some((h0, window_id("third", 0))));
    next_waiting(&mut rt);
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
    next_waiting(&mut rt);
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
    next_waiting(&mut rt);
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
    rt.update(|s, _| s.terminal_list.show_terminal_keys = true);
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
        let (x, y) = (r[0] + 10., r[1] + r[3] / 2.);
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
    let target = ws.tab_target(0, "s", &moved).unwrap();
    ws.toggle_pin_in_rail(&target);
    ws.snooze_tab(&target, crate::app::snooze::When::Hours(24));
    let id = ws.hosts[0].id;
    ws.terminal_list
        .moving_tabs
        .insert((id, moved.clone()), "s".into());
    // The host may answer something else first, its source's layout still listing the tab.
    ws.sync_tabs(0, &mut tx);
    assert!(
        ws.terminal_list
            .moving_tabs
            .contains_key(&(id, moved.clone()))
    );
    let tab = take(&mut ws, "s", &moved);
    ws.sync_tabs(0, &mut tx);
    assert!(ws.tab_highlighted(0, &moved), "a move is not a close");
    assert_eq!(ws.settings.pinned_tabs.len(), 1);
    assert_eq!(ws.snooze(0, &moved).unwrap().tab.session, "s");
    ws.hosts[0]
        .model
        .views
        .get_mut("other")
        .unwrap()
        .windows
        .push(tab);
    ws.sync_tabs(0, &mut tx);
    assert!(ws.tab_highlighted(0, &moved) && ws.terminal_list.moving_tabs.is_empty());
    assert_eq!(ws.pin_index(0, "other", &moved), Some(0));
    assert_eq!(ws.snooze(0, &moved).unwrap().tab.session, "other");
    // Closed: no layout lists it any more.
    take(&mut ws, "other", &moved);
    ws.sync_tabs(0, &mut tx);
    assert!(!ws.tab_highlighted(0, &moved));
    assert!(ws.settings.pinned_tabs.is_empty());
    assert!(ws.snooze(0, &moved).is_none());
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
/// palette and on a light one, 200 pt wide, overflowing with Running open, and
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
        ws.settings.running_open = open;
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

#[path = "../project_context_tests.rs"]
mod project_context_tests;
