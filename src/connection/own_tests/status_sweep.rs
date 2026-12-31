//! Our tests beside those of `status_sweep_tests.rs`.
use super::*;

#[tokio::test]
async fn a_name_change_an_attach_answers_over_is_kept_over_an_older_read() {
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
        // The pane is renamed while the attach is out, and the attach answers after the
        // event: its layout has no titles, so the client keeps the event.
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
        // The older read answers last, with the name from before, and nothing else is read.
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
async fn a_process_read_that_took_too_long_is_asked_again() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 13).await;
        let request = recv(&mut ws).await;
        let mut boot = boot_with(&[]);
        boot["selected_session"]["view"] = terminal_view(SESSION, &["front"]);
        reply(&mut ws, &request, 1, boot).await;
        old_status(&mut ws, SESSION, "front").await;
        let request = next(&mut ws).await;
        assert_eq!(request["method"], format!("{}.title", activity::TERMINAL));
        reply(&mut ws, &request, 2, json!({"title":"front"})).await;
        // A busy server takes longer for the first one than the selected session waits.
        for answers in [false, true] {
            let request = next(&mut ws).await;
            assert_eq!(request["method"], format!("{}.process", activity::TERMINAL));
            if answers {
                let process = json!({"foreground":{"pid":7,"name":"claude"}});
                reply(&mut ws, &request, 3, process).await;
            }
        }
        assert!(matches!(ws.next().await, Some(Ok(Message::Close(_)))));
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    until(&host, |m| {
        m.programs.get("front").is_some_and(|p| p == "claude")
    })
    .await;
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
