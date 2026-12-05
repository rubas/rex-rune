use super::*;

fn terminal_view(session: &str, blocks: &[&str]) -> Value {
    json!({"session_id":session,"revision":1,"windows":[{"window_id":format!("{session}/tab"),
        "layers":[{"kind":"tiled","blocks":blocks.iter().map(|b| json!({
            "block_id":b,"creator_name":activity::TERMINAL
        })).collect::<Vec<_>>()}]}]})
}
async fn status(ws: &mut WebSocketStream<TcpStream>, session: &str, block: &str) -> Value {
    let request = next(ws).await;
    assert_eq!(
        request["method"],
        format!("{}.program_status", activity::TERMINAL)
    );
    assert_eq!(
        request["payload"],
        json!({"session_id":session,"block_id":block,"args":{}})
    );
    request
}
async fn old_status(ws: &mut WebSocketStream<TcpStream>, session: &str, block: &str) {
    let request = status(ws, session, block).await;
    reply(
        ws,
        &request,
        2,
        json!({"records":[{"id":"","state":"blocked"}]}),
    )
    .await;
}
/// A pane's title and process reads, answered with its own title, and `cargo` running in a
/// folder named after it.
async fn metadata(ws: &mut WebSocketStream<TcpStream>, block: &str) {
    for method in ["title", "process"] {
        let request = next(ws).await;
        assert_eq!(
            request["method"],
            format!("{}.{method}", activity::TERMINAL)
        );
        assert_eq!(request["payload"]["block_id"], block);
        let answer = if method == "title" {
            json!({"title":format!("{block} title"),"owner":{"pid":7}})
        } else {
            json!({"foreground":{"pid":7,"name":"cargo","cwd":format!("/work/{block}")},
                "child":{"pid":1,"name":"zsh"}})
        };
        reply(ws, &request, 2, answer).await;
    }
}

#[tokio::test]
async fn sweep_selected_first_server_order_once_then_names_and_selection_reads_nothing_again() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (sent, mut ready) = tokio::sync::mpsc::unbounded_channel();
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 13).await;
        let request = recv(&mut ws).await;
        assert_eq!(request["method"], "session.bootstrap");
        let mut boot = boot_with(&[OTHER, THIRD]);
        boot["selected_session"]["view"] = terminal_view(SESSION, &["front"]);
        reply(&mut ws, &request, 1, boot).await;
        old_status(&mut ws, SESSION, "front").await;
        metadata(&mut ws, "front").await;
        for (session, blocks) in [(OTHER, vec!["b", "c"]), (THIRD, vec!["d"])] {
            let request = prefetched(&mut ws, session).await;
            reply(&mut ws, &request, 2, terminal_view(session, &blocks)).await;
            for block in blocks {
                old_status(&mut ws, session, block).await;
            }
        }
        // Then every pane's names, in the same order, still without attaching.
        for block in ["b", "c", "d"] {
            metadata(&mut ws, block).await;
        }
        sent.send(()).unwrap();
        // Selection still attaches, but reads nothing the pass already asked for.
        let request = next(&mut ws).await;
        assert_eq!(request["method"], "session.attach");
        reply(
            &mut ws,
            &request,
            3,
            json!({"client_id":"client:test", "view":terminal_view(OTHER, &["b", "c"])}),
        )
        .await;
        sent.send(()).unwrap();
        assert!(matches!(ws.next().await, Some(Ok(Message::Close(_)))));
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    prefetch(&host, &[OTHER, THIRD]);
    ready.recv().await.unwrap();
    until(&host, |m| {
        !m.activity_reading && !m.names_reading && m.activity.len() == 4 && m.programs.len() == 4
    })
    .await;
    {
        let m = host.model.lock().unwrap();
        assert!(!m.activity_incomplete);
        // Sessions this client never opened are named like the one it did.
        for block in ["front", "b", "c", "d"] {
            assert_eq!(m.title(block), Some(format!("{block} title").as_str()));
            assert_eq!(m.programs[block], "cargo");
            assert_eq!(m.directory_of(block), Some(format!("/work/{block}")));
        }
        assert_eq!(m.selected.as_deref(), Some(SESSION));
        assert!(
            m.activity
                .values()
                .flat_map(|r| r.values())
                .all(|r| !r.live)
        );
        assert!(m.terminals.is_empty(), "sweep does not attach data streams");
        // Every pane the pass read is known as read, so its next report is watched.
        let mut read: Vec<_> = m.status_read.iter().map(String::as_str).collect();
        read.sort_unstable();
        assert_eq!(read, ["b", "c", "d", "front"]);
    }
    host.commands
        .send(HostCommand::Select(OTHER.into()))
        .unwrap();
    ready.recv().await.unwrap();
    drop(host);
    server.await.unwrap();
}

#[tokio::test]
async fn sweep_refusals_are_not_retried_and_slow_status_does_not_block_commands() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (sent, mut ready) = tokio::sync::mpsc::unbounded_channel();
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 10).await;
        let request = recv(&mut ws).await;
        reply(&mut ws, &request, 1, boot_with(&[OTHER, THIRD])).await;
        let request = prefetched(&mut ws, OTHER).await;
        reply(
            &mut ws,
            &request,
            2,
            terminal_view(OTHER, &["slow", "refused"]),
        )
        .await;
        let slow = status(&mut ws, OTHER, "slow").await;
        sent.send(()).unwrap();
        // The slow read stays out. Meanwhile an ordinary request and its refresh are
        // answered, and the pass goes on to the next pane and the next session without
        // waiting for it. Those arrive in whatever order their timing gives.
        let (mut refused, mut third, mut answered) = (None, None, 0);
        while refused.is_none() || third.is_none() || answered < 2 {
            let request = next(&mut ws).await;
            let detached = request["id"].as_str().unwrap().starts_with("detached:");
            match request["method"].as_str().unwrap() {
                "session.focus_window" => {
                    reply(&mut ws, &request, 3, json!({})).await;
                    answered += 1;
                }
                "session.view" if !detached => {
                    assert_eq!(request["payload"]["session_id"], SESSION);
                    reply(
                        &mut ws,
                        &request,
                        3,
                        json!({"session_id":SESSION,"revision":2}),
                    )
                    .await;
                    answered += 1;
                }
                "session.view" => {
                    assert_eq!(request["payload"]["session_id"], THIRD);
                    assert!(third.replace(request).is_none(), "one layout read");
                }
                method => {
                    assert_eq!(method, format!("{}.program_status", activity::TERMINAL));
                    assert_eq!(request["payload"]["block_id"], "refused");
                    assert!(refused.replace(request).is_none(), "one status read");
                }
            }
        }
        reply(&mut ws, &slow, 4, json!({"records":[]})).await;
        let refuse = |request: &Value| json!({"type":"response","id":request["id"],"error":{"code":"not_supported","message":"no","status":400}});
        for request in [refused.unwrap(), third.unwrap()] {
            send(&mut ws, refuse(&request)).await;
        }
        // Names follow, once each, and a refused one is not retried either.
        metadata(&mut ws, "slow").await;
        for method in ["title", "process"] {
            let request = next(&mut ws).await;
            assert_eq!(
                request["method"],
                format!("{}.{method}", activity::TERMINAL)
            );
            assert_eq!(request["payload"]["block_id"], "refused");
            send(&mut ws, refuse(&request)).await;
        }
        sent.send(()).unwrap();
        // A later ordinary command does not restart either failed sweep read.
        answer_request(&mut ws).await;
        assert!(matches!(ws.next().await, Some(Ok(Message::Close(_)))));
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    ready.recv().await.unwrap();
    focus_window(&host);
    ready.recv().await.unwrap();
    until(&host, |m| !m.activity_reading && m.activity_incomplete).await;
    {
        // An answered read, even an empty one, makes the pane's next report a watched
        // one; a refused read does not.
        let m = host.model.lock().unwrap();
        assert!(m.status_read.contains("slow"));
        assert!(!m.status_read.contains("refused"));
    }
    focus_window(&host);
    until(&host, |m| m.views[SESSION].revision == 2).await;
    // Synchronize command completion before closing, rather than waiting for no requests.
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(host);
    server.await.unwrap();
}

#[tokio::test]
async fn sweep_new_panes_and_sessions_join_once_and_reconnect_restarts_one_pass() {
    const NEW: &str = "session:00000000-0000-0000-0000-000000000004";
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        for connection in 0..2 {
            let mut ws = accept(&listener, "rex.control.v1").await;
            welcome(&mut ws, 13).await;
            let request = recv(&mut ws).await;
            reply(&mut ws, &request, 1, boot_with(&[OTHER])).await;
            let request = prefetched(&mut ws, OTHER).await;
            reply(&mut ws, &request, 2, terminal_view(OTHER, &["b"])).await;
            old_status(&mut ws, OTHER, "b").await;
            metadata(&mut ws, "b").await;
            if connection == 0 {
                send(&mut ws, json!({"type":"event","seq":5,"payload":{"type":"session_event","payload":{
                    "session_id":OTHER,"event":{"type":"session_view_changed","payload":{"revision":2}}}}})).await;
                let request = next(&mut ws).await;
                assert_eq!(request["method"], "session.view");
                let mut view = terminal_view(OTHER, &["b", "new-pane"]);
                view["revision"] = json!(2);
                reply(&mut ws, &request, 6, view).await;
                old_status(&mut ws, OTHER, "new-pane").await;
                metadata(&mut ws, "new-pane").await;
                send(&mut ws, json!({"type":"event","seq":7,"payload":{"type":"session_created","payload":{"session_id":NEW}}})).await;
                let request = next(&mut ws).await;
                assert_eq!(request["method"], "session.attach_all");
                reply(
                    &mut ws,
                    &request,
                    8,
                    boot_with(&[OTHER, NEW])["attach_all"].clone(),
                )
                .await;
                let request = prefetched(&mut ws, NEW).await;
                reply(&mut ws, &request, 9, terminal_view(NEW, &["new-session"])).await;
                old_status(&mut ws, NEW, "new-session").await;
                metadata(&mut ws, "new-session").await;
                assert!(!matches!(ws.next().await, Some(Ok(Message::Text(_)))));
            } else {
                assert!(matches!(ws.next().await, Some(Ok(Message::Close(_)))));
            }
        }
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    until(&host, |m| {
        !m.activity_reading && m.programs.contains_key("new-session")
    })
    .await;
    host.commands.send(HostCommand::Reconnect).unwrap();
    until(&host, |m| !m.connected).await;
    host.commands.send(HostCommand::Reconnect).unwrap();
    until(&host, |m| {
        m.connection_epoch == 2 && !m.activity_reading && m.programs.contains_key("b")
    })
    .await;
    assert_eq!(host.model.lock().unwrap().activity.len(), 1);
    assert_eq!(host.model.lock().unwrap().programs.len(), 1);
    // What was read belongs to its connection: only this connection's one read remains.
    assert_eq!(
        host.model.lock().unwrap().status_read,
        std::collections::HashSet::from(["b".to_owned()])
    );
    drop(host);
    server.await.unwrap();
}

fn block_event(seq: u64, session: &str, block: &str, name: &str, payload: Value) -> Value {
    json!({"type":"event","seq":seq,"payload":{"type":"session_event","payload":{
        "session_id":session,"event":{"type":"block_event","payload":{"block_id":block,
            "creator_name":activity::TERMINAL,"name":name,"payload":payload}}}}})
}

#[tokio::test]
async fn a_record_removed_while_its_read_was_out_is_not_brought_back() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 13).await;
        let request = recv(&mut ws).await;
        reply(&mut ws, &request, 1, boot_with(&[OTHER])).await;
        let request = prefetched(&mut ws, OTHER).await;
        reply(&mut ws, &request, 2, terminal_view(OTHER, &["b"])).await;
        // The answer says Blocked; the program's record is removed right behind it. A
        // detached reply is handled after the event that follows it on the wire.
        let request = status(&mut ws, OTHER, "b").await;
        // Both frames in one flush, so the client reads the event right behind the reply.
        for frame in [
            json!({"type":"response","id":request["id"],"seq":3,
                "payload":{"records":[{"id":"","state":"blocked"}]}}),
            block_event(4, OTHER, "b", "program_status_removed", json!({"ids":[""]})),
        ] {
            ws.feed(Message::Text(frame.to_string().into()))
                .await
                .unwrap();
        }
        ws.flush().await.unwrap();
        metadata(&mut ws, "b").await;
        assert!(matches!(ws.next().await, Some(Ok(Message::Close(_)))));
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    until(&host, |m| {
        m.views.contains_key(OTHER) && !m.activity_reading && m.programs.contains_key("b")
    })
    .await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    {
        let m = host.model.lock().unwrap();
        assert!(
            !m.activity.contains_key("b"),
            "the removed record came back: {:?}",
            m.activity.get("b")
        );
        assert!(!m.activity_incomplete);
    }
    drop(host);
    server.await.unwrap();
}

#[tokio::test]
async fn a_live_report_for_an_unreached_session_reads_its_layout_next_and_stays_live() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 13).await;
        let request = recv(&mut ws).await;
        reply(&mut ws, &request, 1, boot_with(&[OTHER, THIRD])).await;
        // The pass starts on the first other session. While that read is out, a program
        // in the last session reports that it needs the person.
        let first = prefetched(&mut ws, OTHER).await;
        send(
            &mut ws,
            block_event(
                2,
                THIRD,
                "z",
                "program_status_changed",
                json!({"id":"","record":{"state":"blocked"}}),
            ),
        )
        .await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        reply(&mut ws, &first, 3, terminal_view(OTHER, &["b"])).await;
        // Its layout is read next, ahead of the first session's pane.
        let urgent = prefetched(&mut ws, THIRD).await;
        reply(&mut ws, &urgent, 4, terminal_view(THIRD, &["z"])).await;
        let request = status(&mut ws, OTHER, "b").await;
        reply(&mut ws, &request, 5, json!({"records":[]})).await;
        // The read of the reporting pane answers with something older than the report.
        let request = status(&mut ws, THIRD, "z").await;
        reply(
            &mut ws,
            &request,
            6,
            json!({"records":[{"id":"","state":"working"}]}),
        )
        .await;
        metadata(&mut ws, "b").await;
        metadata(&mut ws, "z").await;
        assert!(matches!(ws.next().await, Some(Ok(Message::Close(_)))));
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    until(&host, |m| {
        m.views.contains_key(THIRD) && !m.activity_reading && m.programs.len() == 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    {
        let m = host.model.lock().unwrap();
        let record = &m.activity["z"][""];
        assert_eq!(record.state, activity::ProgramState::Blocked);
        assert!(record.live, "still news, so the app can notify");
        // Both layouts are held for activity only: neither session was opened.
        assert!(m.background_views.contains(OTHER) && m.background_views.contains(THIRD));
        assert!(!m.background_views.contains(SESSION));
    }
    drop(host);
    server.await.unwrap();
}

#[tokio::test]
async fn three_reads_are_out_at_once_never_four_and_a_removal_goes_to_its_own_pane() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 13).await;
        let request = recv(&mut ws).await;
        reply(&mut ws, &request, 1, boot_with(&[OTHER])).await;
        let request = prefetched(&mut ws, OTHER).await;
        reply(
            &mut ws,
            &request,
            2,
            terminal_view(OTHER, &["a", "b", "c", "d"]),
        )
        .await;
        // Three panes are asked about without any answer; the fourth waits for room.
        let a = status(&mut ws, OTHER, "a").await;
        let b = status(&mut ws, OTHER, "b").await;
        let c = status(&mut ws, OTHER, "c").await;
        assert!(
            tokio::time::timeout(Duration::from_millis(250), recv(&mut ws))
                .await
                .is_err(),
            "a fourth read went out with three unanswered"
        );
        // One pane's record is removed while all three reads are out. The answers then
        // come back out of order, after the removal.
        send(
            &mut ws,
            block_event(3, OTHER, "b", "program_status_removed", json!({"ids":[""]})),
        )
        .await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let blocked = json!({"records":[{"id":"","state":"blocked"}]});
        for (request, seq) in [(&c, 4), (&b, 5)] {
            reply(&mut ws, request, seq, blocked.clone()).await;
        }
        // Room again: the fourth pane is read while the first is still out.
        let d = status(&mut ws, OTHER, "d").await;
        reply(&mut ws, &d, 6, json!({"records":[]})).await;
        reply(&mut ws, &a, 7, blocked).await;
        // Names wait for every status, and for room like any read.
        for block in ["a", "b", "c", "d"] {
            metadata(&mut ws, block).await;
        }
        assert!(matches!(ws.next().await, Some(Ok(Message::Close(_)))));
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    until(&host, |m| {
        m.views.contains_key(OTHER) && !m.activity_reading && m.programs.len() == 4
    })
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    {
        let m = host.model.lock().unwrap();
        for block in ["a", "c"] {
            assert_eq!(
                m.activity[block][""].state,
                activity::ProgramState::Blocked,
                "{block}"
            );
        }
        assert!(
            !m.activity.contains_key("b"),
            "the removal belongs to b alone"
        );
        assert!(!m.activity.contains_key("d"));
        assert!(!m.activity_incomplete);
    }
    drop(host);
    server.await.unwrap();
}

#[tokio::test]
async fn a_name_change_an_attach_answers_over_is_read_again_and_wins_over_an_older_read() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (sent, mut ready) = tokio::sync::mpsc::unbounded_channel();
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 13).await;
        let request = recv(&mut ws).await;
        reply(&mut ws, &request, 1, boot_with(&[OTHER])).await;
        let request = prefetched(&mut ws, OTHER).await;
        reply(&mut ws, &request, 2, terminal_view(OTHER, &["b"])).await;
        old_status(&mut ws, OTHER, "b").await;
        // The pass's title read stays out; its process read answers.
        let old = next(&mut ws).await;
        assert_eq!(old["method"], format!("{}.title", activity::TERMINAL));
        let request = next(&mut ws).await;
        assert_eq!(request["method"], format!("{}.process", activity::TERMINAL));
        reply(
            &mut ws,
            &request,
            2,
            json!({"foreground":{"pid":7,"name":"cargo"}}),
        )
        .await;
        sent.send(()).unwrap();
        // The pane is renamed while the attach is out. The attach answers after the event,
        // so the client's sequence cutoff drops the event, and its layout has no titles.
        let request = next(&mut ws).await;
        assert_eq!(request["method"], "session.attach");
        for frame in [
            block_event(3, OTHER, "b", "title_changed", json!({"title":"renamed"})),
            json!({"type":"response","id":request["id"],"seq":4,
                "payload":{"client_id":"client:test","view":terminal_view(OTHER, &["b"])}}),
        ] {
            ws.feed(Message::Text(frame.to_string().into()))
                .await
                .unwrap();
        }
        ws.flush().await.unwrap();
        // So the client asks for that title once more, and for nothing else.
        let request = next(&mut ws).await;
        assert_eq!(request["method"], format!("{}.title", activity::TERMINAL));
        assert_eq!(request["payload"]["block_id"], "b");
        reply(&mut ws, &request, 5, json!({"title":"renamed"})).await;
        // The older read answers last, with the name from before.
        reply(&mut ws, &old, 2, json!({"title":"before"})).await;
        sent.send(()).unwrap();
        assert!(matches!(ws.next().await, Some(Ok(Message::Close(_)))));
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    ready.recv().await.unwrap();
    until(&host, |m| m.programs.contains_key("b")).await;
    host.commands
        .send(HostCommand::Select(OTHER.into()))
        .unwrap();
    ready.recv().await.unwrap();
    until(&host, |m| {
        m.title("b") == Some("renamed") && !m.names_reading
    })
    .await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(host.model.lock().unwrap().title("b"), Some("renamed"));
    drop(host);
    server.await.unwrap();
}

#[tokio::test]
async fn a_status_removal_an_attach_answers_over_is_read_again_and_not_undone() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (sent, mut ready) = tokio::sync::mpsc::unbounded_channel();
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 13).await;
        let request = recv(&mut ws).await;
        reply(&mut ws, &request, 1, boot_with(&[OTHER])).await;
        let request = prefetched(&mut ws, OTHER).await;
        reply(&mut ws, &request, 2, terminal_view(OTHER, &["b"])).await;
        // The pass's status read stays out; the names answer.
        let old = status(&mut ws, OTHER, "b").await;
        metadata(&mut ws, "b").await;
        sent.send(()).unwrap();
        // The program clears its record while the attach is out, and the attach answers
        // after that event, so the client's sequence cutoff drops it.
        let request = next(&mut ws).await;
        assert_eq!(request["method"], "session.attach");
        for frame in [
            block_event(3, OTHER, "b", "program_status_removed", json!({"ids":[""]})),
            json!({"type":"response","id":request["id"],"seq":4,
                "payload":{"client_id":"client:test","view":terminal_view(OTHER, &["b"])}}),
        ] {
            ws.feed(Message::Text(frame.to_string().into()))
                .await
                .unwrap();
        }
        ws.flush().await.unwrap();
        let request = status(&mut ws, OTHER, "b").await;
        reply(&mut ws, &request, 5, json!({"records":[]})).await;
        // The older read answers last, with the record from before.
        reply(
            &mut ws,
            &old,
            2,
            json!({"records":[{"id":"","state":"blocked"}]}),
        )
        .await;
        sent.send(()).unwrap();
        assert!(matches!(ws.next().await, Some(Ok(Message::Close(_)))));
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    ready.recv().await.unwrap();
    until(&host, |m| m.programs.contains_key("b")).await;
    host.commands
        .send(HostCommand::Select(OTHER.into()))
        .unwrap();
    ready.recv().await.unwrap();
    until(&host, |m| !m.activity_reading).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    {
        let m = host.model.lock().unwrap();
        assert!(!m.activity.contains_key("b"), "{:?}", m.activity.get("b"));
        assert!(!m.activity_incomplete);
    }
    drop(host);
    server.await.unwrap();
}

#[tokio::test]
async fn a_layout_the_sidebar_retries_goes_before_the_names() {
    const PANES: usize = 30;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 13).await;
        let request = recv(&mut ws).await;
        reply(&mut ws, &request, 1, boot_with(&[OTHER, THIRD])).await;
        // The first layout fails, so the sidebar tries it again a second later.
        let request = prefetched(&mut ws, OTHER).await;
        send(
            &mut ws,
            json!({"type":"response","id":request["id"],
                "error":{"code":"internal","message":"busy","status":500}}),
        )
        .await;
        let blocks: Vec<String> = (0..PANES).map(|n| format!("p{n}")).collect();
        let blocks: Vec<&str> = blocks.iter().map(String::as_str).collect();
        let request = prefetched(&mut ws, THIRD).await;
        reply(&mut ws, &request, 2, terminal_view(THIRD, &blocks)).await;
        for block in &blocks {
            old_status(&mut ws, THIRD, block).await;
        }
        // At 25 ms a read, the names take longer than that second: the retry comes first.
        let mut names = 0;
        loop {
            let request = next(&mut ws).await;
            if request["method"] == "session.view" {
                assert_eq!(request["payload"]["session_id"], OTHER);
                break;
            }
            assert_eq!(request["payload"]["session_id"], THIRD);
            reply(&mut ws, &request, 2, json!({})).await;
            names += 1;
        }
        assert!(
            names < 2 * PANES,
            "the retry waited for all {names} name reads"
        );
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    prefetch(&host, &[OTHER, THIRD]);
    server.await.unwrap();
    drop(host);
}
