//! Headless UI and input-routing tests + real-font captures for Answer Stack and Quick Preview.
use super::pane_verb_tests::{Camera, rect};
use super::*;
use crate::app::{input, overlay::Target, poll};
use rex_rune::{
    connection::{
        Command, Connection, HostCommand, OverlayWindows, TerminalSender, VisibleWindow,
        activity::{BlockedKind, ProgramState, StatusRecord, time::Age},
    },
    terminal::Renderer,
};
use serde_json::json;
use std::sync::Arc;

fn add_terminal(
    ws: &mut Workspace,
    host: usize,
    session: &str,
    block: &str,
    sender: &flume::Sender<HostCommand>,
    size: (u16, u16),
    output: &[u8],
) {
    let (cols, rows) = size;
    let connection = Connection {
        model: Default::default(),
        commands: TerminalSender::new(sender.clone(), session.into(), block.into()),
        wake: flume::unbounded().1,
    };
    let mut terminal = ghostty_vt::Terminal::new(ghostty_vt::TerminalOptions {
        cols,
        rows,
        ..Default::default()
    })
    .unwrap();
    terminal.vt_write(output);
    {
        let mut m = connection.model.lock().unwrap();
        m.connected = true;
        m.control_connected = true;
        m.frame = Some(Arc::new(Renderer::new().unwrap().frame(&terminal).unwrap()));
    }
    let host_id = ws.hosts[host].id;
    ws.hosts[host]
        .model
        .terminals
        .insert(block.to_owned(), connection.clone());
    let mut term = crate::app::term::Term::new(connection);
    term.refresh();
    ws.terminals.insert((host_id, block.to_owned()), term);
}

fn set_status(
    ws: &mut Workspace,
    host: usize,
    block: &str,
    status: (ProgramState, Option<BlockedKind>),
    title: &str,
    message: Option<&str>,
    age_secs: u64,
) {
    let (state, kind) = status;
    ws.hosts[host].model.activity.insert(
        block.into(),
        [(
            String::new(),
            StatusRecord {
                state,
                kind,
                app: Some("claude".into()),
                title: Some(title.into()),
                msg: message.map(str::to_owned),
                age: Some(Age {
                    observed: std::time::Instant::now(),
                    initial: std::time::Duration::from_secs(age_secs),
                    reported: false,
                }),
                live: true,
                ..Default::default()
            },
        )]
        .into(),
    );
    ws.hosts[host]
        .model
        .programs
        .insert(block.into(), "claude".into());
}

fn overlay_fixture() -> (
    Workspace,
    Vec<flume::Receiver<HostCommand>>,
    flume::Receiver<HostCommand>,
    flume::Sender<HostCommand>,
) {
    let mut ws = workspace_hosts(2);
    ws.window_focused = true;
    ws.settings.notifications.system_notifications = false;
    ws.settings.hosts[0].label = "workstation".into();
    ws.settings.hosts[0].endpoint = "unix:///tmp/local.sock".into();
    ws.settings.hosts[1].label = "build-host".into();
    ws.settings.hosts[1].endpoint = "ssh://dev@build-host".into();
    ws.settings.hosts[1].icon = Some("server".into());

    let receivers = (0..2).map(|h| capture_host(&mut ws, h)).collect();
    let (term_tx, term_rx) = flume::unbounded();

    // Host 0: foreground tab "front", plus one waiting tab "wait1" in background session.
    {
        let m = &mut ws.hosts[0].model;
        m.connected = true;
        m.activity_reading = false;
        m.sessions = vec![session("s0"), session("bg0")];
        m.selected = Some("s0".into());
        m.views.insert(
            "s0".into(),
            serde_json::from_value(json!({
                "session_id": "s0",
                "revision": 1,
                "active_window_id": "front",
                "windows": [
                    {
                        "window_id": "front",
                        "label": "workspace-main",
                        "focused_block_id": "block:front",
                        "layers": [{"kind":"tiled", "layout":{"block_id":"block:front"}, "blocks":[{"block_id":"block:front"}]}]
                    },
                    {
                        "window_id": "preview0",
                        "label": "ci-logs",
                        "focused_block_id": "block:preview0",
                        "layers": [{"kind":"tiled", "layout":{"block_id":"block:preview0"}, "blocks":[{"block_id":"block:preview0"}]}]
                    }
                ]
            }))
            .unwrap(),
        );
        m.views.insert(
            "bg0".into(),
            serde_json::from_value(json!({
                "session_id": "bg0",
                "revision": 1,
                "active_window_id": "wait1",
                "windows": [
                    {
                        "window_id": "wait1",
                        "label": "Deploy staging",
                        "focused_block_id": "block:wait1",
                        "layers": [{"kind":"tiled", "layout":{"block_id":"block:wait1"}, "blocks":[{"block_id":"block:wait1"}]}]
                    }
                ]
            }))
            .unwrap(),
        );
    }

    // Host 1: two waiting tabs ("wait2", "wait3") and one Done tab ("done1").
    {
        let m = &mut ws.hosts[1].model;
        m.connected = true;
        m.activity_reading = false;
        m.sessions = vec![session("s1")];
        m.selected = Some("s1".into());
        m.views.insert(
            "s1".into(),
            serde_json::from_value(json!({
                "session_id": "s1",
                "revision": 1,
                "active_window_id": "done1",
                "windows": [
                    {
                        "window_id": "done1",
                        "label": "Tests green",
                        "focused_block_id": "block:done1",
                        "layers": [{"kind":"tiled", "layout":{"block_id":"block:done1"}, "blocks":[{"block_id":"block:done1"}]}]
                    },
                    {
                        "window_id": "wait2",
                        "label": "Database migration",
                        "focused_block_id": "block:wait2",
                        "layers": [{"kind":"tiled", "layout":{"block_id":"block:wait2"}, "blocks":[{"block_id":"block:wait2"}]}]
                    },
                    {
                        "window_id": "wait3",
                        "label": "Release tag review",
                        "focused_block_id": "block:wait3",
                        "layers": [{"kind":"tiled", "layout":{"block_id":"block:wait3"}, "blocks":[{"block_id":"block:wait3"}]}]
                    }
                ]
            }))
            .unwrap(),
        );
    }

    add_terminal(
        &mut ws,
        0,
        "s0",
        "block:front",
        &term_tx,
        (80, 24),
        b"$ cargo test --locked\r\nAll 42 suites running in workspace...\r\n",
    );
    add_terminal(
        &mut ws,
        0,
        "bg0",
        "block:wait1",
        &term_tx,
        (88, 28),
        b"\x1b[1;36mClaude Code\x1b[0m  \x1b[33mApproval requested\x1b[0m\r\n\r\nRun `terraform apply -var-file=staging.tfvars`?\r\n  [1] Approve once\r\n  [2] Deny\r\n> ",
    );
    add_terminal(
        &mut ws,
        1,
        "s1",
        "block:wait2",
        &term_tx,
        (88, 28),
        b"Run migration 042_add_overlay_indices.sql?\r\n> ",
    );
    add_terminal(
        &mut ws,
        1,
        "s1",
        "block:wait3",
        &term_tx,
        (88, 28),
        b"Confirm release tag v0.20.2?\r\n> ",
    );
    add_terminal(
        &mut ws,
        1,
        "s1",
        "block:done1",
        &term_tx,
        (84, 26),
        b"\x1b[32mDone\x1b[0m cargo clippy --all-targets: 0 warnings\r\n\r\nFinished in 4.21s.\r\n$ ",
    );
    add_terminal(
        &mut ws,
        0,
        "s0",
        "block:preview0",
        &term_tx,
        (84, 26),
        b"CI logs: building linux-x86_64 nix flake...\r\n$ ",
    );

    set_status(
        &mut ws,
        0,
        "block:front",
        (ProgramState::Working, None),
        "Workspace",
        Some("Running tests"),
        12,
    );
    set_status(
        &mut ws,
        0,
        "block:wait1",
        (ProgramState::Blocked, Some(BlockedKind::Permission)),
        "Deploy staging",
        Some("Approve terraform apply?"),
        420,
    );
    set_status(
        &mut ws,
        1,
        "block:wait2",
        (ProgramState::Blocked, Some(BlockedKind::Question)),
        "Database migration",
        Some("Apply migration 042?"),
        240,
    );
    set_status(
        &mut ws,
        1,
        "block:wait3",
        (ProgramState::Blocked, Some(BlockedKind::Question)),
        "Release tag review",
        Some("Confirm release tag?"),
        90,
    );
    set_status(
        &mut ws,
        1,
        "block:done1",
        (ProgramState::Done, None),
        "Tests green",
        Some("0 warnings"),
        180,
    );
    ws.unseen_done.insert((ws.hosts[1].id, "done1".into()));

    (ws, receivers, term_rx, term_tx)
}

fn settle(rt: &mut Runtime<Workspace>) {
    for _ in 0..4 {
        rt.update(|s, tx| {
            crate::app::poll(s, 0., tx);
        });
        for _ in 0..20 {
            rt.frame(1. / 60.);
        }
    }
}

fn drain_hosts(rx: &[flume::Receiver<HostCommand>]) -> Vec<(usize, HostCommand)> {
    let mut out = Vec::new();
    for (i, r) in rx.iter().enumerate() {
        for cmd in r.try_iter() {
            out.push((i, cmd));
        }
    }
    out
}

/// What the host was asked last to stream for the overlay: the tab on screen, and the next one.
fn streams(
    commands: &[(usize, HostCommand)],
    host: usize,
) -> Option<(Option<String>, Option<String>)> {
    let tab = |window: &Option<VisibleWindow>| window.clone().and_then(|window| window.window);
    commands
        .iter()
        .rev()
        .find_map(|(h, command)| match command {
            HostCommand::OverlayWindows(OverlayWindows { shown, next }) if *h == host => {
                Some((tab(shown), tab(next)))
            }
            _ => None,
        })
}

fn tabs(shown: Option<&str>, next: Option<&str>) -> Option<(Option<String>, Option<String>)> {
    Some((shown.map(str::to_owned), next.map(str::to_owned)))
}

/// He looks at the pane that came before he presses a key.
fn look(rt: &mut Runtime<Workspace>) {
    std::thread::sleep(std::time::Duration::from_millis(400));
    settle(rt);
}

fn sent_keys(rx: &flume::Receiver<HostCommand>) -> Vec<(String, String, String)> {
    rx.try_iter()
        .filter_map(|cmd| match cmd {
            HostCommand::Terminal {
                block,
                command: Command::Key(k),
                ..
            } => Some((
                block,
                k["action"].as_str().unwrap_or_default().to_owned(),
                k["key"].as_str().unwrap_or_default().to_owned(),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn answer_stack_opens_without_mutating_selected_slots_or_claiming() {
    let (ws, rx, _term_rx, _tx) = overlay_fixture();
    let h0_selected = ws.hosts[0].model.selected.clone();
    let h1_selected = ws.hosts[1].model.selected.clone();
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);
    let before = drain_hosts(&rx);
    assert!(
        streams(&before, 0).is_none(),
        "it joins no session before he opens it"
    );

    rt.key(KeyEvent {
        key: Key::Command('j'),
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);

    assert!(rt.state.is_answer_stack_open());
    assert!(rt.state.panel.is_none());
    assert_eq!(rt.state.hosts[0].model.selected, h0_selected);
    assert_eq!(rt.state.hosts[1].model.selected, h1_selected);
    assert!(!rt.state.slots.in_workspace());

    let cmds = drain_hosts(&rx);
    assert_eq!(streams(&cmds, 0), tabs(Some("wait1"), None));
    assert_eq!(
        streams(&cmds, 1),
        tabs(None, Some("wait2")),
        "the next one already streams"
    );
    assert!(
        !cmds
            .iter()
            .any(|(_, c)| matches!(c, HostCommand::Claim { .. })),
        "opening Answer Stack must not auto-claim size ownership"
    );
    assert!(
        !cmds
            .iter()
            .any(|(_, c)| matches!(c, HostCommand::Navigate { .. } | HostCommand::Select(_))),
        "opening Answer Stack must not mutate selection or navigate"
    );

    let frame = rect(&rt, "answer-stack");
    assert_eq!((frame[2], frame[3]), (1424., 1024.));
}

/// A tab he never opened has no size here yet, and is drawn whole in the first frame all the same.
#[test]
fn a_pane_he_never_opened_is_whole_in_its_first_frame() {
    let (ws, _rx, _term_rx, _tx) = overlay_fixture();
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    rt.update(|s, tx| s.open_answer_stack(tx));
    rt.frame(1. / 60.);
    let shown = element_text(&rt, "overlay-grid:block:wait1").concat();
    assert!(shown.contains("Approval requested"), "{shown}");
}

/// A warning about an answer stands in front, below the header, and its button works there.
#[test]
fn a_notice_stands_in_front_of_answer_stack() {
    let (ws, _rx, _term_rx, _tx) = overlay_fixture();
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    rt.update(|s, tx| s.open_answer_stack(tx));
    rt.update(|s, _| s.warn("Your answer may not have arrived."));
    settle(&mut rt);

    let [x, y, w, h] = rect(&rt, "toast-1");
    let frame = rect(&rt, "answer-stack");
    let header = rect(&rt, "answer-stack-header");
    assert!(y >= header[1] + header[3], "{y} {header:?}");
    assert!(x + w <= frame[0] + frame[2], "{x} {w} {frame:?}");

    let close = (x + w - 18., y + h / 2.);
    rt.pointer_down(close.0, close.1);
    rt.pointer_up(close.0, close.1);
    settle(&mut rt);
    assert!(rt.state.notices.is_empty());
    assert!(rt.state.is_answer_stack_open());
}

/// Before he opens it, the pane it would open with streams, so it is drawn at once.
#[test]
fn the_first_waiting_pane_streams_before_answer_stack_opens() {
    let (mut ws, rx, _term_rx, _tx) = overlay_fixture();
    ws.hosts[0].model.attached.insert("bg0".into());
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);
    report(&mut rt, |_| {});
    let before = drain_hosts(&rx);
    assert_eq!(streams(&before, 0), tabs(None, Some("wait1")));
    assert!(streams(&before, 1).is_none());
    let touched = |c: &HostCommand| match c {
        HostCommand::Claim { session, .. } => session == "bg0",
        c => matches!(c, HostCommand::Navigate { .. } | HostCommand::Select(_)),
    };
    assert!(!before.iter().any(|(_, c)| touched(c)));

    rt.update(|s, tx| s.open_answer_stack(tx));
    rt.update(|s, tx| s.close_overlay(tx));
    let after = drain_hosts(&rx);
    assert_eq!(streams(&after, 0), tabs(None, Some("wait1")));
    assert_eq!(streams(&after, 1), tabs(None, None));

    report(&mut rt, |s| {
        let work = (ProgramState::Working, None);
        set_status(s, 0, "block:wait1", work, "Deploy staging", None, 0);
    });
    let done = drain_hosts(&rx);
    assert_eq!(streams(&done, 0), tabs(None, None), "it waits no more");
    assert!(!done.iter().any(|(_, c)| touched(c)));
}

#[test]
fn bare_escape_forwards_to_overlay_terminal_and_shift_esc_or_close_dismisses_without_leaking_key_up()
 {
    let (ws, rx, term_rx, _tx) = overlay_fixture();
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);
    let _ = drain_hosts(&rx);
    let _ = sent_keys(&term_rx);

    rt.update(|s, tx| s.open_answer_stack(tx));
    look(&mut rt);
    let _ = drain_hosts(&rx);

    // 1. Bare Escape goes straight to the overlay terminal PTY (press + release), never closes.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.key_up(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);

    assert!(
        rt.state.is_answer_stack_open(),
        "bare Esc must not close overlay"
    );
    let keys = sent_keys(&term_rx);
    assert_eq!(
        keys,
        vec![
            ("block:wait1".into(), "press".into(), "escape".into()),
            ("block:wait1".into(), "release".into(), "escape".into()),
        ]
    );
    // So does the next key, and neither takes the size of the pane.
    rt.key(KeyEvent {
        key: Key::Text("y".into()),
        mods: Mods::default(),
    });
    rt.key_up(KeyEvent {
        key: Key::Text("y".into()),
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(sent_keys(&term_rx).len(), 2);
    assert!(
        !drain_hosts(&rx)
            .iter()
            .any(|(_, c)| matches!(c, HostCommand::Claim { .. }))
    );

    // 2. Shift+Esc dismisses without leaking key-up to PTY.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    rt.key_up(KeyEvent {
        key: Key::Escape,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert!(rt.state.overlay.is_none());
    assert!(
        sent_keys(&term_rx).is_empty(),
        "Shift+Esc release must not leak"
    );
    assert_eq!(streams(&drain_hosts(&rx), 0), tabs(None, None));

    // 3. Ctrl+Shift+W (Linux/Win close chord) dismisses without leaking key-up.
    rt.update(|s, tx| s.open_answer_stack(tx));
    settle(&mut rt);
    let _ = drain_hosts(&rx);
    let _ = sent_keys(&term_rx);
    rt.key(KeyEvent {
        key: Key::Command('w'),
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    });
    rt.key_up(KeyEvent {
        key: Key::Command('w'),
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert!(rt.state.overlay.is_none());
    assert!(
        sent_keys(&term_rx).is_empty(),
        "Ctrl+Shift+W release must not leak"
    );
}

#[test]
fn answer_stack_goes_on_and_back_by_key_and_by_click() {
    let (ws, rx, _term_rx, _tx) = overlay_fixture();
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);
    rt.update(|s, tx| s.open_answer_stack(tx));
    settle(&mut rt);
    let _ = drain_hosts(&rx);
    let front = |rt: &Runtime<Workspace>| rt.state.focused_block().unwrap();
    assert_eq!(front(&rt), "block:wait1");

    let ctrl = |shift, alt| Mods {
        ctrl: true,
        shift,
        alt,
        ..Mods::default()
    };
    press(&mut rt, Key::Command('j'), ctrl(true, false));
    assert_eq!(front(&rt), "block:wait2");
    let sent = drain_hosts(&rx);
    assert_eq!(streams(&sent, 0), tabs(None, None));
    assert_eq!(streams(&sent, 1), tabs(Some("wait2"), Some("wait3")));

    press(&mut rt, Key::Command('j'), ctrl(true, false));
    assert_eq!(front(&rt), "block:wait3");
    assert_eq!(
        streams(&drain_hosts(&rx), 0),
        tabs(None, Some("wait1")),
        "after the last one comes the first"
    );
    press(&mut rt, Key::Command('k'), ctrl(true, false));
    assert_eq!(front(&rt), "block:wait2");
    press(&mut rt, Key::Text("1".into()), ctrl(false, true));
    assert_eq!(front(&rt), "block:wait1");

    click(&mut rt, "answer-stack-back");
    settle(&mut rt);
    assert_eq!(front(&rt), "block:wait3");
    click(&mut rt, "answer-stack-skip");
    settle(&mut rt);
    assert_eq!(front(&rt), "block:wait1");
}

#[test]
fn resolving_front_card_auto_advances_and_last_card_auto_dismisses() {
    let (mut ws, rx, _term_rx, _tx) = overlay_fixture();
    // Leave only two waiting cards: wait1 and wait2.
    ws.hosts[1].model.activity.remove("block:wait3");
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);

    rt.update(|s, tx| s.open_answer_stack(tx));
    settle(&mut rt);
    assert_eq!(rt.state.focused_block().as_deref(), Some("block:wait1"));
    let _ = drain_hosts(&rx);

    // Answer wait1 (Blocked -> Working) and wake host 0.
    rt.update(|s, tx| {
        set_status(
            s,
            0,
            "block:wait1",
            (ProgramState::Working, None),
            "Deploy staging",
            Some("Applying..."),
            0,
        );
        for h in &s.hosts {
            *h.connection.model.lock().unwrap() = h.model.clone();
        }
        s.sync(0, tx);
    });
    settle(&mut rt);

    look(&mut rt);

    assert!(rt.state.is_answer_stack_open());
    assert_eq!(rt.state.focused_block().as_deref(), Some("block:wait2"));
    assert_eq!(streams(&drain_hosts(&rx), 1), tabs(Some("wait2"), None));

    // Answer last waiting card (wait2 -> Done) and wake host 1 -> auto-dismisses!
    rt.update(|s, tx| {
        set_status(
            s,
            1,
            "block:wait2",
            (ProgramState::Done, None),
            "Database migration",
            Some("Done"),
            0,
        );
        for h in &s.hosts {
            *h.connection.model.lock().unwrap() = h.model.clone();
        }
        s.sync(1, tx);
    });
    settle(&mut rt);
    look(&mut rt);

    assert!(rt.state.overlay.is_none());
    assert_eq!(rt.state.focused_block().as_deref(), Some("block:front"));
    assert_eq!(streams(&drain_hosts(&rx), 1), tabs(None, None));
}

/// Split the tab of `block:wait1`: the new pane `block:beside` has the focus, and its agent works.
fn split_waiting_tab(ws: &mut Workspace, term_tx: &flume::Sender<HostCommand>) {
    let window = &mut ws.hosts[0].model.views.get_mut("bg0").unwrap().windows[0];
    window.focused_block_id = Some("block:beside".into());
    window.layers = serde_json::from_value(json!([{
        "kind": "tiled",
        "blocks": [{"block_id": "block:beside"}, {"block_id": "block:wait1"}]
    }]))
    .unwrap();
    add_terminal(ws, 0, "bg0", "block:beside", term_tx, (88, 28), b"> ");
    set_status(
        ws,
        0,
        "block:beside",
        (ProgramState::Working, None),
        "Watch the logs",
        None,
        5,
    );
}

/// The host's worker reports what `change` leaves in host 0's model.
fn report(rt: &mut Runtime<Workspace>, change: impl FnOnce(&mut Workspace)) {
    rt.update(|s, tx| {
        change(s);
        for h in &s.hosts {
            *h.connection.model.lock().unwrap() = h.model.clone();
        }
        s.sync(0, tx);
    });
    settle(rt);
}

fn press(rt: &mut Runtime<Workspace>, key: Key, mods: Mods) {
    let ev = KeyEvent { key, mods };
    rt.key(ev.clone());
    rt.key_up(ev);
    settle(rt);
}

/// The panes that got a key press, and the claimed panes, without those of the tab on screen.
fn typed_and_claimed(
    term_rx: &flume::Receiver<HostCommand>,
    rx: &[flume::Receiver<HostCommand>],
) -> (Vec<String>, Vec<String>) {
    let typed = sent_keys(term_rx)
        .into_iter()
        .filter(|(_, action, _)| action == "press")
        .map(|(block, _, _)| block)
        .collect();
    let claimed = drain_hosts(rx)
        .into_iter()
        .filter_map(|(_, command)| match command {
            HostCommand::Claim {
                session, blocks, ..
            } if session != "s0" => Some(blocks),
            _ => None,
        })
        .flatten()
        .collect();
    (typed, claimed)
}

#[test]
fn answer_stack_shows_and_types_into_the_pane_that_waits() {
    let (mut ws, rx, term_rx, term_tx) = overlay_fixture();
    split_waiting_tab(&mut ws, &term_tx);
    let tab = Target {
        host: ws.hosts[0].id,
        session: "bg0".into(),
        window: "wait1".into(),
    };
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);
    rt.update(|s, tx| s.open_answer_stack(tx));
    look(&mut rt);
    let _ = typed_and_claimed(&term_rx, &rx);

    assert!(has(&rt, "overlay-grid:block:wait1"));
    assert!(!has(&rt, "overlay-grid:block:beside"));
    press(&mut rt, Key::Text("y".into()), Mods::default());
    let typed = |pane: &str| (vec![pane.to_owned()], vec![]);
    assert_eq!(typed_and_claimed(&term_rx, &rx), typed("block:wait1"));

    rt.update(|s, tx| s.answer_stack_step(1, tx));
    look(&mut rt);
    press(&mut rt, Key::Text("y".into()), Mods::default());
    assert_eq!(typed_and_claimed(&term_rx, &rx), typed("block:wait2"));

    // Quick Preview shows the tab as it is: its focused pane, at its own size.
    rt.update(|s, tx| s.open_quick_preview(tab, tx));
    settle(&mut rt);
    assert!(has(&rt, "overlay-grid:block:beside"));
    press(&mut rt, Key::Text("y".into()), Mods::default());
    let focused = || vec!["block:beside".to_owned()];
    assert_eq!(typed_and_claimed(&term_rx, &rx), (focused(), focused()));
}

#[test]
fn a_second_question_in_the_tab_waits_until_the_first_is_answered() {
    let (mut ws, rx, term_rx, term_tx) = overlay_fixture();
    split_waiting_tab(&mut ws, &term_tx);
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);
    rt.update(|s, tx| s.open_answer_stack(tx));
    look(&mut rt);
    press(&mut rt, Key::Text("1".into()), Mods::default());
    let _ = typed_and_claimed(&term_rx, &rx);

    // The newer question speaks for the tab, and the typing stays where it was.
    report(&mut rt, |s| {
        set_status(
            s,
            0,
            "block:beside",
            (ProgramState::Blocked, Some(BlockedKind::Permission)),
            "Watch the logs",
            Some("Delete the old logs?"),
            0,
        );
    });
    press(&mut rt, Key::Text("2".into()), Mods::default());
    assert_eq!(
        typed_and_claimed(&term_rx, &rx),
        (vec!["block:wait1".into()], vec![])
    );

    report(&mut rt, |s| {
        set_status(
            s,
            0,
            "block:wait1",
            (ProgramState::Working, None),
            "Deploy staging",
            None,
            0,
        );
    });
    look(&mut rt);
    assert!(
        has(&rt, "overlay-grid:block:wait2"),
        "the ones that came before it go first"
    );
    for pane in ["wait3", "beside"] {
        rt.update(|s, tx| s.answer_stack_step(1, tx));
        settle(&mut rt);
        assert!(has(&rt, &format!("overlay-grid:block:{pane}")));
    }
}

#[test]
fn docking_the_answer_stack_focuses_the_pane_that_waits() {
    for in_slot in [false, true] {
        dock_focuses_the_waiting_pane(in_slot);
    }
}

fn dock_focuses_the_waiting_pane(in_slot: bool) {
    let (mut ws, rx, _term_rx, term_tx) = overlay_fixture();
    split_waiting_tab(&mut ws, &term_tx);
    ws.settings.experimental.multi_server_workspaces = true;
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);
    if in_slot {
        rt.update(|s, tx| s.split_workspace(rex_rune::slots::SplitAxis::Horizontal, tx));
        settle(&mut rt);
    }
    rt.update(|s, tx| s.open_answer_stack(tx));
    settle(&mut rt);
    let _ = drain_hosts(&rx);

    let ctrl_shift = Mods {
        ctrl: true,
        shift: true,
        ..Mods::default()
    };
    press(&mut rt, Key::Enter, ctrl_shift);
    assert!(rt.state.overlay.is_none());
    report(&mut rt, |s| {
        let visit = s.navigation.pending.as_ref().map(|p| p.id);
        assert_eq!(visit.is_none(), in_slot);
        let model = &mut s.hosts[0].model;
        model.selected = Some("bg0".into());
        model.navigation_result = visit.map(|id| (id, true));
    });
    let focused: Vec<_> = drain_hosts(&rx)
        .into_iter()
        .filter_map(|(_, command)| match command {
            HostCommand::Request { method, payload } if method == "session.focus_block" => {
                payload["block_id"].as_str().map(str::to_owned)
            }
            _ => None,
        })
        .collect();
    assert_eq!(focused, ["block:wait1"]);
}

#[test]
fn ctrl_shift_enter_promotes_answer_stack_target_and_dismisses() {
    let (ws, rx, term_rx, _tx) = overlay_fixture();
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);

    rt.update(|s, tx| s.open_answer_stack(tx));
    settle(&mut rt);
    // Step to card 2 on host 1.
    rt.update(|s, tx| s.answer_stack_step(1, tx));
    settle(&mut rt);
    let _ = drain_hosts(&rx);
    let _ = sent_keys(&term_rx);

    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    });
    rt.key_up(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);

    assert!(rt.state.overlay.is_none());
    assert!(
        sent_keys(&term_rx).is_empty(),
        "Ctrl+Shift+Enter must not leak to PTY"
    );
    assert_eq!(rt.state.active, 1);
    assert!(drain_hosts(&rx).iter().any(|(h, c)| {
        *h == 1
            && matches!(
                c,
                HostCommand::Navigate { session, window: Some(w), .. }
                if session == "s1" && w == "wait2"
            )
    }));
}

#[test]
fn quick_preview_streams_types_dismisses_on_scrim_and_promotes() {
    let (ws, rx, term_rx, _tx) = overlay_fixture();
    let target = Target {
        host: ws.hosts[1].id,
        session: "s1".into(),
        window: "done1".into(),
    };
    let h0_selected = ws.hosts[0].model.selected.clone();
    let h1_selected = ws.hosts[1].model.selected.clone();
    let mut rt = polled_runtime_at(ws, (1440., 1000.));
    settle(&mut rt);
    let _ = drain_hosts(&rx);

    rt.update(|s, tx| s.open_quick_preview(target.clone(), tx));
    settle(&mut rt);

    assert!(rt.state.is_quick_preview_open());
    assert_eq!(rt.state.hosts[0].model.selected, h0_selected);
    assert_eq!(rt.state.hosts[1].model.selected, h1_selected);
    let card = rect(&rt, "quick-preview-card");
    assert!((card[2] - 882.).abs() < 1.);
    assert!((card[3] - 820.).abs() < 1.);

    // Typing bare Esc + character goes to QuickPreview terminal PTY.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.key(KeyEvent {
        key: Key::Text("q".into()),
        mods: Mods::default(),
    });
    settle(&mut rt);
    let keys = sent_keys(&term_rx);
    assert_eq!(keys.len(), 2);
    assert!(keys.iter().all(|(b, _, _)| b == "block:done1"));

    // Clicking dark scrim outside modal card dismisses QuickPreview.
    rt.pointer_down(20., 20.);
    rt.pointer_up(20., 20.);
    settle(&mut rt);
    assert!(rt.state.overlay.is_none());
    assert_eq!(streams(&drain_hosts(&rx), 1), tabs(None, None));

    // Reopen via action (mod+alt+o) and promote via Ctrl+Enter.
    rt.key(KeyEvent {
        key: Key::Command('o'),
        mods: Mods {
            ctrl: true,
            alt: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert!(rt.state.is_quick_preview_open());
    let _ = drain_hosts(&rx);

    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert!(rt.state.overlay.is_none());
    assert!(
        drain_hosts(&rx)
            .iter()
            .any(|(_, c)| matches!(c, HostCommand::Navigate { .. }))
    );
}

#[test]
fn workspace_slots_stay_untouched_on_open_and_ctrl_shift_enter_promotes_into_focused_slot() {
    let (mut ws, rx, _term_rx, _tx) = overlay_fixture();
    ws.settings.experimental.multi_server_workspaces = true;
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);
    rt.update(|s, tx| {
        s.split_workspace(rex_rune::slots::SplitAxis::Horizontal, tx);
    });
    settle(&mut rt);
    assert!(rt.state.slots.in_workspace());
    let slots_before: Vec<_> = rt
        .state
        .slots
        .leaves
        .iter()
        .map(|l| (l.id, l.host, l.session.clone(), l.window.clone()))
        .collect();
    let focused_slot = rt.state.slots.focused;
    let _ = drain_hosts(&rx);

    rt.update(|s, tx| s.open_answer_stack(tx));
    settle(&mut rt);
    assert!(rt.state.is_answer_stack_open());
    let slots_after: Vec<_> = rt
        .state
        .slots
        .leaves
        .iter()
        .map(|l| (l.id, l.host, l.session.clone(), l.window.clone()))
        .collect();
    assert_eq!(slots_after, slots_before);
    assert_eq!(rt.state.slots.focused, focused_slot);

    // Promote card 2 (host 1, s1, wait2) into focused workspace slot.
    rt.update(|s, tx| s.answer_stack_step(1, tx));
    settle(&mut rt);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert!(rt.state.overlay.is_none());
    let promoted = rt.state.slots.get(focused_slot).unwrap();
    assert_eq!(promoted.host, rt.state.hosts[1].id);
    assert_eq!(promoted.session.as_deref(), Some("s1"));
    assert_eq!(promoted.window.as_deref(), Some("wait2"));
}

#[test]
fn quick_preview_on_screen_tab_prevents_background_rect_fight() {
    let (ws, _rx, _term_rx, _tx) = overlay_fixture();
    let target = Target {
        host: ws.hosts[0].id,
        session: "s0".into(),
        window: "front".into(),
    };
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);
    let bg_rect = rect(&rt, "grid:block:front");

    rt.update(|s, tx| s.open_quick_preview(target, tx));
    settle(&mut rt);

    let overlay_rect = rect(&rt, "overlay-grid:block:front");
    assert_ne!(
        (overlay_rect[2].round(), overlay_rect[3].round()),
        (bg_rect[2].round(), bg_rect[3].round())
    );
    let t_rect = rt.state.terminals[&(rt.state.hosts[0].id, "block:front".into())].rect;
    assert_eq!(
        t_rect, overlay_rect,
        "background grid must not overwrite overlay Term::rect"
    );

    rt.update(|s, tx| s.close_overlay(tx));
    settle(&mut rt);
    let t_rect = rt.state.terminals[&(rt.state.hosts[0].id, "block:front".into())].rect;
    assert_eq!(t_rect, bg_rect, "the pane takes its own size back");
}

#[test]
fn answer_stack_closes_ordinary_panels_and_refuses_while_prompt_or_recorder_open() {
    let (ws, _rx, _term_rx, _tx) = overlay_fixture();
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);

    // Ordinary panel (Commands) is dismissed when Answer Stack opens via Ctrl+Shift+J.
    rt.update(|s, _| s.picker(false));
    settle(&mut rt);
    assert!(rt.state.panel.is_some());
    rt.key(KeyEvent {
        key: Key::Command('j'),
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert!(rt.state.panel.is_none());
    assert!(rt.state.is_answer_stack_open());
    rt.update(|s, tx| s.close_overlay(tx));
    settle(&mut rt);

    // Recorder open: Answer Stack refuses to open behind it.
    rt.update(|s, tx| s.open_shortcuts(tx));
    settle(&mut rt);
    rt.update(|s, tx| {
        let id = s.shortcut_rows()[0].id();
        s.record_shortcut(&id, None, tx);
    });
    assert!(rt.state.recording().is_some());
    rt.update(|s, tx| s.toggle_answer_stack(tx));
    assert!(!rt.state.is_answer_stack_open());
    assert!(rt.state.recording().is_some());
    rt.update(|s, tx| s.close_panel(tx));

    // Active rex.ui prompt open: Answer Stack refuses to open behind it.
    rt.update(|s, tx| {
        for h in &s.hosts {
            *h.connection.model.lock().unwrap() = h.model.clone();
        }
        let prompt = Arc::new(rex_rune::connection::prompt::Prompt {
            call_id: "c1".into(),
            action: Some("deploy".into()),
            title: "Continue?".into(),
            placeholder: None,
            value: None,
            confirm: Some("Yes".into()),
            kind: rex_rune::connection::prompt::PromptKind::Input,
            timeout_ms: 60_000,
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(60),
        });
        s.process_prompt_events_at(
            0,
            std::collections::VecDeque::from([rex_rune::connection::prompt::PromptEvent {
                epoch: s.hosts[0].model.connection_epoch,
                kind: rex_rune::connection::prompt::PromptEventKind::Requested(prompt),
            }]),
            std::time::Instant::now(),
            tx,
        );
        if !s.is_prompt_open() {
            let _ = s.poll_prompts(
                std::time::Instant::now() + std::time::Duration::from_secs(2),
                tx,
            );
        }
    });
    assert!(rt.state.is_prompt_open());
    rt.update(|s, tx| s.toggle_answer_stack(tx));
    assert!(!rt.state.is_answer_stack_open());
    assert!(rt.state.is_prompt_open());
}

#[test]
fn copy_and_paste_work_inside_live_overlay_terminal_on_non_active_host() {
    let (ws, rx, term_rx, _tx) = overlay_fixture();
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("approve yes");
    rt.use_clipboard(&clipboard);
    settle(&mut rt);

    // Open Answer Stack and move to card 2 on host 1 (non-active host!).
    rt.update(|s, tx| s.open_answer_stack(tx));
    settle(&mut rt);
    rt.update(|s, tx| s.answer_stack_step(1, tx));
    look(&mut rt);
    let _ = drain_hosts(&rx);
    let _ = term_rx.try_iter().count();

    // Paste (Ctrl+Shift+V) reaches overlay terminal block:wait2 on host 1.
    rt.key(KeyEvent {
        key: Key::Command('v'),
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);

    let pasted: Vec<_> = term_rx
        .try_iter()
        .filter_map(|cmd| match cmd {
            HostCommand::Terminal {
                block,
                command: Command::Paste(text),
                ..
            } => Some((block, text)),
            _ => None,
        })
        .collect();
    assert_eq!(pasted, vec![("block:wait2".into(), "approve yes".into())]);
}

#[test]
fn a_middle_click_pastes_the_selection_in_an_overlay_terminal_on_non_active_host() {
    let (mut ws, _rx, term_rx, _tx) = overlay_fixture();
    ws.settings.terminal.primary_selection = true;
    crate::app::select_copy::memory::set("approve yes".into());
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    settle(&mut rt);
    rt.update(|s, tx| s.open_answer_stack(tx));
    settle(&mut rt);
    rt.update(|s, tx| s.answer_stack_step(1, tx));
    look(&mut rt);
    let _ = term_rx.try_iter().count();

    rt.update(|s, _| s.paste_primary("block:wait2", false));
    let pasted: Vec<_> = term_rx
        .try_iter()
        .filter_map(|cmd| match cmd {
            HostCommand::Terminal {
                block,
                command: Command::Paste(text),
                ..
            } => Some((block, text)),
            _ => None,
        })
        .collect();
    assert_eq!(pasted, vec![("block:wait2".into(), "approve yes".into())]);
}

#[test]
fn overlay_schedules_60s_elapsed_age_redraw_while_open() {
    let (mut ws, _rx, _term_rx, _tx) = overlay_fixture();
    let mut tx = rune::Tx::default();
    let now = std::time::Instant::now();
    assert_eq!(ws.refresh_ages(now), (false, None));

    ws.open_answer_stack(&mut tx);
    let (changed, delay) = ws.refresh_ages(now);
    assert!(!changed);
    assert_eq!(delay, Some(std::time::Duration::from_secs(60)));

    let (changed, delay) = ws.refresh_ages(now + std::time::Duration::from_secs(60));
    assert!(changed);
    assert_eq!(delay, Some(std::time::Duration::from_secs(60)));

    ws.close_overlay(&mut tx);
    assert_eq!(
        ws.refresh_ages(now + std::time::Duration::from_secs(120)),
        (false, None)
    );
}

fn snap_overlay(name: &str, quick_preview: bool) {
    let Some(mut camera) = Camera::new() else {
        return;
    };
    let (mut ws, _rx, _term_rx, _tx) = overlay_fixture();
    let size = (1440., 1040.);
    ws.viewport = [size.0, size.1];
    let mut rt = super::pane_verb_tests::studio(ws, size, Env::new(true, 2.), true);
    rt.on_key = Some(input::on_window_key);
    rt.poll = Some(poll);
    settle(&mut rt);

    if quick_preview {
        let target = Target {
            host: rt.state.hosts[1].id,
            session: "s1".into(),
            window: "done1".into(),
        };
        rt.update(|s, tx| s.open_quick_preview(target, tx));
    } else {
        rt.update(|s, tx| s.open_answer_stack(tx));
    }
    settle(&mut rt);
    camera.snap(&mut rt, name);
}

#[test]
#[ignore = "real-font capture; run individually with REX_TEST_SNAP_DIR"]
fn answer_stack_overlay_draw() {
    snap_overlay("answer-stack-overlay", false);
}

#[test]
#[ignore = "real-font capture; run individually with REX_TEST_SNAP_DIR"]
fn quick_preview_modal_draw() {
    snap_overlay("quick-preview-modal", true);
}
