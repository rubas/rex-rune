//! Moving saved hosts in the sidebar: by their headers, their menu and Commands. The order is
//! this client's own setting, so nothing here may send a layout change to a server.
use super::pane_verb_tests::Camera;
use super::workspaces_tests::{add_session, two_hosts};
use super::*;
use crate::app::{
    drag::Cue,
    navigation::Visit,
    workspace::{DividerDrag, HostId},
};
use rex_rune::{
    connection::hosts::SharedHostState,
    hosts::{SharedHost, SharedHostList},
    settings::{HostFilter, SharedLink},
};
use rune::{ElementInfo, PointerButton};
use serde_json::json;

type Sent = Vec<flume::Receiver<HostCommand>>;

/// Hosts `test-0` to `test-<n>`, each connected with sessions `a<i>` and `b<i>`, but the last
/// one, which is offline.
fn hosts(count: usize) -> (Workspace, Sent) {
    let mut ws = workspace_hosts(count);
    ws.sidebar.set_open(true);
    let sent = (0..count).map(|i| capture_host(&mut ws, i)).collect();
    for (i, host) in ws.hosts.iter_mut().enumerate() {
        host.model.sessions = vec![session(&format!("a{i}")), session(&format!("b{i}"))];
        host.model.connected = i + 1 < count;
        host.model.connection_epoch = 7;
    }
    (ws, sent)
}

fn frame(rt: &mut Runtime<Workspace>) {
    rt.frame(1. / 60.);
}

fn settle(rt: &mut Runtime<Workspace>) {
    for _ in 0..40 {
        frame(rt);
    }
}

fn element(rt: &Runtime<Workspace>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn at(rt: &Runtime<Workspace>, key: &str, x: f32, y: f32) -> (f32, f32) {
    let [left, top, w, h] = element(rt, key).rect;
    (left + w * x, top + h * y)
}

fn down(rt: &mut Runtime<Workspace>, p: (f32, f32)) {
    rt.pointer_move(p.0, p.1);
    rt.pointer_down(p.0, p.1);
    frame(rt);
}

fn motion(rt: &mut Runtime<Workspace>, p: (f32, f32)) {
    rt.pointer_move(p.0, p.1);
    frame(rt);
}

fn up(rt: &mut Runtime<Workspace>, p: (f32, f32)) {
    rt.pointer_up(p.0, p.1);
    frame(rt);
}

fn drag(rt: &mut Runtime<Workspace>, from: &str, to: (f32, f32)) {
    let from = at(rt, from, 0.3, 0.5);
    down(rt, from);
    motion(rt, to);
    up(rt, to);
    settle(rt);
}

/// The saved labels, checked against the connection beside each: `test-<n>` is `HostId(n)`.
fn order(s: &Workspace) -> Vec<usize> {
    assert_eq!(s.settings.hosts.len(), s.hosts.len());
    let named = |label: &str| label.strip_prefix("test-").unwrap().parse().unwrap();
    let order: Vec<usize> = s.settings.hosts.iter().map(|h| named(&h.label)).collect();
    let ids: Vec<usize> = s.hosts.iter().map(|h| h.id.0 as usize).collect();
    assert_eq!(order, ids, "a host kept its connection");
    order
}

fn saved(s: &Workspace) -> Vec<String> {
    let saved = Settings::load(&s.settings_path).unwrap();
    saved.hosts.into_iter().map(|h| h.label).collect()
}

/// No server is asked to change anything, or to show something else.
fn quiet(sent: &Sent) {
    for cmd in sent.iter().flat_map(|rx| rx.try_iter()) {
        assert!(
            !matches!(
                cmd,
                HostCommand::LayoutDrop { .. }
                    | HostCommand::Navigate { .. }
                    | HostCommand::Request { .. }
                    | HostCommand::Reconnect
                    | HostCommand::Visibility(_)
                    | HostCommand::PutSharedHost { .. }
                    | HostCommand::RemoveSharedHost { .. }
            ),
            "a server was asked for something"
        );
    }
}

fn entry(rt: &Runtime<Workspace>, label: &str) -> crate::app::panel::Entry {
    rt.state
        .entries()
        .into_iter()
        .find(|e| e.label == label)
        .unwrap_or_else(|| panic!("no {label}"))
}

fn choose(rt: &mut Runtime<Workspace>, label: &str) {
    let entry = entry(rt, label);
    assert!(entry.enabled, "{label} is disabled");
    rt.update(|s, tx| s.perform(entry.action, tx));
    settle(rt);
}

#[test]
fn a_dragged_header_moves_the_host_with_its_connection_and_the_order_is_saved() {
    for zoom in [1., 1.3] {
        let (mut ws, sent) = hosts(3);
        ws.settings.ui_scale = zoom;
        ws.active = 1;
        let mut rt = runtime_at(ws, (1200., 800.));
        settle(&mut rt);
        quiet_start(&sent);
        let from = at(&rt, "host-label:0", 0.3, 0.5);
        down(&mut rt, from);
        // Through 4 pt it is still a press.
        motion(&mut rt, (from.0 + 4., from.1 + 4.));
        assert!(!has(&rt, "drag-insertion"));
        assert_eq!(element(&rt, "group:0").opacity, 1.);

        // Over the second half of the next group: after it.
        let to = at(&rt, "group:1", 0.4, 0.7);
        motion(&mut rt, to);
        assert_eq!(element(&rt, "group:0").opacity, 0.55, "with its sessions");
        let bar = element(&rt, "drag-insertion").rect;
        let above = element(&rt, "group:1").rect;
        let below = element(&rt, "group:2").rect;
        assert!((bar[3] - 2. * zoom).abs() < 0.1, "{bar:?}");
        assert!(
            (bar[1] + bar[3] / 2. - (above[1] + above[3] + below[1]) / 2.).abs() < 0.6,
            "the bar is midway between the groups: {bar:?} {above:?} {below:?}"
        );
        assert_eq!(order(&rt.state), [0, 1, 2], "nothing moves before release");
        up(&mut rt, to);
        settle(&mut rt);
        assert_eq!(order(&rt.state), [1, 0, 2]);
        assert_eq!(rt.state.active, 0, "the host on screen is the same one");
        assert!(!has(&rt, "drag-insertion"));
        assert!(has(&rt, "session:0:a1") && has(&rt, "session:1:a0"));
        assert_eq!(saved(&rt.state), ["test-1", "test-0", "test-2"]);

        // Up to the front, by an offline host's Offline word, which is no button.
        let front = at(&rt, "group:0", 0.4, 0.2);
        drag(&mut rt, "host-offline:2", front);
        assert_eq!(order(&rt.state), [2, 1, 0]);
        assert_eq!(rt.state.active, 1);
        // And down to the end.
        let end = at(&rt, "group:2", 0.4, 0.9);
        drag(&mut rt, "host-label:0", end);
        assert_eq!(order(&rt.state), [1, 0, 2]);
        quiet(&sent);
        assert!(rt.state.notices.is_empty());

        let again = relaunch(&rt.state);
        let labels: Vec<_> = again.settings.hosts.iter().map(|h| &h.label).collect();
        assert_eq!(labels, ["test-1", "test-0", "test-2"], "after a restart");
    }
}

/// Drains what opening the window sent.
fn quiet_start(sent: &Sent) {
    for rx in sent {
        rx.drain();
    }
}

#[test]
fn a_host_dropped_on_its_own_place_or_outside_the_list_stays() {
    let (ws, sent) = hosts(3);
    let mut rt = runtime(ws);
    settle(&mut rt);
    quiet_start(&sent);
    std::fs::remove_file(&rt.state.settings_path).ok();
    let own = [
        at(&rt, "group:0", 0.4, 0.8),
        at(&rt, "group:1", 0.4, 0.5),
        at(&rt, "group:2", 0.4, 0.2),
        at(&rt, "sidebar-footer", 0.5, 0.5),
        at(&rt, "panes", 0.5, 0.5),
    ];
    for p in own {
        let from = at(&rt, "host-label:1", 0.3, 0.5);
        down(&mut rt, from);
        let elsewhere = at(&rt, "group:0", 0.4, 0.2);
        motion(&mut rt, elsewhere);
        assert!(has(&rt, "drag-insertion"));
        motion(&mut rt, p);
        assert!(!has(&rt, "drag-insertion"), "{p:?}");
        up(&mut rt, p);
        assert_eq!(order(&rt.state), [0, 1, 2]);
    }
    assert!(!rt.state.settings_path.exists(), "nothing to save");
    quiet(&sent);
}

#[test]
fn a_press_on_a_header_and_its_buttons_do_what_they_did() {
    let (ws, sent) = hosts(3);
    let mut rt = runtime(ws);
    settle(&mut rt);
    let name = at(&rt, "host-label:1", 0.3, 0.5);
    down(&mut rt, name);
    up(&mut rt, (name.0 + 4., name.1 + 3.));
    assert_eq!(rt.state.active, 1, "a short press still shows the host");
    for (key, host) in [
        ("host-disclosure:0", 0),
        ("host-new-session:0", 0),
        ("retry-host:2", 2),
    ] {
        let from = at(&rt, key, 0.5, 0.5);
        down(&mut rt, from);
        assert!(rt.state.rearrange.gesture.is_none(), "{key} is no handle");
        let to = at(&rt, "group:1", 0.4, if host == 0 { 0.9 } else { 0.1 });
        motion(&mut rt, to);
        assert!(!has(&rt, "drag-insertion"), "{key}");
        up(&mut rt, to);
        assert_eq!(order(&rt.state), [0, 1, 2], "{key}");
    }
    let from = at(&rt, "host-label:0", 0.3, 0.5);
    for button in [PointerButton::Middle, PointerButton::Secondary] {
        rt.button_down(from.0, from.1, button);
        frame(&mut rt);
        assert!(rt.state.rearrange.gesture.is_none());
        rt.button_up(from.0, from.1, button);
        frame(&mut rt);
    }
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Host(0))
    ));
    drop(sent);
}

#[test]
fn escape_and_what_ends_the_list_cancel_a_carried_host_but_a_connection_does_not() {
    for reason in [
        "escape", "focus", "pointer", "sidebar", "filter", "commands", "copy", "offline", "epoch",
        "session",
    ] {
        let (mut ws, sent) = hosts(3);
        ws.active = 1;
        let (mut tabbed, _) = tabbed_workspace("split");
        ws.hosts[1].model = std::mem::take(&mut tabbed.hosts[0].model);
        let sender = ws.hosts[1].connection.commands.clone();
        let _terminal = super::pane_verb_tests::framed_terminal(&mut ws, "block:b", &sender, b"x");
        let mut rt = polled_runtime(ws);
        settle(&mut rt);
        let from = at(&rt, "host-label:0", 0.3, 0.5);
        let to = at(&rt, "group:1", 0.4, 0.8);
        down(&mut rt, from);
        motion(&mut rt, to);
        assert!(has(&rt, "drag-insertion"), "{reason}");
        // A wake of either host: neither has a say in this client's order.
        let survives = matches!(reason, "offline" | "epoch" | "session");
        match reason {
            "escape" => press(&mut rt, Key::Escape),
            "focus" => rt.window_focus(false),
            "pointer" => rt.cancel_pointer(),
            "sidebar" => rt.update(|s, _| s.toggle_sidebar()),
            // The carried host is not one of those listed any more.
            "filter" => rt.update(|s, _| {
                let other = s.settings.hosts[2].endpoint.clone();
                s.settings.sidebar_host_filter = HostFilter::Selected([other].into());
            }),
            "commands" => rt.update(|s, _| s.picker(false)),
            "copy" => rt.update(|s, tx| s.enter_copy_mode(tx)),
            _ => rt.update(|s, tx| {
                for host in [0, 1] {
                    let mut model = s.hosts[host].model.clone();
                    match reason {
                        "offline" => model.connected = false,
                        "epoch" => model.connection_epoch += 1,
                        _ => model.selected = Some("elsewhere".into()),
                    }
                    *s.hosts[host].connection.model.lock().unwrap() = model;
                    s.sync(host, tx);
                }
            }),
        }
        frame(&mut rt);
        assert_eq!(rt.state.rearrange.gesture.is_some(), survives, "{reason}");
        assert_eq!(has(&rt, "drag-insertion"), survives, "{reason}");
        motion(&mut rt, (to.0 + 1., to.1));
        up(&mut rt, to);
        let expected = if survives { [1, 0, 2] } else { [0, 1, 2] };
        assert_eq!(order(&rt.state), expected, "{reason}");
        drop(sent);
    }
}

#[test]
fn leaving_the_window_ends_a_host_drag_and_a_release_out_there_moves_nothing() {
    // The platform may report nothing after the leave: the release then arrives at the
    // last point seen inside, here a valid gap.
    for polled in [false, true] {
        let (ws, sent) = hosts(3);
        let mut rt = runtime(ws);
        settle(&mut rt);
        quiet_start(&sent);
        let from = at(&rt, "host-label:0", 0.3, 0.5);
        let to = at(&rt, "group:1", 0.4, 0.8);
        down(&mut rt, from);
        motion(&mut rt, to);
        assert!(has(&rt, "drag-insertion"), "polled={polled}");
        // Inside the window the app's poll leaves the drag alone.
        rt.update(|s, tx| {
            crate::app::poll(s, 0., tx);
        });
        frame(&mut rt);
        assert!(has(&rt, "drag-insertion"), "polled={polled}");
        rt.pointer_leave();
        if polled {
            rt.update(|s, tx| {
                crate::app::poll(s, 0., tx);
            });
            frame(&mut rt);
            assert!(rt.state.rearrange.gesture.is_none());
            assert!(!has(&rt, "drag-insertion"), "the cue goes with the pointer");
        }
        up(&mut rt, to);
        settle(&mut rt);
        assert_eq!(order(&rt.state), [0, 1, 2], "polled={polled}");
        assert!(rt.state.rearrange.gesture.is_none(), "polled={polled}");
        assert!(!has(&rt, "drag-insertion"), "polled={polled}");
        quiet(&sent);
        // Back inside, the next drag works as before.
        let from = at(&rt, "host-label:0", 0.3, 0.5);
        let to = at(&rt, "group:1", 0.4, 0.8);
        down(&mut rt, from);
        motion(&mut rt, to);
        up(&mut rt, to);
        settle(&mut rt);
        assert_eq!(order(&rt.state), [1, 0, 2], "polled={polled}");
        quiet(&sent);
    }
}

#[test]
fn the_host_menu_and_commands_move_a_host_one_step() {
    let (mut ws, sent) = hosts(3);
    ws.active = 0;
    let mut rt = runtime(ws);
    settle(&mut rt);
    quiet_start(&sent);
    for (host, up, down) in [(0, false, true), (1, true, true), (2, true, false)] {
        secondary_click(&mut rt, &format!("host:{host}"));
        assert_eq!(entry(&rt, "Move up").enabled, up, "host {host}");
        assert_eq!(entry(&rt, "Move down").enabled, down, "host {host}");
        press(&mut rt, Key::Escape);
        settle(&mut rt);
    }
    // The offline one, by keyboard once its menu is open.
    secondary_click(&mut rt, "host:2");
    let row = |rt: &Runtime<Workspace>| {
        let entries = rt.state.entries();
        entries.iter().position(|e| e.label == "Move up").unwrap()
    };
    while rt.state.panel.as_ref().unwrap().selected != row(&rt) {
        press(&mut rt, Key::Down);
    }
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    assert!(rt.state.panel.is_none(), "the menu closes");
    assert_eq!(order(&rt.state), [0, 2, 1]);
    assert_eq!(saved(&rt.state), ["test-0", "test-2", "test-1"]);
    secondary_click(&mut rt, "host:0");
    choose(&mut rt, "Move down");
    assert_eq!(order(&rt.state), [2, 0, 1]);
    assert_eq!(rt.state.active, 1);

    // Commands moves the host on screen, wherever it is now.
    rt.update(|s, _| s.picker(false));
    assert!(entry(&rt, "Move host test-0 up").enabled);
    choose(&mut rt, "Move host test-0 down");
    assert_eq!(order(&rt.state), [2, 1, 0]);
    assert_eq!(rt.state.active, 2);
    rt.update(|s, _| s.picker(false));
    assert!(!entry(&rt, "Move host test-0 down").enabled);
    press(&mut rt, Key::Escape);
    quiet(&sent);

    // A row names its host, not a place: held across another move it still moves that host.
    let host = |s: &Workspace, i: usize| s.hosts[i].id;
    let first = host(&rt.state, 0);
    rt.update(|s, tx| {
        s.perform(Intent::MoveHost(first, 1), tx);
        s.perform(Intent::MoveHost(first, 1), tx);
        s.perform(Intent::MoveHost(first, 1), tx);
        s.perform(Intent::MoveHost(HostId(99), 1), tx);
    });
    assert_eq!(order(&rt.state), [1, 0, 2]);
}

#[test]
fn a_host_the_filter_hides_is_passed_over_and_keeps_its_place_among_the_rest() {
    // 1 and 3 are hidden.
    let filtered = || {
        let (mut ws, sent) = hosts(6);
        let shown = [0, 2, 4, 5].map(|i| ws.settings.hosts[i].endpoint.clone());
        ws.settings.sidebar_host_filter = HostFilter::Selected(shown.into());
        let mut rt = runtime(ws);
        settle(&mut rt);
        assert!(!has(&rt, "group:1") && !has(&rt, "group:3"));
        (rt, sent)
    };
    // Dropped after 2: past 1 and 2, and not past the hidden 3 behind it.
    let (mut rt, _sent) = filtered();
    let to = at(&rt, "group:2", 0.4, 0.8);
    drag(&mut rt, "host-label:0", to);
    assert_eq!(order(&rt.state), [1, 2, 0, 3, 4, 5]);
    assert_eq!(rt.state.active, 2);
    // Dropped at the end, and back before 2.
    let to = at(&rt, "group:5", 0.4, 0.8);
    drag(&mut rt, "host-label:2", to);
    assert_eq!(order(&rt.state), [1, 2, 3, 4, 5, 0]);
    let to = at(&rt, "group:1", 0.4, 0.2);
    drag(&mut rt, "host-label:5", to);
    assert_eq!(order(&rt.state), [1, 0, 2, 3, 4, 5]);
    assert_eq!(saved(&rt.state)[..3], ["test-1", "test-0", "test-2"]);

    // The menu steps past what is listed: one choice, one place on screen.
    let (mut rt, _sent) = filtered();
    secondary_click(&mut rt, "host:4");
    choose(&mut rt, "Move up");
    assert_eq!(order(&rt.state), [0, 1, 4, 2, 3, 5]);
    secondary_click(&mut rt, "host:2");
    choose(&mut rt, "Move up");
    assert_eq!(order(&rt.state), [4, 0, 1, 2, 3, 5]);
    secondary_click(&mut rt, "host:0");
    assert!(!entry(&rt, "Move up").enabled, "nothing listed above it");
    choose(&mut rt, "Move down");
    assert_eq!(order(&rt.state), [0, 4, 1, 2, 3, 5]);
}

#[test]
fn a_lone_listed_host_is_no_handle() {
    for count in [1, 2] {
        let (mut ws, _sent) = hosts(count);
        ws.hosts[0].model.connected = true;
        // With two, the other is offline and filtered out.
        ws.settings.sidebar_host_filter = HostFilter::Online;
        let mut rt = runtime(ws);
        settle(&mut rt);
        let from = at(&rt, "host-label:0", 0.3, 0.5);
        down(&mut rt, from);
        assert!(rt.state.rearrange.gesture.is_none(), "{count}");
        rt.cancel_pointer();
        secondary_click(&mut rt, "host:0");
        assert!(!entry(&rt, "Move up").enabled && !entry(&rt, "Move down").enabled);
    }
}

#[test]
fn machines_reorder_in_all_tabs_and_activity() {
    let (mut ws, sent) = hosts(4);
    ws.settings
        .set_tab_position(rex_rune::settings::TabPosition::ByState);
    let mut rt = runtime(ws);
    settle(&mut rt);
    quiet_start(&sent);
    // The list by state has the machines as icons at its foot.
    let icons = [1, 2].map(|i| element(&rt, &format!("open-projects:{i}")).rect);
    let from = at(&rt, "open-projects:0", 0.3, 0.5);
    let to = at(&rt, "open-projects:1", 0.8, 0.4);
    down(&mut rt, from);
    motion(&mut rt, to);
    assert_eq!(element(&rt, "open-projects:0").opacity, 0.55);
    let bar = element(&rt, "drag-insertion").rect;
    let gap = (icons[0][0] + icons[0][2] + icons[1][0]) / 2.;
    assert!((bar[0] + 1. - gap).abs() < 0.6, "{bar:?} {icons:?}");
    up(&mut rt, to);
    settle(&mut rt);
    assert_eq!(order(&rt.state), [1, 0, 2, 3]);
    assert!(rt.state.panel.is_none(), "a drag is no press");
    // To the end, past every other icon.
    let to = at(&rt, "open-projects:3", 0.9, 0.5);
    drag(&mut rt, "open-projects:1", to);
    assert_eq!(order(&rt.state), [0, 2, 3, 1]);
    // And to the front.
    let to = at(&rt, "open-projects:0", 0.1, 0.5);
    drag(&mut rt, "open-projects:1", to);
    assert_eq!(order(&rt.state), [1, 0, 2, 3]);
    quiet(&sent);

    // Activity's Machines are the offline ones alone: the connected 0 and 2 are passed over.
    rt.update(|s, tx| {
        s.hosts[0].model.connected = false;
        s.toggle_sidebar_activity(tx);
    });
    settle(&mut rt);
    assert!(!has(&rt, "host:1") && !has(&rt, "host:2"));
    let to = at(&rt, "host:3", 0.4, 0.8);
    drag(&mut rt, "host-label:0", to);
    assert_eq!(order(&rt.state), [0, 2, 3, 1]);
    // A connected host is not among them, and Commands still moves it.
    rt.update(|s, _| {
        s.active = 0;
        s.picker(false);
    });
    choose(&mut rt, "Move host test-0 down");
    assert_eq!(order(&rt.state), [2, 0, 3, 1]);
    quiet(&sent);
}

#[test]
fn what_named_a_host_before_the_move_names_the_same_host_after_it() {
    let size = (1024., 700.);
    let (mut ws, rx) = two_hosts(size);
    add_session(&mut ws, 1, "extra");
    let mut rt = runtime_at(ws, size);
    settle(&mut rt);
    let ids = [0, 1].map(|i| rt.state.hosts[i].id);
    // A workspace showing both hosts, the second one focused.
    let visit = Visit {
        host: ids[1],
        session: "extra".into(),
        window: None,
    };
    rt.update(|s, tx| {
        s.perform(
            Intent::OpenInSplit(visit, rex_rune::slots::SplitAxis::Horizontal),
            tx,
        )
    });
    settle(&mut rt);
    assert!(rt.state.slots.in_workspace());
    assert_eq!(rt.state.active, 1);
    let shown = |s: &Workspace| {
        s.slots
            .leaves
            .iter()
            .map(|slot| {
                let cx = s.slot_ctx(Some(slot.id)).unwrap();
                assert_eq!(cx.host, s.host_index(slot.host).unwrap());
                (slot.host, slot.session.clone(), s.slot_state(slot.id))
            })
            .collect::<Vec<_>>()
    };
    let before = shown(&rt.state);
    let terminals: Vec<_> = {
        let mut keys: Vec<_> = rt.state.terminals.keys().cloned().collect();
        keys.sort_by_key(|(host, _)| host.0);
        keys
    };
    // A divider held on the first host, and a menu of the second.
    let divider = rex_rune::layout::Divider {
        before: "a".into(),
        after: "b".into(),
        horizontal: true,
        rect: [0., 0., 1., 1.],
        ratio: 0.5,
        layer_index: 0,
    };
    rt.update(|s, tx| {
        s.drag = Some(DividerDrag {
            host: 0,
            session: "s0".into(),
            divider,
            start: 0.,
            ratio: 0.5,
        });
        s.host_menu(1, (20., 200.));
        s.move_host(ids[1], ids[0], tx);
    });
    settle(&mut rt);
    let s = &rt.state;
    assert_eq!(
        s.hosts.iter().map(|h| h.id).collect::<Vec<_>>(),
        [ids[1], ids[0]]
    );
    assert!(s.drag.is_none(), "a held divider named the old position");
    assert!(s.panel.is_none(), "and so did the menu");
    assert_eq!(s.active, 0);
    assert_eq!(shown(s), before, "each slot keeps its host and session");
    assert!(terminals.iter().all(|key| s.terminals.contains_key(key)));
    assert_eq!(
        s.settings.last_host.as_deref(),
        Some(s.settings.hosts[0].endpoint.as_str())
    );

    // A worker's wake reaches its own host, and a request its own worker.
    for rx in &rx {
        rx.drain();
    }
    rt.update(|s, tx| {
        let at = s.host_index(ids[0]).unwrap();
        let mut model = s.hosts[at].model.clone();
        model.sessions = vec![session("s0"), session("news")];
        *s.hosts[at].connection.model.lock().unwrap() = model;
        s.sync_host(ids[0], tx);
        s.create_session(1, None, tx);
    });
    let has_news = |i: usize| {
        let sessions = &rt.state.hosts[i].model.sessions;
        sessions.iter().any(|s| s.session_id == "news")
    };
    assert!(has_news(1) && !has_news(0));
    assert_eq!(creates(&rx[0]).len(), 1);
    assert!(creates(&rx[1]).is_empty());
}

#[test]
fn a_shared_host_list_read_keeps_the_order_chosen_here() {
    let (mut ws, sent) = hosts(3);
    let source = ws.settings.hosts[0].endpoint.clone();
    ws.shared_hosts.source_override = Some(source.clone());
    for i in [1, 2] {
        ws.settings.hosts[i].shared = Some(SharedLink {
            id: format!("host:{i}"),
            from: source.clone(),
        });
    }
    let record = |i: usize, label: &str| {
        SharedHost::from_value(&json!({
            "id": format!("host:{i}"),
            "label": label,
            "endpoints": [format!("unix:///nonexistent/rex-test-{i}.sock")],
        }))
        .unwrap()
    };
    let ids = [0, 1, 2].map(|i| ws.hosts[i].id);
    ws.move_host(ids[2], ids[0], &mut rune::Tx::default());
    assert_eq!(order(&ws), [2, 0, 1]);
    {
        // Rex's own order, a rename and a host not saved here yet.
        let mut model = ws.hosts[1].connection.model.lock().unwrap();
        model.connected = true;
        model.shared = SharedHostState::Loaded(SharedHostList {
            hosts: vec![record(1, "renamed"), record(2, "test-2"), record(3, "new")],
            ..SharedHostList::default()
        });
        model.shared_revision += 1;
    }
    ws.sync(1, &mut rune::Tx::default());
    let labels: Vec<_> = ws.settings.hosts.iter().map(|h| h.label.clone()).collect();
    assert_eq!(labels, ["test-2", "test-0", "renamed", "new"]);
    assert_eq!(saved(&ws), labels);
    assert_eq!(
        ws.hosts[..3].iter().map(|h| h.id).collect::<Vec<_>>(),
        [ids[2], ids[0], ids[1]]
    );
    quiet(&sent);
}

#[test]
fn a_finger_on_a_header_carries_the_host() {
    use rune::TouchPhase::*;
    let (ws, _sent) = hosts(3);
    let mut rt = runtime(ws);
    settle(&mut rt);
    let from = at(&rt, "host-label:2", 0.3, 0.5);
    let to = at(&rt, "group:0", 0.4, 0.2);
    rt.touch(1, Started, from.0, from.1, 0.);
    frame(&mut rt);
    for step in 1..=8 {
        let t = step as f32 / 8.;
        let p = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        rt.touch(1, Moved, p.0, p.1, f64::from(step) * 0.016);
        frame(&mut rt);
    }
    assert!(matches!(rt.state.rearrange.cue, Some(Cue::Insert { .. })));
    rt.touch(1, Ended, to.0, to.1, 0.2);
    settle(&mut rt);
    assert_eq!(order(&rt.state), [2, 0, 1]);
}

#[test]
fn host_order_draw() {
    let Some(mut camera) = Camera::new() else {
        return;
    };
    for by_state in [false, true] {
        let (mut ws, _sent) = hosts(3);
        let labels = ["workstation", "build server", "staging"];
        for (host, label) in ws.settings.hosts.iter_mut().zip(labels) {
            host.label = label.into();
        }
        if by_state {
            ws.settings
                .set_tab_position(rex_rune::settings::TabPosition::ByState);
        }
        let mut rt = super::pane_verb_tests::studio(ws, (640., 480.), Env::new(true, 2.), true);
        settle(&mut rt);
        let name = if by_state { "icons" } else { "sessions" };
        let (from, to) = if by_state {
            (("open-projects:0", 0.3, 0.5), ("open-projects:1", 0.8, 0.5))
        } else {
            (("host-label:0", 0.3, 0.5), ("group:1", 0.4, 0.8))
        };
        let [from, to] = [from, to].map(|(key, x, y)| at(&rt, key, x, y));
        down(&mut rt, from);
        motion(&mut rt, to);
        settle(&mut rt);
        camera.snap(&mut rt, &format!("host-order-{name}"));
        up(&mut rt, to);
        settle(&mut rt);
        camera.snap(&mut rt, &format!("host-order-{name}-dropped"));
        if !by_state {
            secondary_click(&mut rt, "host:1");
            settle(&mut rt);
            camera.snap(&mut rt, "host-order-menu");
        }
    }
}
