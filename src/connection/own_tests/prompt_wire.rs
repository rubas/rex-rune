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
                    target,
                    agent: projects::Agent::Codex,
                    effort: Some(projects::Effort::XHigh),
                    task,
                    reply,
                }),
            },
        );
        receive
    };
    let large = launch(projects::Target::NoProject, "x".repeat(65536));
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
    let request = next(&mut ws, "client.action").await;
    assert_eq!(request["payload"]["action"], projects::ACTION);
    assert_eq!(
        request["payload"]["args"],
        json!({"op":"start","project":"team/editor","agent":"codex","effort":"xhigh","task":"Review changes"})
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
    let request = next(&mut ws, "client.action").await;
    assert_eq!(
        request["payload"]["args"],
        json!({"op":"start_without_project","agent":"codex","effort":"xhigh"})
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
