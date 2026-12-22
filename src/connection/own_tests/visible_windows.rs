//! Our tests beside those of `visible_windows_tests.rs`.
use super::*;

#[tokio::test]
async fn overlay_window_streams_without_mutating_selected_and_cleans_up() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let terminal_view = |tabs: &[(&str, &str)]| {
                let mut view = view(tabs);
                for block in view
                    .windows
                    .iter_mut()
                    .flat_map(|w| &mut w.layers)
                    .flat_map(|l| &mut l.blocks)
                {
                    block.creator_name = Some(activity::TERMINAL.into());
                }
                view
            };
            let mut m = HostModel {
                selected: Some(SESSION.into()),
                foreground_window: Some("a".into()),
                clipboard: Some(clipboard::ClipboardCopy {
                    session: SESSION.into(),
                    block: "1".into(),
                    text: "kept".into(),
                }),
                views: HashMap::from([
                    (SESSION.into(), terminal_view(&[("a", "1"), ("b", "2")])),
                    (OTHER.into(), terminal_view(&[("c", "3")])),
                ]),
                sessions: vec![
                    session::Session {
                        session_id: SESSION.into(),
                        label: "first".into(),
                    },
                    session::Session {
                        session_id: OTHER.into(),
                        label: "second".into(),
                    },
                ],
                ..Default::default()
            };
            store_visibility(&mut m, selected_visibility(true));
            m.foreground_window = Some("a".into());
            let shared = Shared {
                model: Arc::new(Mutex::new(m)),
                wake: title_wake::HostWake::new(flume::bounded(1).0),
                dial: Default::default(),
            };
            let mut workers = HashMap::new();
            let (commands, _) = flume::unbounded();
            let mut state = ControlState {
                attached: HashSet::from([SESSION.to_owned()]),
                ..Default::default()
            };
            reconcile("unused", &shared, &commands, &mut workers, &state, false);
            assert_eq!(workers.len(), 1);
            assert!(workers.contains_key("1"));

            // Unattached OTHER session is requested by next_attach, never mirrored into selected.
            apply_overlay_window(
                Some(target(OTHER, Some("c"))),
                "unused",
                &shared,
                &commands,
                &mut workers,
                &mut state,
            );
            assert_eq!(
                next_attach(&shared.model.lock().unwrap(), &state).as_deref(),
                Some(OTHER)
            );
            assert!(
                !workers.contains_key("3"),
                "unattached overlay does not start worker yet"
            );

            // Once attached, overlay block streams into m.terminals without touching selected or slots.
            state.attached.insert(OTHER.to_owned());
            reconcile("unused", &shared, &commands, &mut workers, &state, false);
            assert_eq!(workers.len(), 2);
            {
                let m = shared.model.lock().unwrap();
                assert_eq!(m.selected.as_deref(), Some(SESSION));
                assert!(m.pre_split_selected.is_none());
                assert!(m.visible_windows.is_empty());
                assert!(m.terminals.contains_key("1"));
                assert!(m.terminals.contains_key("3"));
                assert!(m.block_on_screen(OTHER, "3"));
                assert!(m.clipboard.is_some());
                assert_eq!(m.foreground_window.as_deref(), Some("a"));
            }

            // Clearing OverlayWindow(None) prunes the overlay worker without disturbing selected.
            apply_overlay_window(None, "unused", &shared, &commands, &mut workers, &mut state);
            assert_eq!(workers.len(), 1);
            {
                let m = shared.model.lock().unwrap();
                assert_eq!(m.selected.as_deref(), Some(SESSION));
                assert!(m.terminals.contains_key("1"));
                assert!(!m.terminals.contains_key("3"));
                assert!(m.overlay_window.is_none());
            }

            // Session close clears active overlay_window and its worker/terminal.
            apply_overlay_window(
                Some(target(OTHER, Some("c"))),
                "unused",
                &shared,
                &commands,
                &mut workers,
                &mut state,
            );
            assert!(workers.contains_key("3"));
            let mut sweep = status_sweep::Reader::default();
            remove_session(&shared, &mut workers, &mut state, &mut sweep, OTHER);
            assert!(!workers.contains_key("3"));
            let m = shared.model.lock().unwrap();
            assert!(m.overlay_window.is_none());
            assert!(!m.terminals.contains_key("3"));
            assert_eq!(m.selected.as_deref(), Some(SESSION));
        })
        .await;
}

/// Answer Stack shows the pane that waits, which a zoom on its neighbour hides in the tab.
#[tokio::test]
async fn the_overlay_streams_every_pane_of_its_tab_also_a_hidden_one() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let mut split = view(&[("a", "1")]);
            split.windows[0].layers = serde_json::from_value(json!([{
                "kind": "tiled",
                "layout": {"direction": "horizontal", "children": [
                    {"block_id": "1"}, {"block_id": "2"}
                ]},
                "blocks": [
                    {"block_id": "1", "creator_name": activity::TERMINAL},
                    {"block_id": "2", "creator_name": activity::TERMINAL}
                ]
            }]))
            .unwrap();
            split.windows[0].zoomed_block_id = Some("1".into());
            split.windows[0].tiled_zoomed_block_id = Some("1".into());
            let mut m = HostModel {
                selected: Some(SESSION.into()),
                views: HashMap::from([(SESSION.into(), split)]),
                sessions: vec![session::Session {
                    session_id: SESSION.into(),
                    label: "first".into(),
                }],
                ..Default::default()
            };
            store_visibility(&mut m, selected_visibility(true));
            let shared = Shared {
                model: Arc::new(Mutex::new(m)),
                wake: title_wake::HostWake::new(flume::bounded(1).0),
                dial: Default::default(),
            };
            let mut workers = HashMap::new();
            let (commands, _) = flume::unbounded();
            let mut state = ControlState {
                attached: HashSet::from([SESSION.to_owned()]),
                ..Default::default()
            };
            let mut streams = |overlay: Option<VisibleWindow>| {
                apply_overlay_window(
                    overlay,
                    "unused",
                    &shared,
                    &commands,
                    &mut workers,
                    &mut state,
                );
                let mut panes: Vec<_> = workers.keys().cloned().collect();
                panes.sort();
                panes
            };
            assert_eq!(streams(None), ["1"]);
            assert_eq!(streams(Some(target(SESSION, Some("a")))), ["1", "2"]);
            assert_eq!(streams(None), ["1"], "the overlay is gone");
        })
        .await;
}

#[tokio::test]
async fn overlay_window_command_attaches_and_streams_hidden_host_without_mutating_selected() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 21).await;
        let req = next_control(&mut ws, 9).await;
        assert_eq!(req["method"], "session.bootstrap");
        let mut initial = boot();
        initial.attach_all.sessions.push(session::Session {
            session_id: OTHER.into(),
            label: "other".into(),
        });
        let mut s_view = view(&[("tab:a", "pane:a")]);
        for b in &mut s_view.windows[0].layers[0].blocks {
            b.creator_name = Some(activity::TERMINAL.into());
        }
        initial.selected_session.as_mut().unwrap().view = s_view;
        reply(&mut ws, &req, 1, json!(initial)).await;

        let req = next_control(&mut ws, 9).await;
        assert_eq!(req["method"], "test.ready");
        reply(&mut ws, &req, 2, json!({})).await;

        let req = next_control_strict_no_view(&mut ws).await;
        assert_eq!(req["method"], "session.attach");
        assert_eq!(req["payload"]["session_id"], OTHER);
        let mut other_view = view(&[("tab:o1", "pane:o1")]);
        for b in &mut other_view.windows[0].layers[0].blocks {
            b.creator_name = Some(activity::TERMINAL.into());
        }
        reply(
            &mut ws,
            &req,
            3,
            json!({"client_id":"client:test", "view": other_view}),
        )
        .await;

        loop {
            let req = next_control_strict_no_view(&mut ws).await;
            match req["method"].as_str().unwrap_or("") {
                "data.connect" => {
                    // Reject data ticket cleanly; PaneWorker stays in m.terminals while overlay is open.
                    let err = json!({"type":"response","id":req["id"],"error":{"code":"conflict","message":"ignored in control test","status":409}});
                    ws.send(tokio_tungstenite::tungstenite::Message::Text(
                        err.to_string().into(),
                    ))
                    .await
                    .unwrap();
                }
                "test.done" => {
                    reply(&mut ws, &req, 4, json!({})).await;
                    break;
                }
                other => panic!("unexpected RPC during overlay stream: {other}"),
            }
        }
    });

    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    until(&host, |m| {
        m.connected && m.selected.as_deref() == Some(SESSION)
    })
    .await;
    // Keep host hidden (e.g. another host is active) to prove overlay streams independently.
    host.commands.send(HostCommand::Visibility(false)).unwrap();
    host.commands
        .send(HostCommand::Request {
            method: "test.ready".into(),
            payload: json!({}),
        })
        .unwrap();
    until(&host, |m| !m.visible).await;

    host.commands
        .send(HostCommand::OverlayWindow(Some(target(
            OTHER,
            Some("tab:o1"),
        ))))
        .unwrap();
    until(&host, |m| m.terminals.contains_key("pane:o1")).await;
    {
        let m = host.model.lock().unwrap();
        assert_eq!(m.selected.as_deref(), Some(SESSION));
        assert!(!m.visible);
        assert!(m.visible_windows.is_empty());
        assert!(m.pre_split_selected.is_none());
        assert!(m.foreground_window.is_none());
    }

    host.commands
        .send(HostCommand::OverlayWindow(None))
        .unwrap();
    until(&host, |m| {
        !m.terminals.contains_key("pane:o1") && m.overlay_window.is_none()
    })
    .await;
    host.commands
        .send(HostCommand::Request {
            method: "test.done".into(),
            payload: json!({}),
        })
        .unwrap();
    tokio::time::timeout(Duration::from_secs(8), server)
        .await
        .unwrap()
        .unwrap();
}
