//! What a plugin's block is spared while it is starting or down, and what only Rex's own terminals
//! get.
use super::*;
use rexrs::api::session;

fn layer_block(id: &str, creator: &str, ui: &[&str]) -> session::LayerBlock {
    session::LayerBlock {
        block_id: Some(id.into()),
        creator_name: Some(creator.into()),
        label: Some(id.into()),
        owner: Some("client:test".into()),
        ui: ui.iter().map(|kind| (*kind).to_owned()).collect(),
        ..Default::default()
    }
}

fn view_with(blocks: Vec<session::LayerBlock>, revision: u64) -> session::ViewResponse {
    let focused = blocks.first().and_then(|b| b.block_id.clone());
    session::ViewResponse {
        session_id: Some(SESSION.into()),
        label: Some("snapshot".into()),
        revision,
        active_window_id: Some("w1".into()),
        windows: vec![session::Window {
            window_id: Some("w1".into()),
            focused_block_id: focused,
            layers: vec![session::Layer {
                layer_id: Some("l1".into()),
                kind: "tiled".into(),
                blocks,
                ..Default::default()
            }],
            ..Default::default()
        }],
    }
}

fn boot_with(view: session::ViewResponse) -> Value {
    let mut value = json!(boot());
    value["attach_all"]["sessions"] = json!([{"session_id": SESSION, "label": "snapshot"}]);
    value["selected_session"]["view"] = json!(view);
    value
}

fn empty_snapshot() -> Vec<u8> {
    let source = ghostty_vt::Terminal::new(ghostty_vt::TerminalOptions {
        cols: 20,
        rows: 4,
        max_scrollback: 1 << 12,
    })
    .unwrap();
    ghostty_vt::snapshot::encode(&source).unwrap().to_vec()
}

async fn greet(ws: &mut WebSocketStream<TcpStream>) {
    let mut welcome = vec![0; 32];
    welcome[0] = 0x81;
    welcome[24] = 1;
    ws.send(Message::Binary(welcome.into())).await.unwrap();
    ws.send(Message::Binary(empty_snapshot().into()))
        .await
        .unwrap();
}

async fn wait_pane_live(host: &HostConnection, block: &str) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let live = host
                .model
                .lock()
                .unwrap()
                .terminals
                .get(block)
                .is_some_and(|t| {
                    let m = t.model.lock().unwrap();
                    m.connected && m.control_connected
                });
            if live {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("plugin terminal stream did not become live");
}

fn key_payload(text: &str) -> Value {
    json!({
        "key": "key_a",
        "mods": "",
        "consumed_mods": "",
        "text": text,
        "unshifted_codepoint": text.chars().next().map_or(0, |c| c as u32),
        "composing": false,
        "action": "press",
    })
}

fn down(mut block: session::LayerBlock, state: &str) -> session::LayerBlock {
    block.availability = Some(session::Availability {
        state: state.into(),
        reason: "plugin_crashed".into(),
        message: Some("the plugin crashed".into()),
        retry_at: None,
    });
    block
}

/// What a test does to every open terminal stream.
#[derive(Clone, Debug)]
enum Stream {
    Output(&'static [u8]),
    Drop,
}

/// Picks the refusal code for a request, if any.
type Refuse = fn(&str, &Value) -> Option<&'static str>;

/// A scripted Rex server: it answers every request from the view it holds now, records each
/// one, sends the events a test pushes, and keeps terminal streams open until told otherwise.
struct BlockServer {
    endpoint: String,
    view: Arc<Mutex<session::ViewResponse>>,
    events: tokio::sync::mpsc::UnboundedSender<Value>,
    requests: tokio::sync::mpsc::UnboundedReceiver<(String, Value)>,
    streams: tokio::sync::broadcast::Sender<Stream>,
}

impl BlockServer {
    #[allow(clippy::result_large_err)] // tungstenite's callback fixes the error type.
    async fn start(revision: u32, view: session::ViewResponse, refuse: Refuse) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let view = Arc::new(Mutex::new(view));
        let shown = view.clone();
        let (events, mut pushed) = tokio::sync::mpsc::unbounded_channel::<Value>();
        let (record, requests) = tokio::sync::mpsc::unbounded_channel();
        let (streams, _) = tokio::sync::broadcast::channel(16);
        let outputs = streams.clone();
        tokio::spawn(async move {
            let mut control: Option<WebSocketStream<TcpStream>> = None;
            let mut seq = 1;
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let (tcp, _) = accepted.unwrap();
                        let mut path = String::new();
                        let mut ws = tokio_tungstenite::accept_hdr_async(
                            tcp,
                            |request: &tokio_tungstenite::tungstenite::handshake::server::Request,
                             mut response: tokio_tungstenite::tungstenite::handshake::server::Response| {
                                path = request.uri().path().to_owned();
                                if let Some(protocol) = request.headers().get("Sec-WebSocket-Protocol") {
                                    response
                                        .headers_mut()
                                        .insert("Sec-WebSocket-Protocol", protocol.clone());
                                }
                                Ok(response)
                            },
                        )
                        .await
                        .unwrap();
                        if path == "/api/control" {
                            welcome(&mut ws, revision).await;
                            control = Some(ws);
                        } else {
                            tokio::spawn(serve_stream(ws, outputs.subscribe()));
                        }
                    }
                    message = async { control.as_mut().unwrap().next().await }, if control.is_some() => {
                        let Some(Ok(Message::Text(text))) = message else {
                            if !matches!(message, Some(Ok(_))) {
                                control = None;
                            }
                            continue;
                        };
                        let ws = control.as_mut().unwrap();
                        let request: Value = serde_json::from_str(&text).unwrap();
                        let method = request["method"].as_str().unwrap_or_default().to_owned();
                        let _ = record.send((method.clone(), request["payload"].clone()));
                        seq += 1;
                        if let Some(code) = refuse(&method, &request["payload"]) {
                            send(ws, json!({"type":"response","id":request["id"],
                                "error":{"code":code,"message":"no","status":404}})).await;
                            continue;
                        }
                        let view = shown.lock().unwrap().clone();
                        let payload = match method.as_str() {
                            "session.bootstrap" => boot_with(view),
                            "session.attach" => json!({"client_id":"client:test","view":view}),
                            "session.view" => json!(view),
                            "data.connect" => json!({"ticket":"AAAAAAAAAAAAAAAAAAAAAA"}),
                            _ => json!({}),
                        };
                        reply(ws, &request, seq, payload).await;
                    }
                    Some(event) = pushed.recv(), if control.is_some() => {
                        seq += 1;
                        send(control.as_mut().unwrap(), json!({"type":"event","seq":seq,
                            "payload":{"type":"session_event",
                                "payload":{"session_id":SESSION,"event":event}}})).await;
                    }
                }
            }
        });
        Self {
            endpoint,
            view,
            events,
            requests,
            streams,
        }
    }

    fn spawn(&self) -> HostConnection {
        HostConnection::spawn(self.endpoint.clone(), None, None, None, true, None)
    }

    /// Changes `block`, then says so as Rex does: the layout that has it follows its own event.
    fn change(&self, block: &session::LayerBlock) {
        let mut view = self.view.lock().unwrap();
        view.revision += 1;
        for b in &mut view.windows[0].layers[0].blocks {
            if b.block_id == block.block_id {
                *b = block.clone();
            }
        }
        for event in [
            json!({"type":"block_availability_changed",
                "payload":{"block_id":block.block_id,"availability":block.availability}}),
            json!({"type":"session_view_changed","payload":{"revision":view.revision}}),
        ] {
            self.events.send(event).unwrap();
        }
    }

    /// Every request up to one queued now, which the host answers after all before it.
    async fn seen(&mut self, host: &HostConnection) -> Vec<(String, Value)> {
        host.commands
            .send(HostCommand::Request {
                method: "test.sentinel".into(),
                payload: json!({}),
            })
            .unwrap();
        self.seen_until(|method, _| method == "test.sentinel").await
    }

    async fn seen_until(&mut self, last: impl Fn(&str, &Value) -> bool) -> Vec<(String, Value)> {
        let mut seen = Vec::new();
        loop {
            let next = tokio::time::timeout(Duration::from_secs(8), self.requests.recv()).await;
            let Ok(Some((method, payload))) = next else {
                panic!("the expected request never came after {seen:?}");
            };
            let done = last(&method, &payload);
            seen.push((method, payload));
            if done {
                return seen;
            }
        }
    }
}

async fn serve_stream(
    mut ws: WebSocketStream<TcpStream>,
    mut outputs: tokio::sync::broadcast::Receiver<Stream>,
) {
    // A restarted plugin does not know the old stream: refuse to resume it.
    let hello = ws.next().await.unwrap().unwrap().into_data();
    if hello[0] == 2 {
        let _ = ws.send(Message::Binary(vec![0x82, 1].into())).await;
        return;
    }
    greet(&mut ws).await;
    loop {
        tokio::select! {
            output = outputs.recv() => match output {
                Ok(Stream::Output(bytes)) => {
                    let _ = ws.send(Message::Binary(bytes.to_vec().into())).await;
                }
                _ => return,
            },
            message = ws.next() => if !matches!(message, Some(Ok(_))) {
                return;
            },
        }
    }
}

/// The terminal methods sent for `block`, as (creator, short name).
fn terminal_calls<'a>(seen: &'a [(String, Value)], block: &str) -> Vec<(&'a str, &'a str)> {
    seen.iter()
        .filter(|(_, payload)| payload["block_id"] == block)
        .filter_map(|(method, _)| method.rsplit_once('.'))
        .filter(|(_, name)| matches!(*name, "resize" | "set_theme" | "reset" | "clear" | "write"))
        .collect()
}

fn tickets(seen: &[(String, Value)], block: &str) -> usize {
    seen.iter()
        .filter(|(method, payload)| method == "data.connect" && payload["block_id"] == block)
        .count()
}

fn terminal(host: &HostConnection, block: &str, command: Command) {
    host.commands
        .send(HostCommand::Terminal {
            session: SESSION.into(),
            block: block.into(),
            command,
        })
        .unwrap();
}

fn theme(host: &HostConnection, colour: &str) {
    host.commands
        .send(HostCommand::Theme(Some(SetTheme::new().foreground(colour))))
        .unwrap();
}

/// Waits for `block`'s pane to be as `done` says.
async fn pane(host: &HostConnection, block: &str, done: impl Fn(&Model) -> bool) {
    until(host, |m| {
        m.terminals
            .get(block)
            .is_some_and(|t| done(&t.model.lock().unwrap()))
    })
    .await;
}

const REAL: &str = "block:01a2a119-0000-7a54-b65d-000000000001";

const PLUGIN: &str = "block:01a2a119-0000-7a54-b65d-000000000002";

const FILES: &str = "com.superlogical.fs";

#[tokio::test]
async fn a_plugins_theme_refusal_leaves_the_hosts_terminals_themed() {
    // Several plugins, as panes are asked in no fixed order: one is all but sure to answer
    // before the terminal does.
    let plugins = ["block:p1", "block:p2", "block:p3", "block:p4"];
    let mut blocks = vec![layer_block(REAL, activity::TERMINAL, &["terminal"])];
    blocks.extend(plugins.map(|id| layer_block(id, FILES, &["terminal"])));
    let mut server = BlockServer::start(64, view_with(blocks, 1), |method, payload| {
        (method == "com.superlogical.fs.set_theme").then(|| {
            if payload["block_id"] == "block:p1" {
                "method_not_found"
            } else {
                "not_supported"
            }
        })
    })
    .await;
    let host = server.spawn();
    wait_pane_live(&host, REAL).await;
    server.seen(&host).await;

    for colour in ["#ffffff", "#eeeeee"] {
        theme(&host, colour);
        let mut seen = server.seen(&host).await;
        // Another pass sends nothing more: each plugin's refusal is remembered.
        seen.extend(server.seen(&host).await);
        assert_eq!(
            terminal_calls(&seen, REAL),
            [(activity::TERMINAL, "set_theme")],
            "{colour}"
        );
        for plugin in plugins {
            assert_eq!(
                terminal_calls(&seen, plugin),
                [(FILES, "set_theme")],
                "{colour} {plugin}"
            );
        }
        let m = host.model.lock().unwrap();
        assert!(!m.themes_unsupported);
        assert!(m.theme_declared);
        assert_eq!(m.notice, None);
    }
}

#[tokio::test]
async fn a_crashed_plugin_keeps_its_stream_gets_no_calls_and_is_told_everything_when_back() {
    let plugin = layer_block(PLUGIN, FILES, &["terminal"]);
    let mut server = BlockServer::start(64, view_with(vec![plugin.clone()], 1), |_, _| None).await;
    let host = server.spawn();
    wait_pane_live(&host, PLUGIN).await;
    terminal(&host, PLUGIN, Command::Resize(100, 30, 8, 16));
    theme(&host, "#ffffff");
    let seen = server.seen(&host).await;
    assert_eq!(
        terminal_calls(&seen, PLUGIN),
        [(FILES, "resize"), (FILES, "set_theme")]
    );

    // The interface may be left out while the plugin is down: the pane stays all the same.
    server.change(&down(layer_block(PLUGIN, FILES, &[]), "unavailable"));
    pane(&host, PLUGIN, |m| m.unavailable).await;
    for command in [
        Command::Key(key_payload("x")),
        Command::Paste("text".into()),
        Command::Resize(80, 25, 8, 16),
        Command::Reset,
        Command::Clear,
        Command::Reconnect,
    ] {
        terminal(&host, PLUGIN, command);
    }
    theme(&host, "#eeeeee");
    let seen = server.seen(&host).await;
    assert!(
        !seen
            .iter()
            .any(|(_, payload)| payload["block_id"] == PLUGIN),
        "a block that is down is sent nothing: {seen:?}"
    );
    pane(&host, PLUGIN, |m| m.connected && m.control_connected).await;

    // Back: the last size asked for and the current theme go out, on the same stream.
    server.change(&plugin);
    pane(&host, PLUGIN, |m| !m.unavailable && m.connected).await;
    terminal(&host, PLUGIN, Command::Key(key_payload("y")));
    let seen = server
        .seen_until(|method, _| method.ends_with(".set_theme"))
        .await;
    let mut rest = server.seen(&host).await;
    rest.splice(0..0, seen);
    assert_eq!(
        terminal_calls(&rest, PLUGIN),
        [(FILES, "resize"), (FILES, "set_theme")]
    );
    let args = |name: &str| {
        rest.iter()
            .find(|(method, _)| method.ends_with(name))
            .map(|(_, payload)| payload["args"].clone())
            .unwrap()
    };
    assert_eq!(args(".resize")["columns"], 80);
    assert_eq!(args(".set_theme")["foreground"], "#eeeeee");
    let keys: Vec<_> = rest
        .iter()
        .filter(|(method, _)| method == "client.key")
        .map(|(_, payload)| payload["key"]["text"].clone())
        .collect();
    assert_eq!(keys, ["y"], "input made while it was down is not replayed");
    assert_eq!(tickets(&rest, PLUGIN), 0, "the open stream was kept");
}

#[tokio::test]
async fn a_dropped_stream_waits_for_its_plugin_and_connects_when_it_is_back() {
    let plugin = layer_block(PLUGIN, FILES, &["terminal"]);
    let mut server = BlockServer::start(64, view_with(vec![plugin.clone()], 1), |_, _| None).await;
    let host = server.spawn();
    wait_pane_live(&host, PLUGIN).await;
    server.seen(&host).await;

    server.change(&down(plugin.clone(), "unavailable"));
    pane(&host, PLUGIN, |m| m.unavailable).await;
    server.streams.send(Stream::Drop).unwrap();
    pane(&host, PLUGIN, |m| !m.connected).await;
    // Longer than the wait between ordinary attempts.
    tokio::time::sleep(Duration::from_millis(1300)).await;
    assert_eq!(tickets(&server.seen(&host).await, PLUGIN), 0);

    server.change(&plugin);
    wait_pane_live(&host, PLUGIN).await;
    assert_eq!(tickets(&server.seen(&host).await, PLUGIN), 1);
}

#[tokio::test]
async fn a_block_that_is_down_at_first_gets_a_pane_only_once_it_is_up() {
    let plugin = layer_block(PLUGIN, FILES, &["terminal"]);
    for state in ["starting", "unavailable", "a_later_state"] {
        let mut server = BlockServer::start(
            64,
            view_with(vec![down(plugin.clone(), state)], 1),
            |_, _| None,
        )
        .await;
        let host = server.spawn();
        connected(&host).await;
        theme(&host, "#ffffff");
        terminal(&host, PLUGIN, Command::Key(key_payload("x")));
        let seen = server.seen(&host).await;
        assert!(
            !seen
                .iter()
                .any(|(_, payload)| payload["block_id"] == PLUGIN),
            "{state}: {seen:?}"
        );
        assert!(host.model.lock().unwrap().terminals.is_empty(), "{state}");

        server.change(&plugin);
        wait_pane_live(&host, PLUGIN).await;
        // Once each, in either order: the theme does not wait for the stream.
        let mut seen = server
            .seen_until(|method, _| method.ends_with(".set_theme"))
            .await;
        seen.extend(server.seen(&host).await);
        assert_eq!(tickets(&seen, PLUGIN), 1, "{state}");
        assert_eq!(
            terminal_calls(&seen, PLUGIN),
            [(FILES, "set_theme")],
            "{state}"
        );
    }
}

#[tokio::test]
async fn a_plugins_clipboard_query_is_dropped_by_its_stream() {
    let mut server = BlockServer::start(
        64,
        view_with(
            vec![
                layer_block(REAL, activity::TERMINAL, &["terminal"]),
                layer_block(PLUGIN, FILES, &["terminal"]),
            ],
            1,
        ),
        |_, _| None,
    )
    .await;
    let host = server.spawn();
    for block in [REAL, PLUGIN] {
        wait_pane_live(&host, block).await;
        pane(&host, block, |m| m.frame.is_some()).await;
    }
    server
        .streams
        .send(Stream::Output(b"\x1b]52;c;?\x07seen"))
        .unwrap();
    for block in [REAL, PLUGIN] {
        pane(&host, block, |m| {
            m.frame.as_ref().is_some_and(|frame| {
                frame.cells.iter().any(|row| {
                    row.iter()
                        .map(|c| c.text.as_str())
                        .collect::<String>()
                        .contains("seen")
                })
            })
        })
        .await;
    }
    pane(&host, REAL, |m| m.clipboard_read.is_some()).await;
    pane(&host, PLUGIN, |m| m.clipboard_read.is_none()).await;
    server.seen(&host).await;
}

#[tokio::test]
async fn a_clipboard_reply_is_never_written_to_a_plugin() {
    use super::clipboard_reply_tests::{make_pane_live_owned, send_reply};
    for (block, creator, writes) in [(REAL, activity::TERMINAL, 1), (PLUGIN, FILES, 0)] {
        let mut server = BlockServer::start(
            64,
            view_with(vec![layer_block(block, creator, &["terminal"])], 1),
            |_, _| None,
        )
        .await;
        let host = server.spawn();
        wait_pane_live(&host, block).await;
        server.seen(&host).await;
        {
            let auth = make_pane_live_owned(&host, block, true);
            send_reply(&host, block, auth, "\x1b]52;c;YQ==\x07");
            let seen = server.seen(&host).await;
            let sent = terminal_calls(&seen, block)
                .iter()
                .filter(|(_, name)| *name == "write")
                .count();
            assert_eq!(sent, writes, "{creator}: {seen:?}");
            assert!(
                !seen
                    .iter()
                    .any(|(_, payload)| payload.to_string().contains("YQ=="))
                    || writes == 1,
                "{seen:?}"
            );
        }
    }
}
