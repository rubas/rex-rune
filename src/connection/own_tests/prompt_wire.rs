//! Our tests beside those of `prompt_wire_tests.rs`.
use super::*;

async fn catalog_request(
    listener: &TcpListener,
    host: &HostConnection,
    epoch: u64,
) -> (
    Ws,
    Value,
    flume::Receiver<projects::Reply<projects::Catalog>>,
) {
    let (send, receive) = flume::bounded(1);
    command(
        host,
        HostCommand::Project {
            epoch,
            request: Box::new(projects::Request::List(send)),
        },
    );
    let mut list = timeout(WAIT, accept(listener, "rex.control.v1"))
        .await
        .unwrap();
    welcome(&mut list, 21).await;
    let request = next(&mut list, "client.action").await;
    assert_eq!(request["payload"]["args"], json!({"op":"list"}));
    (list, request, receive)
}

// The server processes actions in order on one socket. A background
// refresh must not hold up the user's next command or reset their connection.
#[tokio::test]
async fn project_catalog_does_not_block_the_controls_or_disconnect_them_on_failure() {
    let (listener, host) = fixture().await;
    let (mut ws, boot) = boot_req(&listener, 21).await;
    boot_empty(&mut ws, &boot).await;
    let epoch = until(&host, |m| m.connected.then_some(m.connection_epoch)).await;
    let (list, _, receive) = catalog_request(&listener, &host, epoch).await;
    barrier(&host);
    pass_barrier(&mut ws).await;
    drop(list);
    assert!(
        timeout(WAIT, receive.recv_async())
            .await
            .unwrap()
            .unwrap()
            .is_err()
    );
    barrier(&host);
    pass_barrier(&mut ws).await;
    assert_eq!(host.model.lock().unwrap().connection_epoch, epoch);
    drop(host);
    close(&mut ws).await;
}

#[tokio::test]
async fn project_action_rejects_oversized_tasks_and_waits_for_the_server_before_sending_more() {
    let (listener, host) = fixture().await;
    let (mut ws, boot) = boot_req(&listener, 21).await;
    boot_empty(&mut ws, &boot).await;
    let epoch = until(&host, |m| m.connected.then_some(m.connection_epoch)).await;
    let launch = |target, task: String| {
        let (reply, receive) = flume::bounded(1);
        command(
            &host,
            HostCommand::Project {
                epoch,
                request: Box::new(projects::Request::Start {
                    origin: (target != projects::Target::NoProject)
                        .then(|| "https://example.com/team/editor".into()),
                    target,
                    agent: projects::Agent::Codex,
                    model: Some("sonnet".into()),
                    effort: Some("xhigh".into()),
                    task,
                    phone: false,
                    reply,
                }),
            },
        );
        receive
    };
    // Each launch dials a data socket for its pane.
    let large = launch(projects::Target::NoProject, "x".repeat(65536));
    let _spare = accept(&listener, wire::PROTOCOL).await;
    let size_error = timeout(WAIT, large.recv_async())
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(size_error.contains("too long"), "{size_error}");
    let start = launch(
        projects::Target::Project("team/editor".into()),
        "Review changes".into(),
    );
    let _spare = accept(&listener, wire::PROTOCOL).await;
    let request = next(&mut ws, "client.action").await;
    assert_eq!(request["payload"]["action"], projects::ACTION);
    assert_eq!(
        request["payload"]["args"],
        json!({"op":"start","project":"team/editor","origin":"https://example.com/team/editor","agent":"codex","model":"sonnet","effort":"xhigh","task":"Review changes"})
    );
    barrier(&host);
    until(&host, |m| (m.actions_in_flight == 1).then_some(())).await;
    // Catalog reads also proceed when a launch holds the control queue.
    let (mut list, req, receive) = catalog_request(&listener, &host, epoch).await;
    error(
        &mut list,
        &req,
        "bad_request",
        "fatal: Cannot list projects",
    )
    .await;
    assert_eq!(
        timeout(WAIT, receive.recv_async())
            .await
            .unwrap()
            .unwrap()
            .unwrap_err(),
        "Cannot list projects"
    );
    assert!(matches!(
        timeout(WAIT, list.next()).await.unwrap(),
        Some(Ok(Message::Close(_)))
    ));
    reply(
        &mut ws,
        &request,
        11,
        json!({"result":{"session_id":"s","window_id":"t"}}),
    )
    .await;
    let tab = timeout(WAIT, start.recv_async())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(tab.window_id, "t");
    pass_barrier(&mut ws).await;
    let general = launch(projects::Target::NoProject, String::new());
    let _spare = accept(&listener, wire::PROTOCOL).await;
    let request = next(&mut ws, "client.action").await;
    assert_eq!(
        request["payload"]["args"],
        json!({"op":"start_without_project","agent":"codex","model":"sonnet","effort":"xhigh"})
    );
    reply(
        &mut ws,
        &request,
        12,
        json!({"result":{"session_id":"g","window_id":"w"}}),
    )
    .await;
    let tab = timeout(WAIT, general.recv_async())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(tab.window_id, "w");
    assert_eq!(host.model.lock().unwrap().connection_epoch, epoch);
    drop(host);
    close(&mut ws).await;
}

/// A recording goes in parts that fit a message, each under the ID of its recording.
#[tokio::test]
async fn voice_notes_reach_the_server_in_parts_beside_the_controls() {
    use base64::Engine as _;
    let (listener, host) = fixture().await;
    let (mut ws, boot) = boot_req(&listener, 21).await;
    boot_empty(&mut ws, &boot).await;
    let epoch = until(&host, |m| m.connected.then_some(m.connection_epoch)).await;
    let long: Vec<u8> = (0..70_000_u32).map(|i| (i % 251) as u8).collect();
    let sounds: [Vec<u8>; 2] = [long, b"short".to_vec()];
    let (reply_to, receive) = flume::bounded(1);
    command(
        &host,
        HostCommand::Project {
            epoch,
            request: Box::new(projects::Request::VoiceNotes {
                sounds: sounds.iter().map(|sound| sound.clone().into()).collect(),
                reply: reply_to,
            }),
        },
    );
    let mut aside = timeout(WAIT, accept(&listener, "rex.control.v1"))
        .await
        .unwrap();
    welcome(&mut aside, 21).await;
    let mut kept: Vec<(String, Vec<u8>)> = Vec::new();
    for seq in 1..=4 {
        let request = next(&mut aside, "client.action").await;
        let args = &request["payload"]["args"];
        assert_eq!(args["op"], "voice_note");
        let note = args["note"].as_str().unwrap().to_owned();
        let data = base64::engine::general_purpose::STANDARD.decode(args["data"].as_str().unwrap());
        if kept.last().is_none_or(|(last, _)| *last != note) {
            kept.push((note, Vec::new()));
        }
        kept.last_mut().unwrap().1.extend(data.unwrap());
        let path = format!("/notes/{}.mp3", kept.len());
        reply(&mut aside, &request, seq, json!({"result":{"path":path}})).await;
    }
    let sent: Vec<_> = kept.into_iter().map(|(_, sound)| sound).collect();
    assert_eq!(sent, sounds);
    let paths = timeout(WAIT, receive.recv_async()).await.unwrap().unwrap();
    assert_eq!(paths.unwrap(), ["/notes/1.mp3", "/notes/2.mp3"]);
    drop(host);
    close(&mut ws).await;
}

fn visit(window: String) -> HostCommand {
    HostCommand::Navigate {
        id: 1,
        epoch: None,
        deadline: Instant::now() + WAIT,
        session: SESSION.into(),
        window: Some(window),
        claim: true,
        focus_generation: None,
        size: Some((80, 24, 9, 18)),
    }
}

async fn refuse(ws: &mut WebSocketStream<TcpStream>, request: &Value) {
    let error = json!({"code":"conflict","message":"tab closed","status":409});
    let response = json!({"type":"response","id":request["id"],"error":error});
    send(ws, response).await;
}

/// No pane opens for an empty tab, so nothing else reads its refusal from the socket.
#[tokio::test]
async fn an_empty_tab_that_closes_during_the_visit_fails_it() {
    use input_tests::{live_pane, next};
    let (_listener, host, mut ws) = live_pane().await;
    command(&host, visit("empty".into()));
    next(&mut ws, "session.focus_window").await;
    let read = next(&mut ws, "session.attach").await;
    let windows = json!([{"window_id":"w1","layers":[]},{"window_id":"empty","layers":[]}]);
    let view = json!({"revision":2,"session_id":SESSION,"active_window_id":"w1","windows":windows});
    let attached = json!({"client_id":"client:test","view":view});
    reply(&mut ws, &read, 6, attached).await;
    let again = next(&mut ws, "session.focus_window").await;
    refuse(&mut ws, &again).await;
    let result = until(&host, |m| m.navigation_result).await;
    assert_eq!(result, (1, false));
}

/// On a slow link each round trip shows. The launch dials the data socket, the visit reads the
/// layout with its focus, and the ticket comes before the tab shows.
#[tokio::test]
async fn a_launched_tab_opens_in_two_round_trips_on_the_socket_dialed_with_the_launch() {
    for closed in [false, true] {
        open_launched_tab(closed).await;
    }
}

/// `closed`: another client closes the tab after Rex read the view that still lists it.
async fn open_launched_tab(closed: bool) {
    use input_tests::{live_pane, next};
    let (listener, host, mut ws) = live_pane().await;
    let epoch = host.model.lock().unwrap().connection_epoch;
    let (started, receive) = flume::bounded(1);
    command(
        &host,
        HostCommand::Project {
            epoch,
            request: Box::new(projects::Request::Start {
                target: projects::Target::Project("team/editor".into()),
                origin: None,
                agent: projects::Agent::Codex,
                model: None,
                effort: None,
                task: String::new(),
                phone: false,
                reply: started,
            }),
        },
    );
    let launch = next(&mut ws, "client.action").await;
    let mut data = accept(&listener, wire::PROTOCOL).await;
    let opened = json!({"result":{"session_id":SESSION,"window_id":"new"}});
    reply(&mut ws, &launch, 5, opened).await;
    let tab = timeout(WAIT, receive.recv_async()).await.unwrap().unwrap();
    command(&host, visit(tab.unwrap().window_id));
    let focus = next(&mut ws, "session.focus_window").await;
    let read = next(&mut ws, "session.attach").await;
    // Rex can answer the view first, from before the focus.
    let block = json!({"block_id":"block:new","creator_name":activity::TERMINAL});
    let layer = json!({"kind":"tiled","bounds":[0,0,1,1],"layout":{"block_id":"block:new"},"blocks":[block]});
    let windows = json!([{"window_id":"w1","layers":[]},{"window_id":"new","focused_block_id":"block:new","layers":[layer]}]);
    let view = json!({"revision":2,"session_id":SESSION,"active_window_id":"w1","windows":windows});
    let attached = json!({"client_id":"client:test","view":view});
    reply(&mut ws, &read, 6, attached).await;
    if closed {
        refuse(&mut ws, &focus).await;
    } else {
        reply(&mut ws, &focus, 6, json!({"revision":3})).await;
    }
    let owner = json!({"blocks":[{"block_id":"block:new","owner":"client:test"}]});
    let ticket = json!({"ticket":"AAAAAAAAAAAAAAAAAAAAAA","expires_in_ms":60000});
    for (method, answer) in [
        ("session.own_block".into(), owner),
        (format!("{}.resize", activity::TERMINAL), json!({})),
        ("data.connect".into(), ticket),
    ] {
        let request = next(&mut ws, &method).await;
        reply(&mut ws, &request, 7, answer).await;
    }
    if closed {
        let result = until(&host, |m| m.navigation_result).await;
        assert_eq!(result, (1, false), "the visit takes the refusal");
        return;
    }
    let first = timeout(WAIT, data.next()).await.unwrap().unwrap().unwrap();
    assert_eq!(
        first.into_data().len(),
        17,
        "the pane sends its ticket on it"
    );
    let model = host.model.lock().unwrap();
    assert_eq!(model.navigation_result, Some((1, true)));
    assert_eq!(
        model.window_of(SESSION).unwrap().window_id.as_deref(),
        Some("new")
    );
}

#[tokio::test]
async fn server_usage_reads_once_off_the_control_connection_without_a_session() {
    use rexrs::api::client::{InspectResponseAction, KeymapResponse};
    let (listener, host) = fixture().await;
    let (mut ws, boot) = boot_req(&listener, 21).await;
    boot_empty(&mut ws, &boot).await;
    let epoch = until(&host, |m| m.connected.then_some(m.connection_epoch)).await;
    let reply_map = KeymapResponse {
        actions: vec![InspectResponseAction::new(server_usage::ACTION).kind("lua")],
        ..Default::default()
    };
    host.model.lock().unwrap().keymap = Some(Arc::new(keymap::Snapshot {
        generation: 1,
        resolved: crate::keymap::Resolved::from_server(&reply_map, &Default::default()),
        reply: reply_map,
    }));
    let mut gate = server_usage::Reader::default();
    {
        let model = host.model.lock().unwrap();
        assert!(!gate.start(&model, epoch + 1));
        assert!(gate.start(&model, epoch));
        assert!(!gate.start(&model, epoch));
    }
    command(&host, HostCommand::ReadServerUsage { epoch });
    let mut probe = timeout(WAIT, accept(&listener, "rex.control.v1"))
        .await
        .unwrap();
    welcome(&mut probe, 21).await;
    let req = next(&mut probe, "client.action").await;
    assert_eq!(
        req["payload"],
        json!({"action":"server_usage","args":{"op":"snapshot"}})
    );
    barrier(&host);
    pass_barrier(&mut ws).await;
    reply(
        &mut probe,
        &req,
        11,
        json!({"result":{"cpus":4,"load":0.75,"used":512,"total":1024}}),
    )
    .await;
    let (_, usage) = until(&host, |m| m.server_usage).await;
    assert_eq!(usage.used, 512);
    assert_eq!(host.model.lock().unwrap().connection_epoch, epoch);
    drop(host);
    close(&mut ws).await;
}
