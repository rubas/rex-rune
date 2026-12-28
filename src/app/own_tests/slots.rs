//! Our tests beside those of `slots_tests.rs`.
use super::*;

fn auto_grid_fixture(
    count: usize,
    size: (f32, f32),
) -> (Runtime<Workspace>, [flume::Receiver<HostCommand>; 2]) {
    use super::workspaces_tests::add_session;
    let (mut ws, rx) = two_hosts(true, size);
    ws.sidebar.set_open(true);
    ws.settings.sidebar_open = true;
    ws.settings.hosts[0].label = "workstation".into();
    ws.settings.hosts[1].label = "build-host".into();
    let extra = ["docs", "backup", "mail-parser", "billing"];
    for id in extra {
        add_session(&mut ws, 0, id);
        add_session(&mut ws, 1, id);
    }
    let visits = [
        (0, "s0"),
        (1, "s1"),
        (0, "docs"),
        (1, "backup"),
        (0, "mail-parser"),
        (1, "billing"),
    ];
    let cap = rex_rune::slots::AutoGridCap::for_count(count);
    let saved_slots: Vec<_> = visits
        .into_iter()
        .take(count)
        .map(|(host, sess)| rex_rune::settings::workspaces::SavedSlot {
            endpoint: ws.settings.hosts[host].endpoint.clone(),
            session: sess.into(),
            window: Some("w".into()),
            label: sess.into(),
        })
        .collect();
    let layout = rex_rune::settings::workspaces::SavedLayout::AutoGrid {
        cap: cap.as_u8(),
        slots: saved_slots,
    };
    let id = rex_rune::settings::workspaces::new_id(&ws.settings.workspaces);
    ws.settings
        .workspaces
        .push(rex_rune::settings::workspaces::SavedWorkspace {
            id: id.clone(),
            name: "Focus".into(),
            layout: Some(layout),
        });
    ws.enter_workspace(&id, &mut rune::Tx::default());
    let mut rt = runtime_at(ws, size);
    frames(&mut rt);
    (rt, rx)
}

#[test]
fn auto_grid_5k_and_half_5k_reflow_rail_collapse_and_controls() {
    let (mut rt, rx) = auto_grid_fixture(6, (2560., 1440.));
    assert!(rt.state.slots.is_auto_grid());
    assert_eq!(
        rt.state.slots.auto_grid_cap(),
        Some(rex_rune::slots::AutoGridCap::Six)
    );
    assert!(has(&rt, "sidebar"));
    assert!(has(&rt, "autogrid-cap-switcher"));
    assert!(!has(&rt, "ready-rail-pill"));
    assert_eq!(rt.state.slot_rects().len(), 6, "3x2 at 2560x1440");
    assert!(rt.state.slots.folded.is_empty());
    // 1pt hairline gap, no draggable dividers in Auto-Grid
    assert!(rt.state.slot_dividers().is_empty());
    let rects6 = rt.state.slot_rects();
    assert_eq!(rects6[0].1[1], rects6[1].1[1]);
    assert_eq!(rects6[1].1[1], rects6[2].1[1]);
    assert!(rects6[3].1[1] > rects6[0].1[1]);

    // Live switching via toolbar 2 | 4 | 6 switcher
    click(&mut rt, "autogrid-cap:4");
    frames(&mut rt);
    assert_eq!(
        rt.state.slots.auto_grid_cap(),
        Some(rex_rune::slots::AutoGridCap::Four)
    );
    assert_eq!(rt.state.slot_rects().len(), 4, "2x2 at cap 4");
    assert_eq!(
        rt.state.slots.folded.len(),
        2,
        "2 slots folded, not deleted"
    );
    assert_eq!(rt.state.slots.leaves.len(), 6);

    click(&mut rt, "autogrid-cap:2");
    frames(&mut rt);
    assert_eq!(rt.state.slot_rects().len(), 2);
    assert_eq!(rt.state.slots.folded.len(), 4);

    click(&mut rt, "autogrid-cap:6");
    frames(&mut rt);
    assert_eq!(rt.state.slot_rects().len(), 6);
    assert!(rt.state.slots.folded.is_empty());

    // Shrink 2560x1440 -> 1280x1440: sidebar auto-collapses behind Ready pill without mutating setting
    rt.set_viewport((1280., 1440.), 1.);
    frames(&mut rt);
    assert!(rt.state.rail_auto_collapsed());
    assert!(!has(&rt, "sidebar"));
    assert!(
        rt.state.settings.sidebar_open,
        "saved preference stays untouched"
    );
    assert!(has(&rt, "ready-rail-pill"));
    assert!(!has(&rt, "autogrid-cap-switcher"));

    // Clicking Ready temporarily reveals the rail; clicking again hides it
    click(&mut rt, "ready-rail-pill");
    frames(&mut rt);
    assert!(has(&rt, "sidebar"));
    click(&mut rt, "ready-rail-pill");
    frames(&mut rt);
    assert!(!has(&rt, "sidebar"));

    // Shrinking further to 1280x720 folds excess slots without losing them
    rt.set_viewport((1280., 720.), 1.);
    frames(&mut rt);
    assert_eq!(rt.state.slot_rects().len(), 2);
    assert_eq!(rt.state.slots.folded.len(), 4);
    assert_eq!(rt.state.slots.leaves.len(), 6);

    // Widening back to 2560x1440 restores all 6 slots in exact order AND restores the sidebar rail!
    let expected_order: Vec<_> = rt.state.slots.leaves.iter().map(|s| s.id).collect();
    rt.set_viewport((2560., 1440.), 1.);
    frames(&mut rt);
    assert!(!rt.state.rail_auto_collapsed());
    assert!(has(&rt, "sidebar"));
    assert!(!has(&rt, "ready-rail-pill"));
    assert_eq!(rt.state.slot_rects().len(), 6);
    assert!(rt.state.slots.folded.is_empty());
    assert_eq!(
        rt.state
            .slots
            .leaves
            .iter()
            .map(|s| s.id)
            .collect::<Vec<_>>(),
        expected_order
    );

    // Zoom active slot expands to whole center area and restores on second toggle
    let zoomed_id = rt.state.slots.focused;
    assert_ne!(rt.state.slot_rects().len(), 1);
    rt.update(|s, tx| s.perform(Intent::Zoom, tx));
    frames(&mut rt);
    assert_eq!(rt.state.slot_rects().len(), 1);
    assert_eq!(
        rt.state.slot_rects()[0],
        (zoomed_id, rt.state.slot_bounds())
    );
    rt.update(|s, tx| s.perform(Intent::Zoom, tx));
    frames(&mut rt);
    assert_eq!(rt.state.slot_rects().len(), 6);

    // Directional swap (mod+alt+shift+right / down)
    let first = rt.state.slots.leaves[0].id;
    let right = rt.state.slots.leaves[1].id;
    rt.update(|s, tx| s.focus_slot(first, tx));
    frames(&mut rt);
    assert!(actions::run(
        &mut rt.state,
        slots::SWAP_DIRECTION,
        &json!({"direction": "right"}),
        &mut rune::Tx::default(),
    ));
    frames(&mut rt);
    assert_eq!(rt.state.slots.leaves[0].id, right);
    assert_eq!(rt.state.slots.leaves[1].id, first);

    // mod+alt+p binds client.tab.pin
    assert!(
        rex_rune::keymap::defaults()
            .bindings
            .iter()
            .any(|b| b.action == crate::app::pinned_tabs::PIN && !b.keys.is_empty()),
        "client.tab.pin has a default keybinding"
    );
    let pinned_before = rt.state.settings.pinned_tabs.len();
    assert!(actions::run(
        &mut rt.state,
        crate::app::pinned_tabs::PIN,
        &Value::Null,
        &mut rune::Tx::default(),
    ));
    assert_eq!(rt.state.settings.pinned_tabs.len(), pinned_before + 1);

    // Tuck focused slot (mod+alt+w) removes it non-destructively (zero HostCommand::Close) and reflows
    for r in &rx {
        r.try_iter().count();
    }
    assert!(actions::run(
        &mut rt.state,
        slots::TUCK,
        &Value::Null,
        &mut rune::Tx::default(),
    ));
    frames(&mut rt);
    assert_eq!(rt.state.slots.leaves.len(), 5);
    assert!(!rt.state.slots.leaves.iter().any(|s| s.id == first));
    for r in &rx {
        assert!(
            !r.try_iter().any(|c| matches!(c, HostCommand::Close { .. })),
            "tuck must never close any Rex pane/tab/session"
        );
    }
}

/// Run individually with `REX_TEST_SNAP_DIR` to render real PNG captures for 5K and Half-5K.
#[test]
fn auto_grid_5k_and_half_5k_draw() {
    let Some(mut camera) = super::pane_verb_tests::Camera::new() else {
        return;
    };
    let fonts = crate::app::fonts::load("IBM Plex Mono", &[]);
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");

    let mut ws = workspace_hosts(2);
    ws.settings.experimental.multi_server_workspaces = true;
    ws.sidebar.set_open(true);
    ws.settings.hosts[0].label = "workstation".into();
    ws.settings.hosts[1].label = "build-host".into();
    let _rx = [capture_host(&mut ws, 0), capture_host(&mut ws, 1)];

    let sessions = [
        (
            0,
            "billing",
            "block:b0",
            b"$ cargo test -p billing\r\nrunning 24 tests\r\ntest result: ok. 24 passed\r\n" as &[u8],
        ),
        (
            1,
            "docs",
            "block:b1",
            b"$ npm run build\r\nbuilt static site in 1.2s\r\nready on :4000\r\n",
        ),
        (
            0,
            "backup",
            "block:b2",
            b"$ rsync -av ~/work/backup /mnt/archive\r\nsending incremental file list\r\nsent 14.2M bytes\r\n",
        ),
        (
            1,
            "mail-parser",
            "block:b3",
            b"$ cargo clippy --all-targets\r\nChecking mail-parser v0.4.1\r\nFinished dev profile\r\n",
        ),
    ];
    for host in ws.hosts.iter_mut().take(2) {
        host.model.connected = true;
        host.model.connection_epoch = 7;
        host.model.protocol.api_revision = Some(22);
    }
    for (host, sess, block, output) in sessions {
        let model = &mut ws.hosts[host].model;
        let mut s = session(sess);
        s.label = sess.into();
        model.sessions.push(s);
        if model.selected.is_none() {
            model.selected = Some(sess.into());
        }
        let view: rexrs::api::session::ViewResponse = serde_json::from_value(json!({
            "revision": 1,
            "active_window_id": "w",
            "windows": [{
                "window_id": "w",
                "label": sess,
                "focused_block_id": block,
                "layers": [{
                    "kind": "tiled",
                    "layout": {"block_id": block},
                    "blocks": [{"block_id": block, "creator_name": "com.superlogical.terminal"}]
                }]
            }]
        }))
        .unwrap();
        model.views.insert(sess.into(), view);
        ws.active = host;
        let sender = ws.hosts[host].connection.commands.clone();
        let connection = rex_rune::connection::Connection {
            model: Default::default(),
            commands: rex_rune::connection::TerminalSender::new(sender, sess.into(), block.into()),
            wake: flume::unbounded().1,
        };
        let mut terminal = ghostty_vt::Terminal::new(ghostty_vt::TerminalOptions {
            cols: 80,
            rows: 24,
            ..Default::default()
        })
        .unwrap();
        terminal.vt_write(output);
        {
            let mut m = connection.model.lock().unwrap();
            m.connected = true;
            m.control_connected = true;
            m.frame = Some(std::sync::Arc::new(
                rex_rune::terminal::Renderer::new()
                    .unwrap()
                    .frame(&terminal)
                    .unwrap(),
            ));
        }
        let key = ws.term_key(block);
        let mut term = crate::app::term::Term::new(connection);
        term.refresh();
        ws.terminals.insert(key, term);
    }
    ws.active = 0;

    let saved_slots: Vec<_> = sessions
        .iter()
        .map(
            |(host, sess, _, _)| rex_rune::settings::workspaces::SavedSlot {
                endpoint: ws.settings.hosts[*host].endpoint.clone(),
                session: (*sess).into(),
                window: Some("w".into()),
                label: (*sess).into(),
            },
        )
        .collect();
    let id = rex_rune::settings::workspaces::new_id(&ws.settings.workspaces);
    ws.settings
        .workspaces
        .push(rex_rune::settings::workspaces::SavedWorkspace {
            id: id.clone(),
            name: "Auto-Grid".into(),
            layout: Some(rex_rune::settings::workspaces::SavedLayout::AutoGrid {
                cap: 4,
                slots: saved_slots,
            }),
        });
    ws.viewport = [2560., 1440.];
    ws.enter_workspace(&id, &mut rune::Tx::default());

    let mut rt = Runtime::with_text(
        ws,
        view,
        (2560., 1440.),
        Env::new(true, 1.),
        rune::text::TextSystem::new(fonts.files, fonts.families),
    );
    rt.on_key = Some(crate::app::input::on_key);
    let settle = |rt: &mut Runtime<Workspace>| {
        for _ in 0..40 {
            rt.frame(1. / 60.);
        }
    };
    settle(&mut rt);
    camera.snap(&mut rt, "autogrid-5k");

    // Half-5K: 1280x1440 with 2-column folded + Ready pill
    rt.update(|s, tx| s.set_auto_grid_cap(rex_rune::slots::AutoGridCap::Two, tx));
    rt.set_viewport((1280., 1440.), 1.);
    settle(&mut rt);
    camera.snap(&mut rt, "autogrid-half-5k");
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn default_experimental_shortcuts_forward_to_terminal_when_preview_is_off() {
    let (mut ws, _rx) = two_hosts(false, (1024., 700.));
    let (sender, keys) = flume::unbounded();
    let _terminal =
        super::pane_verb_tests::framed_terminal(&mut ws, "block:shared", &sender, b"$ ");
    let mut rt = runtime_at(ws, (1024., 700.));
    frames(&mut rt);

    for (key, shift) in [
        (Key::Text("p".into()), false),
        (Key::Text("w".into()), false),
        (Key::Left, true),
    ] {
        rt.key(rune::KeyEvent {
            key,
            mods: Mods {
                ctrl: true,
                alt: true,
                shift,
                ..Mods::default()
            },
        });
        frames(&mut rt);
    }
    let forwarded: Vec<_> = keys
        .try_iter()
        .filter(|c| {
            matches!(
                c,
                HostCommand::Terminal {
                    command: rex_rune::connection::Command::Key(_),
                    ..
                }
            )
        })
        .collect();
    assert_eq!(forwarded.len(), 3, "all three chords must reach the PTY");
    assert!(rt.state.notices.is_empty(), "no disabled notice toast");
}

#[test]
fn switching_cap_while_focused_on_folded_slot_and_claim_visible_skip_hidden_slots() {
    let (mut rt, rx) = auto_grid_fixture(4, (2560., 1440.));
    let fourth = rt.state.slots.leaves[3].id;
    let first = rt.state.slots.leaves[0].id;
    rt.update(|s, tx| s.focus_slot(fourth, tx));
    frames(&mut rt);
    assert_eq!(rt.state.slots.focused, fourth);

    // Switch cap to 2 while focused on the 4th slot: focus must move off the folded slot.
    click(&mut rt, "autogrid-cap:2");
    frames(&mut rt);
    assert!(rt.state.slots.is_folded(fourth));
    assert!(!rt.state.slots.is_folded(rt.state.slots.focused));
    assert_eq!(rt.state.slots.focused, first);
    assert_eq!(rt.state.model().selected.as_deref(), Some("s0"));

    // claim_visible must never claim folded or zoomed-out slots.
    rt.update(|s, tx| s.set_auto_grid_cap(rex_rune::slots::AutoGridCap::Four, tx));
    frames(&mut rt);
    for (host_idx, sess, block) in [
        (0, "s0", "block:c0"),
        (1, "s1", "block:c1"),
        (0, "docs", "block:c2"),
        (1, "backup", "block:c3"),
    ] {
        let sender = rt.state.hosts[host_idx].connection.commands.clone();
        let model = &mut rt.state.hosts[host_idx].model;
        let view: rexrs::api::session::ViewResponse = serde_json::from_value(json!({
            "revision": 1,
            "active_window_id": "w",
            "windows": [{
                "window_id": "w",
                "label": sess,
                "focused_block_id": block,
                "layers": [{
                    "kind": "tiled",
                    "layout": {"block_id": block},
                    "blocks": [{"block_id": block}]
                }]
            }]
        }))
        .unwrap();
        model.views.insert(sess.into(), view);
        model.terminals.insert(
            block.into(),
            rex_rune::connection::Connection {
                model: Default::default(),
                commands: rex_rune::connection::TerminalSender::new(
                    sender,
                    sess.into(),
                    block.into(),
                ),
                wake: flume::unbounded().1,
            },
        );
    }
    rt.update(|s, tx| {
        s.set_auto_grid_cap(rex_rune::slots::AutoGridCap::Two, tx);
        s.claimed.clear();
        s.window_focused = true;
        for r in &rx {
            r.try_iter().count();
        }
        s.claim_visible();
    });
    let claimed_blocks: Vec<String> = rx
        .iter()
        .flat_map(|r| r.try_iter())
        .filter_map(|cmd| match cmd {
            HostCommand::Claim { blocks, .. } => Some(blocks),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(claimed_blocks.contains(&"block:c0".to_owned()));
    assert!(claimed_blocks.contains(&"block:c1".to_owned()));
    assert!(
        !claimed_blocks.contains(&"block:c2".to_owned()),
        "folded slot 2 not claimed"
    );
    assert!(
        !claimed_blocks.contains(&"block:c3".to_owned()),
        "folded slot 3 not claimed"
    );

    // When zoomed to slot 0, slot 1 is not claimed either.
    rt.update(|s, tx| {
        s.perform(Intent::Zoom, tx);
        s.claimed.clear();
        for r in &rx {
            r.try_iter().count();
        }
        s.claim_visible();
    });
    let zoomed_claims: Vec<String> = rx
        .iter()
        .flat_map(|r| r.try_iter())
        .filter_map(|cmd| match cmd {
            HostCommand::Claim { blocks, .. } => Some(blocks),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(zoomed_claims, vec!["block:c0".to_owned()]);
}

#[test]
fn slot_header_zoom_button_and_chip_expand_and_restore_auto_grid() {
    let (mut ws, _rx) = two_hosts(true, (2560., 1440.));
    super::workspaces_tests::add_session(&mut ws, 0, "docs");
    super::workspaces_tests::add_session(&mut ws, 1, "backup");
    let slots = [
        (0, "s0", "block:z0"),
        (1, "s1", "block:z1"),
        (0, "docs", "block:z2"),
        (1, "backup", "block:z3"),
    ];
    for (host_idx, sess, block) in slots {
        let model = &mut ws.hosts[host_idx].model;
        let view: rexrs::api::session::ViewResponse = serde_json::from_value(json!({
            "revision": 1,
            "active_window_id": "w",
            "windows": [{
                "window_id": "w",
                "label": sess,
                "focused_block_id": block,
                "layers": [{
                    "kind": "tiled",
                    "layout": {"block_id": block},
                    "blocks": [{"block_id": block, "creator_name": "com.superlogical.terminal"}]
                }]
            }]
        }))
        .unwrap();
        model.views.insert(sess.into(), view);
        ws.active = host_idx;
        let sender = ws.hosts[host_idx].connection.commands.clone();
        super::pane_verb_tests::framed_terminal(&mut ws, block, &sender, b"$ ");
    }
    ws.active = 0;
    let saved_slots: Vec<_> = slots
        .iter()
        .map(
            |(host, sess, _)| rex_rune::settings::workspaces::SavedSlot {
                endpoint: ws.settings.hosts[*host].endpoint.clone(),
                session: (*sess).into(),
                window: Some("w".into()),
                label: (*sess).into(),
            },
        )
        .collect();
    let id = rex_rune::settings::workspaces::new_id(&ws.settings.workspaces);
    ws.settings
        .workspaces
        .push(rex_rune::settings::workspaces::SavedWorkspace {
            id: id.clone(),
            name: "ZoomGrid".into(),
            layout: Some(rex_rune::settings::workspaces::SavedLayout::AutoGrid {
                cap: 4,
                slots: saved_slots,
            }),
        });
    ws.enter_workspace(&id, &mut rune::Tx::default());
    let mut rt = runtime_at(ws, (2560., 1440.));
    frames(&mut rt);

    assert_eq!(rt.state.slot_rects().len(), 4);
    assert!(!has(&rt, "pane-zoomed:block:z0"));
    click(&mut rt, "pane-zoom:block:z0");
    frames(&mut rt);
    assert_eq!(rt.state.slot_rects().len(), 1);
    assert!(has(&rt, "pane-zoomed:block:z0"));

    click(&mut rt, "pane-zoomed:block:z0");
    frames(&mut rt);
    assert_eq!(rt.state.slot_rects().len(), 4);
    assert!(!has(&rt, "pane-zoomed:block:z0"));
}

/// The filter of a rail shown for a moment takes the keyboard though the sidebar is closed.
#[test]
fn typing_in_a_peeked_rail_filter_is_not_typing_in_a_pane() {
    let (mut rt, _rx) = auto_grid_fixture(2, (1280., 900.));
    rt.update(|s, _| {
        s.set_sidebar_mode(rex_rune::settings::interface::SidebarMode::Focus);
        s.sidebar.set_open(false);
    });
    frames(&mut rt);
    click(&mut rt, "ready-rail-pill");
    frames(&mut rt);
    click(&mut rt, "focus-rail-filter");
    assert!(rt.state.typing_in_rail_filter());
    click(&mut rt, "ready-rail-pill");
    frames(&mut rt);
    assert!(!rt.state.typing_in_rail_filter());
}
