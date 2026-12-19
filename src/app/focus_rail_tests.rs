//! Headless UI, alignment, pinning, filtering, shortcut, age-refresh, and rendered snapshot checks
//! for the Focus | Minimal sidebar toggle and 4-column Focus Rail.
use super::pane_verb_tests::{Camera, framed_terminal, rect};
use super::tab_icon_tests::element;
use super::*;
use crate::app::{actions, focus_rail::pinned_row_key};
use rex_rune::connection::{
    activity::{BlockedKind, ProgramState, StatusRecord, time::Age},
    titles::Place,
};
use rex_rune::settings::{PinnedTab, TabPosition, interface::SidebarMode};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn settle(rt: &mut Runtime<Workspace>) {
    for _ in 0..45 {
        rt.frame(1. / 60.);
    }
}

fn focus_fixture() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let mut ws = workspace_hosts(2);
    ws.window_focused = true;
    ws.settings.notifications.system_notifications = false;
    ws.settings.hosts[0].label = "local".into();
    ws.settings.hosts[0].endpoint = "unix:///run/user/1000/rex.sock".into();
    ws.settings.hosts[1].label = "build-box".into();
    ws.settings.hosts[1].endpoint = "ssh://dev@build-box".into();
    ws.settings.hosts[1].icon = Some("server".into());

    let receivers = (0..2).map(|h| capture_host(&mut ws, h)).collect();
    let now = Instant::now();

    struct TabSeed<'a> {
        session: &'a str,
        window: &'a str,
        label: &'a str,
        dir: &'a str,
        state: ProgramState,
        kind: Option<BlockedKind>,
        msg: Option<&'a str>,
        secs: u64,
        unseen: bool,
    }

    let seed = |session, window, label, dir, state, kind, msg, secs, unseen| TabSeed {
        session,
        window,
        label,
        dir,
        state,
        kind,
        msg,
        secs,
        unseen,
    };

    let host0_tabs = [
        seed(
            "s",
            "billing",
            "Billing webhook",
            "~/work/billing",
            ProgramState::Idle,
            None,
            None,
            1080,
            false,
        ),
        seed(
            "s",
            "imap",
            "Mail parser fix",
            "~/work/mail-parser",
            ProgramState::Done,
            None,
            Some("All 42 mail parser tests green across MIME fixtures"),
            180,
            true,
        ),
        seed(
            "other",
            "booking",
            "Booking flow",
            "~/work/booking",
            ProgramState::Done,
            None,
            None,
            660,
            false,
        ),
    ];

    let host1_tabs = [
        seed(
            "s",
            "rail",
            "Focus Rail Slice 1",
            "~/work/rex-rune",
            ProgramState::Done,
            None,
            Some("Slice 1 ready for review"),
            120,
            true,
        ),
        seed(
            "s",
            "deploy",
            "Deploy prod",
            "~/work/deploy",
            ProgramState::Blocked,
            Some(BlockedKind::Permission),
            Some("Approve rollout to prod-eu"),
            60,
            false,
        ),
        seed(
            "s",
            "uptime",
            "Uptime checks",
            "~/work/uptime",
            ProgramState::Idle,
            None,
            None,
            1440,
            false,
        ),
        seed(
            "other",
            "clippy",
            "Cargo clippy",
            "~/work/rex-rune",
            ProgramState::Working,
            None,
            Some("Checking all targets on build-box"),
            20,
            false,
        ),
    ];

    let populate = |ws: &mut Workspace, host: usize, rows: &[TabSeed<'_>]| {
        let mut by_session: std::collections::BTreeMap<&str, Vec<Value>> =
            std::collections::BTreeMap::new();
        for r in rows {
            by_session.entry(r.session).or_default().push(json!({
                "window_id": r.window,
                "label": r.label,
                "focused_block_id": r.window,
                "layers": [{
                    "kind": "tiled",
                    "layout": {"block_id": r.window},
                    "blocks": [{"block_id": r.window}],
                }]
            }));
        }
        let host_id = ws.hosts[host].id;
        let m = &mut ws.hosts[host].model;
        m.connected = true;
        m.activity_reading = true;
        m.sessions = by_session.keys().map(|sid| session(sid)).collect();
        m.selected = Some("s".into());
        for (sid, windows) in by_session {
            let active = windows[0]["window_id"].as_str().unwrap();
            m.views.insert(
                sid.into(),
                serde_json::from_value(json!({
                    "session_id": sid,
                    "revision": 1,
                    "active_window_id": active,
                    "windows": windows,
                }))
                .unwrap(),
            );
        }
        for r in rows {
            m.places.insert(
                r.window.into(),
                Place {
                    cwd: Some(r.dir.into()),
                    home: Some("~".into()),
                    shell: None,
                },
            );
            m.activity.insert(
                r.window.into(),
                [(
                    String::new(),
                    StatusRecord {
                        state: r.state,
                        kind: r.kind,
                        app: Some("claude".into()),
                        msg: r.msg.map(Into::into),
                        age: Some(Age {
                            observed: now,
                            initial: Duration::from_secs(r.secs),
                            reported: false,
                        }),
                        live: true,
                        ..Default::default()
                    },
                )]
                .into(),
            );
            if r.unseen {
                ws.unseen_done.insert((host_id, r.window.into()));
            }
        }
    };

    populate(&mut ws, 0, &host0_tabs);
    populate(&mut ws, 1, &host1_tabs);

    // Pin two tabs while multi_server_workspaces stays false.
    ws.settings.pinned_tabs = vec![
        PinnedTab {
            endpoint: ws.settings.hosts[1].endpoint.clone(),
            session: "s".into(),
            window: "rail".into(),
            label: "Focus Rail Slice 1".into(),
        },
        PinnedTab {
            endpoint: ws.settings.hosts[0].endpoint.clone(),
            session: "s".into(),
            window: "billing".into(),
            label: "Billing webhook".into(),
        },
    ];

    ws.sidebar.set_open(true);
    (ws, receivers)
}

#[test]
fn focus_minimal_toggle_switches_and_persists_while_preserving_terminal_focus() {
    let (mut ws, _rx) = tabbed_workspace("single");
    ws.sidebar.set_open(true);
    assert_eq!(ws.settings.interface.sidebar_mode, SidebarMode::Minimal);
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);

    assert!(has(&rt, "sidebar-mode-toggle"));
    assert!(has(&rt, "sidebar-mode-focus"));
    assert!(has(&rt, "sidebar-mode-minimal"));
    assert!(has(&rt, "session:0:s"));
    assert!(has(&rt, "session-search"));
    assert!(has(&rt, "sidebar-session-count"));
    assert!(!has(&rt, "focus-rail-filter"));

    click(&mut rt, "sidebar-mode-focus");
    settle(&mut rt);

    assert_eq!(rt.state.settings.interface.sidebar_mode, SidebarMode::Focus);
    assert_eq!(
        relaunch(&rt.state).settings.interface.sidebar_mode,
        SidebarMode::Focus
    );
    assert!(has(&rt, "focus-rail-filter"));
    assert!(!has(&rt, "session:0:s"));
    assert!(!has(&rt, "sidebar-session-count"));
    assert_eq!(focused(&rt), None);

    click(&mut rt, "sidebar-mode-minimal");
    settle(&mut rt);
    assert_eq!(
        rt.state.settings.interface.sidebar_mode,
        SidebarMode::Minimal
    );
    assert_eq!(
        relaunch(&rt.state).settings.interface.sidebar_mode,
        SidebarMode::Minimal
    );
    assert!(has(&rt, "session:0:s"));
    assert!(!has(&rt, "focus-rail-filter"));
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn sidebar_mode_shortcut_and_actions_toggle_and_leave_by_state() {
    let (ws, _rx) = tabbed_workspace("single");
    let spec = actions::find(actions::SIDEBAR_MODE).unwrap();
    assert_eq!(spec.title(), "Switch sidebar mode");
    assert!(matches!(spec.remote(), actions::Remote::Never(_)));

    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    assert!(!rt.state.sidebar.is_open());

    let ctrl_alt_b = KeyEvent {
        key: Key::Text("b".into()),
        mods: Mods {
            ctrl: !rex_rune::keymap::command_key(),
            logo: rex_rune::keymap::command_key(),
            alt: true,
            ..Mods::default()
        },
    };
    rt.key(ctrl_alt_b.clone());
    settle(&mut rt);
    assert!(rt.state.sidebar.is_open());
    assert_eq!(rt.state.settings.interface.sidebar_mode, SidebarMode::Focus);

    rt.key(ctrl_alt_b.clone());
    settle(&mut rt);
    assert_eq!(
        rt.state.settings.interface.sidebar_mode,
        SidebarMode::Minimal
    );

    // Triggering Ctrl+Alt+B while in TabPosition::ByState exits ByState into Focus Rail.
    rt.update(|s, _| s.set_tab_position(TabPosition::ByState));
    settle(&mut rt);
    assert!(rt.state.by_state());
    rt.key(ctrl_alt_b);
    settle(&mut rt);
    assert!(!rt.state.by_state());
    assert!(rt.state.focus_rail_active());
    assert!(has(&rt, "focus-rail-filter"));
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn a_snoozed_pin_stays_searchable_and_returns_to_its_place() {
    let (mut ws, _) = focus_fixture();
    ws.settings.interface.sidebar_mode = SidebarMode::Focus;
    let pins = ws.settings.pinned_tabs.clone();
    let row = format!("focus-row:{}", pinned_row_key(&pins[0]));
    let mut rt = runtime_at(ws, (1024., 900.));
    settle(&mut rt);
    secondary_click(&mut rt, &row);
    settle(&mut rt);
    assert!(has(&rt, "tab-target:rail"));
    click(&mut rt, "entry:2h");
    settle(&mut rt);
    assert!(rt.state.panel.is_none());
    assert!(has(&rt, &row));
    let heading = "focus-section-heading:snoozed";
    let bottom = |key: &str| {
        let [_, y, _, h] = rect(&rt, key);
        y + h
    };
    assert_eq!(bottom("focus-section:snoozed"), bottom("focus-body"));
    click(&mut rt, heading);
    settle(&mut rt);
    assert!(!has(&rt, &row));
    assert!(has(&rt, "focus-section-heading:snoozed"));
    assert_eq!(rt.state.settings.pinned_tabs, pins);
    rt.update(|s, _| s.focus_rail_filter.text = "ready for review".into());
    settle(&mut rt);
    assert!(has(&rt, &row));
    assert!(!has(&rt, "focus-section-heading:pinned"));
    click(&mut rt, "focus-rail-filter");
    press(&mut rt, Key::Escape);
    rt.frame(1. / 60.);
    let first = rect(&rt, heading);
    settle(&mut rt);
    assert_eq!(first, rect(&rt, heading));
    click(&mut rt, heading);
    let wake = format!("wake:1:{}", pins[0].window);
    let first = rect(&rt, &wake);
    settle(&mut rt);
    assert_eq!(first, rect(&rt, &wake));
    assert!(has(&rt, &row));
    click(&mut rt, &wake);
    settle(&mut rt);
    assert!(has(&rt, &row));
    assert!(has(&rt, "focus-section-heading:pinned"));
    assert!(!has(&rt, "focus-section-heading:snoozed"));
    assert_eq!(rt.state.settings.pinned_tabs, pins);
}

#[test]
fn focus_keeps_the_clock_on_the_newest_result_even_within_one_second() {
    let (mut ws, _) = focus_fixture();
    ws.settings.interface.sidebar_mode = SidebarMode::Focus;
    ws.settings.pinned_tabs.clear();
    let now = Instant::now();
    // Three results within a second, newest last in the hosts' session order.
    for (host, tab, ms) in [(0, "booking", 200), (0, "imap", 100), (1, "rail", 0)] {
        let records = ws.hosts[host].model.activity.get_mut(tab).unwrap();
        records.get_mut("").unwrap().age = Some(Age {
            observed: now,
            initial: Duration::from_millis(ms),
            reported: false,
        });
    }
    let mut rt = runtime_at(ws, (1024., 900.));
    settle(&mut rt);
    let [x, y, w, h] = rect(&rt, "focus-row:live:1:s:rail");
    let middle = rect(&rt, "focus-row:live:0:s:imap")[1];
    let last = rect(&rt, "focus-row:live:0:other:booking")[1];
    assert!(y < middle && middle < last, "{y}, {middle}, {last}");
    rt.pointer_move(x + w / 2., y + h / 2.);
    settle(&mut rt);
    click(&mut rt, "snooze:1:rail");
    click(&mut rt, "entry:1");
    assert!(rt.state.snooze(1, "rail").is_some());
}

#[test]
fn focus_can_scroll_to_the_last_working_tab_above_snoozed() {
    let (mut ws, _) = focus_fixture();
    ws.settings.interface.sidebar_mode = SidebarMode::Focus;
    let mut rt = runtime_at(ws, (640., 480.));
    settle(&mut rt);
    let pin = rt.state.settings.pinned_tabs[0].clone();
    let key = format!("focus-row:{}", pinned_row_key(&pin));
    let [x, y, w, h] = rect(&rt, &key);
    rt.pointer_move(x + w / 2., y + h / 2.);
    settle(&mut rt);
    click(&mut rt, &format!("snooze:1:{}", pin.window));
    settle(&mut rt);
    click(&mut rt, "entry:1");
    settle(&mut rt);
    let foot = rect(&rt, "focus-section:snoozed");
    let [_, top, _, height] = rect(&rt, "sidebar-list");
    assert!(top + height <= foot[1]);
    let title = format!("focus-title:{}", pinned_row_key(&pin));
    let name = rect(&rt, &title);
    assert!(!has(&rt, &format!("focus-line3:{}", pinned_row_key(&pin))));
    rt.pointer_move(name[0] + 2., name[1] + 5.);
    settle(&mut rt);
    assert_eq!(name, rect(&rt, &title));
    assert!(has(&rt, &format!("focus-pin:{}", pinned_row_key(&pin))));
    let [x, y, w, h] = rect(&rt, &key);
    rt.wheel(x + w / 2., y + h / 2., -10000.);
    settle(&mut rt);
    assert_eq!(foot, rect(&rt, "focus-section:snoozed"));
    let [_, y, _, h] = rect(&rt, "focus-section:working");
    assert!(y + h <= top + height);
}

#[test]
fn focus_rail_groups_pinned_ready_and_working_without_heading_counts() {
    let (mut ws, _rx) = focus_fixture();
    assert!(!ws.multi_server_enabled());
    assert!(ws.shown_pins().is_empty(), "toolbar shown_pins stays gated");
    let p0 = pinned_row_key(&ws.settings.pinned_tabs[0]);
    let p1 = pinned_row_key(&ws.settings.pinned_tabs[1]);
    ws.settings.interface.sidebar_mode = SidebarMode::Focus;
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);

    // Headings are quiet small-caps with zero counts.
    assert_eq!(
        element_text(&rt, "focus-section-heading:pinned"),
        ["Pinned"]
    );
    assert_eq!(element_text(&rt, "focus-section-heading:ready"), ["Ready"]);
    assert_eq!(
        element_text(&rt, "focus-section-heading:working"),
        ["Working"]
    );
    assert!(has(&rt, "focus-rail-working-divider"));

    // Pinned rows show even with multi_server_enabled == false, and are not duplicated in Ready.
    assert!(has(&rt, &format!("focus-row:{p0}")));
    assert!(has(&rt, &format!("focus-row:{p1}")));
    assert!(!has(&rt, "focus-row:live:1:s:rail"));
    assert!(!has(&rt, "focus-row:live:0:s:billing"));

    // Ready ordering: NeedsYou (deploy) before Done (imap, booking) before Idle (uptime).
    let deploy_y = rect(&rt, "focus-row:live:1:s:deploy")[1];
    let imap_y = rect(&rt, "focus-row:live:0:s:imap")[1];
    let booking_y = rect(&rt, "focus-row:live:0:other:booking")[1];
    let uptime_y = rect(&rt, "focus-row:live:1:s:uptime")[1];
    let working_y = rect(&rt, "focus-row:live:1:other:clippy")[1];
    assert!(deploy_y < imap_y);
    assert!(imap_y < booking_y);
    assert!(booking_y < uptime_y);
    assert!(uptime_y < working_y);

    // Done item uses Done inline prefix on line 2 without trailing middot.
    let done_sub = element(&rt, "focus-subtitle:live:0:s:imap");
    assert_eq!(
        done_sub.text.as_deref(),
        Some("Done  All 42 mail parser tests green across MIME fixtures")
    );

    // Clicking a non-active Ready/Working row opens Quick-Work Preview Modal without mutating selected.
    let active_before = (rt.state.active, rt.state.model().selected.clone());
    click(&mut rt, "focus-row:live:1:s:deploy");
    settle(&mut rt);
    assert!(rt.state.is_quick_preview_open());
    assert_eq!(
        (rt.state.active, rt.state.model().selected.clone()),
        active_before
    );

    // Ctrl+Enter promotes the previewed row into the workspace and dismisses the modal.
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert!(!rt.state.is_quick_preview_open());
    assert_eq!(rt.state.active, 1);
    assert_eq!(rt.state.model().selected.as_deref(), Some("s"));
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn focus_rail_gives_title_and_summary_full_width_with_line3_machine_and_age() {
    let (mut ws, _rx) = focus_fixture();
    let p0 = pinned_row_key(&ws.settings.pinned_tabs[0]);
    let p1 = pinned_row_key(&ws.settings.pinned_tabs[1]);
    ws.settings.interface.sidebar_mode = SidebarMode::Focus;
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);

    let keys = [
        p0.as_str(),
        p1.as_str(),
        "live:1:s:deploy",
        "live:0:s:imap",
        "live:0:other:booking",
        "live:1:s:uptime",
        "live:1:other:clippy",
    ];

    let base_row = rect(&rt, &format!("focus-row:{}", keys[0]));
    let expected_inner_w = base_row[2] - 12.;
    let expected_title_w = expected_inner_w - 16. - 6.;
    assert!(
        expected_inner_w >= 210.,
        "expected full ~216pt inner width, got {expected_inner_w}"
    );

    for k in keys {
        let row_r = rect(&rt, &format!("focus-row:{k}"));
        let icon_r = rect(&rt, &format!("focus-icon:{k}"));
        let line1_r = rect(&rt, &format!("focus-line1:{k}"));
        let title_r = rect(&rt, &format!("focus-title:{k}"));
        let sub_r = rect(&rt, &format!("focus-subtitle:{k}"));
        let line3_r = rect(&rt, &format!("focus-line3:{k}"));
        let machine_r = rect(&rt, &format!("focus-machine:{k}"));
        let age_r = rect(&rt, &format!("focus-age:{k}"));

        assert_eq!((icon_r[2], icon_r[3]), (16., 16.), "{k} icon");
        assert_eq!(
            (line1_r[0], line1_r[2]),
            (row_r[0] + 6., expected_inner_w),
            "{k} line1"
        );
        assert_eq!(
            (title_r[0], title_r[2]),
            (row_r[0] + 6. + 16. + 6., expected_title_w),
            "{k} title must get full remaining line1 width"
        );
        assert_eq!(
            (sub_r[0], sub_r[2]),
            (row_r[0] + 6., expected_inner_w),
            "{k} summary must span full inner row width"
        );
        assert_eq!(
            (line3_r[0], line3_r[2], line3_r[3]),
            (row_r[0] + 6., expected_inner_w, 15.),
            "{k} line3 footer geometry"
        );
        assert!(
            line3_r[1] >= sub_r[1] + sub_r[3],
            "{k} line3 ({}) must sit below summary ({} + {})",
            line3_r[1],
            sub_r[1],
            sub_r[3]
        );
        assert_eq!(
            machine_r[0], line3_r[0],
            "{k} machine icon anchors line3 left"
        );
        assert!(
            age_r[0] >= machine_r[0] + machine_r[2] && age_r[1] >= line3_r[1],
            "{k} age ({age_r:?}) sits beside machine icon ({machine_r:?}) on line3"
        );

        // Pure title: zero inline host name words in line 1.
        let title = element(&rt, &format!("focus-title:{k}")).text.unwrap();
        assert!(
            !title.contains("build-box") && !title.contains("local"),
            "{title}"
        );
    }
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn focus_rail_hover_reveals_pin_on_line3_without_shifting_layout_or_changing_selection() {
    let (mut ws, _rx) = focus_fixture();
    let p0 = pinned_row_key(&ws.settings.pinned_tabs[0]);
    let p1 = pinned_row_key(&ws.settings.pinned_tabs[1]);
    ws.settings.interface.sidebar_mode = SidebarMode::Focus;
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);

    let key = "live:0:s:imap";
    assert!(!has(&rt, &format!("focus-pin:{key}")));
    let before = [
        rect(&rt, &format!("focus-row:{key}")),
        rect(&rt, &format!("focus-line1:{key}")),
        rect(&rt, &format!("focus-icon:{key}")),
        rect(&rt, &format!("focus-title:{key}")),
        rect(&rt, &format!("focus-subtitle:{key}")),
        rect(&rt, &format!("focus-line3:{key}")),
        rect(&rt, &format!("focus-machine:{key}")),
        rect(&rt, &format!("focus-age:{key}")),
    ];

    let row_r = rect(&rt, &format!("focus-row:{key}"));
    rt.pointer_move(row_r[0] + 10., row_r[1] + 10.);
    settle(&mut rt);

    assert!(has(&rt, &format!("focus-pin:{key}")));
    let line3_r = rect(&rt, &format!("focus-line3:{key}"));
    let pin_r = rect(&rt, &format!("focus-pin:{key}"));
    assert!(
        pin_r[1] >= line3_r[1] && pin_r[0] > rect(&rt, &format!("focus-age:{key}"))[0],
        "pin button ({pin_r:?}) sits at right end of line3 ({line3_r:?})"
    );
    let after = [
        rect(&rt, &format!("focus-row:{key}")),
        rect(&rt, &format!("focus-line1:{key}")),
        rect(&rt, &format!("focus-icon:{key}")),
        rect(&rt, &format!("focus-title:{key}")),
        rect(&rt, &format!("focus-subtitle:{key}")),
        rect(&rt, &format!("focus-line3:{key}")),
        rect(&rt, &format!("focus-machine:{key}")),
        rect(&rt, &format!("focus-age:{key}")),
    ];
    assert_eq!(
        before, after,
        "hovering must not shift any row element or height"
    );

    // Clicking Pin preserves current active host/session/window while pinning.
    let active_before = (
        rt.state.active,
        rt.state.model().selected.clone(),
        rt.state.model().active_window_id("s").map(str::to_owned),
    );
    let pins_before = rt.state.settings.pinned_tabs.len();
    click(&mut rt, &format!("focus-pin:{key}"));
    settle(&mut rt);
    assert_eq!(rt.state.settings.pinned_tabs.len(), pins_before + 1);
    let new_pin_key = pinned_row_key(rt.state.settings.pinned_tabs.last().unwrap());
    assert!(has(&rt, &format!("focus-row:{new_pin_key}")));
    assert!(!has(&rt, &format!("focus-row:{key}")));
    assert!(
        !rt.state.is_quick_preview_open(),
        "pin button must not open Quick Preview"
    );
    assert_eq!(
        (
            rt.state.active,
            rt.state.model().selected.clone(),
            rt.state.model().active_window_id("s").map(str::to_owned),
        ),
        active_before,
        "pinning must not navigate away from active tab"
    );

    // Unpinning pinned[0] preserves pinned[1]'s stable key and clears stale hover.
    let p0_row = rect(&rt, &format!("focus-row:{p0}"));
    rt.pointer_move(p0_row[0] + 10., p0_row[1] + 10.);
    settle(&mut rt);
    assert!(has(&rt, &format!("focus-pin:{p0}")));
    click(&mut rt, &format!("focus-pin:{p0}"));
    rt.pointer_move(600., 300.);
    settle(&mut rt);
    assert!(!has(&rt, &format!("focus-row:{p0}")));
    assert!(has(&rt, &format!("focus-row:{p1}")));
    assert!(!has(&rt, &format!("focus-pin:{p1}")));
    assert!(rt.state.hovered_rail_row.is_none());
    assert!(has(&rt, "focus-row:live:1:s:rail"));
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn focus_rail_filter_consumes_keys_without_pty_leak_and_escape_clears_then_blurs() {
    let (mut ws, _rx) = focus_fixture();
    let (sender, sent) = flume::unbounded();
    framed_terminal(&mut ws, "billing", &sender, b"$ ");
    ws.settings.interface.sidebar_mode = SidebarMode::Focus;
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);

    click(&mut rt, "focus-rail-filter");
    assert!(focused(&rt).is_some_and(|p| p.ends_with("/focus-rail-filter/value/input")));

    for key in [Key::Up, Key::Down, Key::Tab] {
        press(&mut rt, key);
        assert!(focused(&rt).is_some_and(|p| p.ends_with("/focus-rail-filter/value/input")));
    }

    for ch in "mail".chars() {
        press(&mut rt, Key::Text(ch.to_string()));
    }
    settle(&mut rt);

    assert!(has(&rt, "focus-row:live:0:s:imap"));
    assert!(!has(&rt, "focus-row:live:1:other:clippy"));
    assert!(!has(&rt, "focus-section-heading:pinned"));
    assert!(!has(&rt, "focus-section-heading:working"));

    // First Escape clears filter text while staying in the field.
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(rt.state.focus_rail_filter.text.is_empty());
    assert!(focused(&rt).is_some_and(|p| p.ends_with("/focus-rail-filter/value/input")));

    // Enter navigates to first matching row and blurs back to terminal without sending Enter to PTY.
    for ch in "deploy".chars() {
        press(&mut rt, Key::Text(ch.to_string()));
    }
    settle(&mut rt);
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    assert_eq!(focused(&rt), None);
    assert_eq!(rt.state.active, 1);

    // Second Escape from empty filter returns focus cleanly without leaking Escape to PTY.
    click(&mut rt, "focus-rail-filter");
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    assert_eq!(focused(&rt), None);

    assert!(
        sent_keys(&sent).is_empty(),
        "Focus Rail filter must never leak Up/Down/Tab/Enter/Escape into the terminal PTY"
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn focus_rail_minute_refresh_schedules_and_clears_when_inactive() {
    let (mut ws, _rx) = focus_fixture();
    let t0 = Instant::now();
    assert_eq!(ws.refresh_activity_at(t0), (false, None));

    ws.set_sidebar_mode(SidebarMode::Focus);
    let (changed, delay) = ws.refresh_activity_at(t0);
    assert!(!changed);
    assert_eq!(delay, Some(Duration::from_secs(60)));

    let (changed, delay) = ws.refresh_activity_at(t0 + Duration::from_secs(60));
    assert!(changed);
    assert_eq!(delay, Some(Duration::from_secs(60)));

    ws.set_sidebar_mode(SidebarMode::Minimal);
    assert_eq!(
        ws.refresh_activity_at(t0 + Duration::from_secs(61)),
        (false, None)
    );
    assert!(ws.focus_rail_refresh.is_none());
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn project_icon_can_be_cancelled_saved_and_reset() {
    use rex_rune::settings::{ProjectArt, ProjectMark};
    let (mut ws, _rx) = focus_fixture();
    ws.settings.interface.sidebar_mode = SidebarMode::Focus;
    let key = format!("focus-icon:{}", pinned_row_key(&ws.settings.pinned_tabs[0]));
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    click(&mut rt, &key);
    settle(&mut rt);
    rt.use_clipboard(&rune::clipboard::memory());
    click(&mut rt, "logo-paste");
    settle(&mut rt);
    let missing = "Copy a PNG image first.".to_owned();
    assert!(element_text(&rt, "dialog").contains(&missing));
    click(&mut rt, "shape:layers");
    settle(&mut rt);
    assert!(!element_text(&rt, "dialog").contains(&missing));
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(rt.state.panel.is_none());
    assert!(rt.state.settings.project_marks.is_empty());
    click(&mut rt, &key);
    settle(&mut rt);
    click(&mut rt, "shape:layers");
    click(&mut rt, "hue:Violet");
    click(&mut rt, "icon-save");
    settle(&mut rt);
    let saved = Settings::load(&rt.state.settings_path).unwrap();
    assert_eq!(
        saved.project_marks,
        [ProjectMark {
            project: "rex-rune".into(),
            art: ProjectArt::Icon {
                name: "layers".into(),
                hue: 6
            }
        }]
    );
    // When the folder report is missing the session may use owner/repository.
    let model = &mut rt.state.hosts[1].model;
    model.places.remove("rail");
    model
        .sessions
        .iter_mut()
        .find(|s| s.session_id == "s")
        .unwrap()
        .label = "team/rex-rune".into();
    settle(&mut rt);
    click(&mut rt, &key);
    settle(&mut rt);
    click(&mut rt, "icon-reset");
    click(&mut rt, "icon-save");
    assert!(
        Settings::load(&rt.state.settings_path)
            .unwrap()
            .project_marks
            .is_empty()
    );
}

#[test]
fn focus_rail_before_and_after_draw() {
    let Some(mut camera) = Camera::new() else {
        return;
    };
    let (mut ws, _rx) = focus_fixture();
    let (sender, _sent) = flume::unbounded();
    framed_terminal(
        &mut ws,
        "billing",
        &sender,
        b"$ cargo test --locked --all-features\r\nrunning 128 tests\r\ntest result: ok. 128 passed; 0 failed\r\n$ ",
    );
    ws.settings.interface.sidebar_mode = SidebarMode::Minimal;
    let mut rt = crate::app::fonts::test_runtime(ws, view, (1024., 700.), Env::new(true, 2.));
    rt.on_key = Some(crate::app::input::on_key);
    settle(&mut rt);
    camera.snap(&mut rt, "focus-rail-before-minimal");

    click(&mut rt, "sidebar-mode-focus");
    settle(&mut rt);
    camera.snap(&mut rt, "focus-rail-after-focus");

    let first = pinned_row_key(&rt.state.settings.pinned_tabs[0]);
    click(&mut rt, &format!("focus-icon:{first}"));
    settle(&mut rt);
    assert!(has(&rt, "icon-save"));
    camera.snap(&mut rt, "project-icon");
    click(&mut rt, "shape:layers");
    click(&mut rt, "hue:Violet");
    rt.pointer_move(1., 1.);
    settle(&mut rt);
    camera.snap(&mut rt, "project-icon-choice");
    click(&mut rt, "icon-save");
    settle(&mut rt);
    camera.snap(&mut rt, "project-icon-saved");

    std::fs::remove_file(&rt.state.settings_path).ok();
}
