//! Our tests beside those of `layout_drop_tests.rs`.
use super::*;

#[tokio::test]
async fn move_to_background_makes_its_session_once_and_transfers_the_tabs_there() {
    for revision in [21, 22] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let mut ws = accept(&listener, "rex.control.v1").await;
            welcome(&mut ws, revision).await;
            let bootstrap = recv(&mut ws).await;
            assert_eq!(bootstrap["method"], "session.bootstrap");
            let mut initial = serde_json::to_value(boot()).unwrap();
            initial["attach_all"]["sessions"] = json!([{"session_id":SESSION,"label":"work"}]);
            reply(&mut ws, &bootstrap, 1, initial).await;
            let mut sent = Vec::new();
            let mut created = false;
            for seq in 2.. {
                let req = recv(&mut ws).await;
                let method = req["method"].as_str().unwrap();
                let id = req["payload"]["session_id"].as_str().unwrap_or(SESSION);
                let response = match method {
                    "session.create" => {
                        sent.push((method.to_owned(), req["payload"].clone()));
                        created = true;
                        json!({"session_id":THIRD})
                    }
                    "session.transfer_window" => {
                        sent.push((method.to_owned(), req["payload"].clone()));
                        json!({"revision":seq, "to_revision":seq})
                    }
                    "session.attach_all" => {
                        let mut sessions = vec![json!({"session_id":SESSION,"label":"work"})];
                        if created {
                            sessions.push(json!({"session_id":THIRD,"label":"background"}));
                        }
                        json!({"sessions":sessions})
                    }
                    "session.attach" => json!({"client_id":"client:test","view":view_of(id)}),
                    "session.view" => view_of(id),
                    "test.sentinel" => {
                        reply(&mut ws, &req, seq, json!({})).await;
                        break;
                    }
                    _ => json!({}),
                };
                reply(&mut ws, &req, seq, response).await;
            }
            sent
        });
        let host = HostConnection::spawn(endpoint, None, None, None, false, None);
        connected(&host).await;
        let epoch = host.model.lock().unwrap().connection_epoch;
        let to_background = |epoch, window: &str| HostCommand::TransferToLabelledSession {
            epoch,
            session: SESSION.into(),
            window: window.into(),
            label: "background".into(),
        };
        // A move from before a reconnect is dropped. Two moves sent before the first one's
        // session is listed share it: the second finds it.
        for (epoch, window) in [(epoch + 1, "w"), (epoch, "w"), (epoch, "w2")] {
            host.commands.send(to_background(epoch, window)).unwrap();
        }
        host.commands
            .send(HostCommand::Request {
                method: "test.sentinel".into(),
                payload: json!({}),
            })
            .unwrap();
        let actual = tokio::time::timeout(Duration::from_secs(8), server)
            .await
            .unwrap()
            .unwrap();
        let expected = if revision == 22 {
            vec![
                ("session.create".to_owned(), json!({"label":"background"})),
                (
                    "session.transfer_window".to_owned(),
                    json!({"session_id":SESSION,"window_id":"w","to_session_id":THIRD}),
                ),
                (
                    "session.transfer_window".to_owned(),
                    json!({"session_id":SESSION,"window_id":"w2","to_session_id":THIRD}),
                ),
            ]
        } else {
            Vec::new()
        };
        assert_eq!(actual, expected, "API {revision}");
        let model = host.model.lock().unwrap();
        assert_eq!(
            model
                .sessions
                .iter()
                .any(|s| s.session_id == THIRD && s.label == "background"),
            revision == 22,
            "the new session is listed"
        );
        // Its layout is read for the move and held as a background view, never opened.
        assert_eq!(model.views.contains_key(THIRD), revision == 22);
        assert_eq!(model.background_views.contains(THIRD), revision == 22);
    }
}
