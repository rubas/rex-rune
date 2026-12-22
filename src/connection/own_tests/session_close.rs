//! Our tests beside those of `session_close_tests.rs`.
use super::*;

#[tokio::test]
async fn closing_a_session_elsewhere_keeps_the_host_connected_in_any_event_order() {
    let changed = json!({"type":"session_event","payload":{"session_id":OTHER,
        "event":{"type":"session_view_changed","payload":{"revision":2}}}});
    let closed = json!({"type":"session_event","payload":{"session_id":OTHER,
        "event":{"type":"block_closed","payload":{"block_id":"b"}}}});
    let gone = json!({"type":"session_destroyed","payload":{"session_id":OTHER}});
    for attached in [false, true] {
        for events in [
            [&changed, &closed, &gone],
            [&closed, &changed, &gone],
            [&changed, &gone, &closed],
            [&closed, &gone, &changed],
            [&gone, &changed, &closed],
            [&gone, &closed, &changed],
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let endpoint = format!("http://{}", listener.local_addr().unwrap());
            let host = HostConnection::spawn(endpoint, None, None, None, false, None);
            let mut ws = accept(&listener, "rex.control.v1").await;
            welcome(&mut ws, transport::API_REVISION).await;
            let mut boot = boot_with(&[OTHER]);
            if attached {
                boot["attached_sessions"] = json!([{
                    "session":{"session_id":OTHER,"label":OTHER}, "view":view_of(OTHER)
                }]);
            }
            let req = next(&mut ws).await;
            reply(&mut ws, &req, 1, boot).await;
            connected(&host).await;
            if !attached {
                prefetch(&host, &[OTHER]);
                let read = prefetched(&mut ws, OTHER).await;
                reply(&mut ws, &read, 2, view_of(OTHER)).await;
            }
            until(&host, |m| m.views.contains_key(OTHER)).await;
            let before = epoch(&host);
            for (seq, payload) in (3..).zip(events) {
                send(&mut ws, json!({"type":"event","seq":seq,"payload":payload})).await;
            }
            if events[0] != &gone {
                let read = next(&mut ws).await;
                let method = if attached {
                    "session.attach"
                } else {
                    "session.view"
                };
                assert_eq!(read["method"], method);
                assert_eq!(read["payload"]["session_id"], OTHER);
                send(
                    &mut ws,
                    json!({"type":"response","id":read["id"],"seq":5,
                    "error":{"code":"session_not_found","message":"closed","status":404}}),
                )
                .await;
            }
            // An event for the surviving session must still arrive on the original socket.
            send(
                &mut ws,
                json!({"type":"event","seq":6,"payload":{"type":"session_event",
                "payload":{"session_id":SESSION,"event":{"type":"session_label_changed",
                "payload":{"label":"alive"}}}}}),
            )
            .await;
            until(&host, |m| {
                !m.connected || m.sessions.iter().any(|s| s.label == "alive")
            })
            .await;
            let m = host.model.lock().unwrap();
            assert!(m.connected, "lost the host on {events:?}: {}", m.status);
            assert_eq!(m.connection_epoch, before);
            assert_eq!(m.selected.as_deref(), Some(SESSION));
            assert_eq!(m.sessions.len(), 1);
            assert_eq!(m.sessions[0].session_id, SESSION);
            assert!(!m.views.contains_key(OTHER));
        }
    }
}
