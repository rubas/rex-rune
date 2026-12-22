//! Our tests beside those of `event_order_tests.rs`.
use super::*;

/// When pane `b`'s status reply arrives against another client moving its tab from the
/// background session `OTHER` into the selected one, and which of the two sessions' layouts
/// this client is told about, and so reads, first.
#[derive(Clone, Copy, Debug)]
struct Move {
    /// The reply is in before the move; otherwise the move lands while the read is out and
    /// the reply follows both layout reads.
    reply_first: bool,
    destination_first: bool,
}

/// Move `b` from `OTHER` into `SESSION` on the server, and say so in `order`'s order.
async fn move_b(
    ws: &mut WebSocketStream<TcpStream>,
    views: &mut BTreeMap<&str, Value>,
    seq: &mut u64,
    order: Move,
) {
    views.insert(SESSION, terminal_view(SESSION, &["front", "b"]));
    views.insert(OTHER, terminal_view(OTHER, &["c"]));
    let sessions = if order.destination_first {
        [SESSION, OTHER]
    } else {
        [OTHER, SESSION]
    };
    for id in sessions {
        // Past every reply so far, whose seq covers what came before it.
        *seq += 1;
        views.get_mut(id).unwrap()["revision"] = json!(2);
        let changed = json!({"type":"event","seq":*seq,"payload":{"type":"session_event",
            "payload":{"session_id":id,"event":{"type":"session_view_changed",
            "payload":{"revision":2}}}}});
        send(ws, changed).await;
    }
}

/// The status of a pane that moves while the sweep reads it is shown whatever the order:
/// kept across the move, taken under its new session, or read again after a read the move
/// cancelled. Returns how many times the server was asked for it.
async fn a_pane_moved_while_its_status_is_read(order: Move) -> usize {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (move_now, mut moving) = tokio::sync::mpsc::unbounded_channel::<()>();
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 13).await;
        let request = recv(&mut ws).await;
        let mut boot = boot_with(&[OTHER]);
        boot["selected_session"]["view"] = terminal_view(SESSION, &["front"]);
        reply(&mut ws, &request, 1, boot).await;
        let mut views = BTreeMap::from([
            (SESSION, terminal_view(SESSION, &["front"])),
            (OTHER, terminal_view(OTHER, &["b", "c"])),
        ]);
        let working = json!({"records":[{"id":"","state":"working"}]});
        let mut seq = 2;
        let mut reads = 0;
        // The first read of `b`, held until both layouts after the move are read, and the
        // seq it started at.
        let mut held: Option<(Value, u64)> = None;
        let mut layouts_left = 0;
        loop {
            let request = tokio::select! {
                message = ws.next() => match message {
                    Some(Ok(Message::Text(text))) => serde_json::from_str::<Value>(&text).unwrap(),
                    _ => break,
                },
                Some(()) = moving.recv() => {
                    move_b(&mut ws, &mut views, &mut seq, order).await;
                    continue;
                }
            };
            let method = request["method"].as_str().unwrap_or_default().to_owned();
            let session = request["payload"]["session_id"]
                .as_str()
                .unwrap_or_default();
            let block = request["payload"]["block_id"].as_str().unwrap_or_default();
            let answer = match method.as_str() {
                "session.view" => views[session].clone(),
                "session.attach" => json!({"client_id":"client:test","view":views[session]}),
                m if m.ends_with(".program_status") && block == "b" => {
                    reads += 1;
                    if reads == 1 && !order.reply_first {
                        held = Some((request, seq));
                        move_b(&mut ws, &mut views, &mut seq, order).await;
                        layouts_left = 2;
                        continue;
                    }
                    working.clone()
                }
                m if m.ends_with(".program_status") => json!({"records":[]}),
                _ => json!({}),
            };
            reply(&mut ws, &request, seq, answer).await;
            if method.starts_with("session.") && layouts_left > 0 {
                layouts_left -= 1;
                if layouts_left == 0
                    && let Some((request, at)) = held.take()
                {
                    reply(&mut ws, &request, at, working.clone()).await;
                }
            }
        }
        reads
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    let working = |m: &HostModel| shown(m, "b").2 == Some(activity::ProgramState::Working);
    if order.reply_first {
        until(&host, working).await;
        move_now.send(()).unwrap();
    }
    let landed = |m: &HostModel| {
        m.views
            .get(SESSION)
            .is_some_and(|v| view_blocks(v).any(|b| b == "b"))
            && m.views
                .get(OTHER)
                .is_some_and(|v| !view_blocks(v).any(|b| b == "b"))
    };
    until(&host, |m| landed(m) && working(m)).await;
    // Nothing still on its way takes it back.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        working(&host.model.lock().unwrap()),
        "{order:?}: the moved pane lost its status"
    );
    drop(host);
    server.await.unwrap()
}

/// Read first, the pane's new session lists it throughout and one read counts. Read the
/// other way round, for a moment no view lists it: its records are forgotten and an
/// outstanding read cancelled, and its new session's layout brings it back to be read again.
#[tokio::test]
async fn a_pane_moved_around_its_status_read_shows_its_status() {
    for reply_first in [true, false] {
        for destination_first in [true, false] {
            let order = Move {
                reply_first,
                destination_first,
            };
            let reads = a_pane_moved_while_its_status_is_read(order).await;
            assert_eq!(reads, if destination_first { 1 } else { 2 }, "{order:?}");
        }
    }
}
