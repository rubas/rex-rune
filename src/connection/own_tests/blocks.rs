//! Blocks of creators other than Rex's terminal beside ordinary terminals: what the host asks
//! them, what it takes from them, and that no layout or report of theirs breaks a session.
use super::*;
use blocks::{FILE_BROWSER, FILE_VIEWER, folder, kinds::Kind, method_of, start_in};
use std::sync::Mutex;

/// The next message, whatever it is.
async fn read(ws: &mut WebSocketStream<TcpStream>) -> Value {
    serde_json::from_str(ws.next().await.unwrap().unwrap().to_text().unwrap()).unwrap()
}

/// Every connection from API 47 on reads the kinds of block at its own time. Tests of anything
/// else let [`recv`] answer that read with none.
pub(in crate::connection) async fn answered_kinds(
    ws: &mut WebSocketStream<TcpStream>,
    message: &Value,
) -> bool {
    let asked = message["method"] == "block_creator.list";
    if asked {
        reply(ws, message, 1, json!({"creators":[]})).await;
    }
    asked
}

const NOTES: &str = "demo.notes";
const FILES: &str = "com.superlogical.fs";

fn block(id: &str, creator: &str, ui: Value) -> Value {
    json!({"block_id":id,"creator_name":creator,"flavor":format!("{creator}.list"),"ui":ui})
}

fn parsed(block: Value) -> session::LayerBlock {
    serde_json::from_value(block).unwrap()
}

#[test]
fn a_block_draws_a_terminal_when_its_server_says_so() {
    let draws = |creator, ui| blocks::draws_terminal(&parsed(block("b", creator, ui)));
    assert!(draws(NOTES, json!(["terminal"])));
    assert!(draws(NOTES, json!(["canvas", "terminal"])));
    assert!(!draws(NOTES, json!(["canvas"])));
    assert!(!draws(NOTES, json!([])));
    // Before API 47 no block says what it draws.
    assert!(draws(activity::TERMINAL, json!([])));
    assert!(!draws(activity::TERMINAL, json!(["canvas"])));
}

#[test]
fn a_method_is_called_by_its_blocks_own_creator() {
    let resize = blocks::RESIZE;
    assert_eq!(method_of(Some(NOTES), resize), "demo.notes.resize");
    assert_eq!(method_of(Some(activity::TERMINAL), resize), resize);
    assert_eq!(method_of(None, resize), resize);
}

#[test]
fn a_new_pane_starts_in_a_folder_under_its_flavors_own_option() {
    let options = |flavor: &str| {
        let mut layout = json!({"block":{"flavor":flavor}});
        start_in(&mut layout, "/srv/app");
        layout["block"]["options"].take()
    };
    assert_eq!(options(FILE_BROWSER), json!({"working_dir":"/srv/app"}));
    assert_eq!(options(FILE_VIEWER), json!({"path":"/srv/app"}));
    let shell = options("com.superlogical.terminal.shell");
    assert_eq!(shell, json!({"cwd":"/srv/app"}));
    // A plugin may refuse an option it doesn't know.
    assert_eq!(options("demo.notes.list"), Value::Null);
}

#[test]
fn closing_a_tool_ends_no_program() {
    use crate::connection::quiet_close::{Closing, quiet};
    let mut model = HostModel {
        connected: true,
        ..HostModel::default()
    };
    model.protocol.api_revision = Some(64);
    model.attached.insert(SESSION.into());
    let view = json!({"session_id":SESSION,"revision":1,"windows":[{"window_id":"w",
        "layers":[{"kind":"tiled","blocks":[
            {"block_id":"notes","creator_name":"demo.notes","ui":["terminal"]},
            {"block_id":"shell","creator_name":"com.superlogical.terminal","ui":["terminal"]}]}]}]});
    model
        .views
        .insert(SESSION.into(), serde_json::from_value(view).unwrap());
    let close = |blocks: &[&str]| {
        let blocks: Vec<_> = blocks.iter().map(|b| b.to_string()).collect();
        quiet(
            &model,
            Closing::Panes {
                session: SESSION,
                blocks: &blocks,
            },
        )
    };
    assert!(close(&["notes"]));
    assert!(!close(&["notes", "shell"]), "we know nothing of the shell");
}

#[test]
fn a_folder_is_the_path_of_its_url_on_any_host() {
    let path = folder("file://build-host/srv/my%20app");
    assert_eq!(path.as_deref(), Some("/srv/my app"));
    assert_eq!(folder("https://build-host/srv"), None);
    assert_eq!(folder("/srv"), None);
}

type Asked = Arc<Mutex<Vec<(String, Value)>>>;

/// A server of API `revision` that shows `blocks` in one tab, answers each request with
/// `answer` or nothing set, sends what `events` hands it, and keeps what it was asked.
async fn serving(
    revision: u32,
    blocks: Vec<Value>,
    answer: impl Fn(&str, usize) -> Option<Value> + Send + 'static,
) -> (
    HostConnection,
    Asked,
    tokio::sync::mpsc::UnboundedSender<Value>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let asked = Asked::default();
    let (events, mut to_send) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let log = asked.clone();
    tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, revision).await;
        let request = read(&mut ws).await;
        let mut boot = boot_with(&[]);
        let view = json!({"session_id":SESSION,"revision":1,"windows":[{"window_id":"tab",
            "layers":[{"kind":"tiled","blocks":blocks}]}]});
        boot["selected_session"]["view"] = view.clone();
        reply(&mut ws, &request, 1, boot).await;
        loop {
            tokio::select! {
                Some(event) = to_send.recv() => send(&mut ws, event).await,
                message = ws.next() => {
                    let Some(Ok(Message::Text(text))) = message else { break };
                    let request: Value = serde_json::from_str(&text).unwrap();
                    let method = request["method"].as_str().unwrap_or_default().to_owned();
                    let before = {
                        let mut log = log.lock().unwrap();
                        log.push((method.clone(), request["payload"].clone()));
                        log.iter().filter(|(m, _)| *m == method).count() - 1
                    };
                    let known = (method == "session.view").then(|| view.clone());
                    let answer = answer(&method, before).or(known);
                    reply(&mut ws, &request, 2, answer.unwrap_or(json!({}))).await;
                }
            }
        }
    });
    let host = HostConnection::spawn(endpoint, None, None, None, true, None);
    connected(&host).await;
    (host, asked, events)
}

fn offered(title: &str, more: Value) -> Value {
    let mut flavor = json!({"name":"list","flavor":"demo.notes.list","title":title,
        "description":"A list.","ui":["terminal"]});
    flavor
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    let creator = |name: &str, flavors: Value| {
        json!({"name":name,"title":name,"description":"",
        "flavors":flavors,"api":{}})
    };
    let shell = json!([{"name":"shell","flavor":"com.superlogical.terminal.shell",
        "title":"Shell","description":"","ui":["terminal"]}]);
    json!({"creators":[creator(activity::TERMINAL, shell), creator(NOTES, json!([flavor]))]})
}

fn kinds_changed() -> Value {
    json!({"type":"event","seq":3,"payload":{"type":"block_creators_changed",
        "payload":{"generation":2}}})
}

#[tokio::test]
async fn the_kinds_of_block_are_read_once_and_again_when_they_change() {
    let answers = |method: &str, before: usize| {
        let more = [json!({}), json!({"options_schema":{"required":["path"]}})];
        let titles = ["Notes", "Lists"];
        (method == "block_creator.list").then(|| offered(titles[before], more[before].clone()))
    };
    let (host, _, events) = serving(57, vec![], answers).await;
    let kind = |m: &HostModel| m.kinds.get(1).cloned();
    until(&host, |m| kind(m).is_some()).await;
    {
        let m = host.model.lock().unwrap();
        assert!(!m.kinds[0].opens, "a shell has rows of its own");
        let notes = Kind {
            flavor: "demo.notes.list".into(),
            title: "Notes".into(),
            description: "A list.".into(),
            opens: true,
        };
        assert_eq!(kind(&m), Some(notes));
    }
    events.send(kinds_changed()).unwrap();
    until(&host, |m| kind(m).is_some_and(|k| k.title == "Lists")).await;
    let asks = kind(&host.model.lock().unwrap()).unwrap();
    assert!(!asks.opens, "it can't be opened without an option");
}

#[tokio::test]
async fn an_older_server_is_not_asked_for_kinds_and_its_other_blocks_are_left_alone() {
    let blocks = vec![
        json!({"block_id":"shell","creator_name":activity::TERMINAL}),
        json!({"block_id":"files","creator_name":FILES}),
    ];
    let (host, asked, events) = serving(41, blocks, |_, _| None).await;
    until(&host, |m| {
        m.status_read.contains("shell") && !m.names_reading
    })
    .await;
    // What a newer server offered at this endpoint before.
    let kinds = vec![Kind {
        flavor: "demo.notes.list".into(),
        title: "Notes".into(),
        description: String::new(),
        opens: true,
    }];
    host.model.lock().unwrap().kinds = kinds;
    events.send(kinds_changed()).unwrap();
    until(&host, |m| m.kinds.is_empty()).await;
    let asked = asked.lock().unwrap();
    assert!(asked.iter().all(|(m, _)| m != "block_creator.list"));
    let of_files = asked.iter().filter(|(_, p)| p["block_id"] == "files");
    assert_eq!(of_files.count(), 0);
    assert!(!host.model.lock().unwrap().terminals.contains_key("files"));
}

/// The tab of [`serving`] after a change.
fn relaid(blocks: Vec<Value>) -> Value {
    json!({"client_id":"client:test","view":{"session_id":SESSION,"revision":2,
        "windows":[{"window_id":"tab","layers":[{"kind":"tiled","blocks":blocks}]}]}})
}

fn view_changed() -> Value {
    event(
        3,
        json!({"type":"session_view_changed","payload":{"revision":2}}),
    )
}

#[tokio::test]
async fn a_plugin_that_is_down_is_asked_for_its_title_once_it_is_back() {
    let notes = || block("notes", NOTES, json!(["terminal"]));
    let mut down = notes();
    down["availability"] = json!({"state":"unavailable","reason":"plugin_failed"});
    let answers = move |method: &str, _: usize| match method {
        "demo.notes.title" => Some(json!({"title":"Groceries"})),
        "session.attach" => Some(relaid(vec![notes()])),
        _ => None,
    };
    let (host, asked, events) = serving(57, vec![down], answers).await;
    events.send(view_changed()).unwrap();
    until(&host, |m| m.title("notes") == Some("Groceries")).await;
    let asked = asked.lock().unwrap();
    let nth = |method: &str| asked.iter().position(|a| a.0 == method);
    assert!(nth("session.attach") < nth("demo.notes.title"));
}

#[tokio::test]
async fn a_block_that_stops_drawing_a_terminal_loses_its_stream() {
    let notes = |ui| block("notes", NOTES, ui);
    let answers = move |method: &str, _: usize| {
        (method == "session.attach").then(|| relaid(vec![notes(json!(["canvas"]))]))
    };
    let blocks = vec![notes(json!(["terminal"]))];
    let (host, _, events) = serving(57, blocks, answers).await;
    until(&host, |m| m.terminals.contains_key("notes")).await;
    events.send(view_changed()).unwrap();
    until(&host, |m| m.terminals.is_empty()).await;
}

#[tokio::test]
async fn a_pane_opened_from_a_file_browser_starts_in_the_folder_it_shows() {
    let blocks = vec![block("files", FILES, json!(["terminal"]))];
    let answers = |method: &str, _: usize| {
        let pwd = json!({"pwd":"file://build-host/srv/app"});
        (method == "com.superlogical.fs.pwd").then_some(pwd)
    };
    let (host, asked, _events) = serving(57, blocks, answers).await;
    let payload = json!({"session_id":SESSION,"anchor_id":"files","direction":"horizontal",
        "side":"after","layout":crate::layout::shell_layout(Some("zsh"), None)});
    let command = HostCommand::NewTerminal {
        method: "session.new_split".into(),
        payload,
        cwd_from: "files".into(),
    };
    host.commands.send(command).unwrap();
    let split = || {
        let asked = asked.lock().unwrap();
        asked
            .iter()
            .find(|(m, _)| m == "session.new_split")
            .cloned()
    };
    until(&host, |_| split().is_some()).await;
    let options = split().unwrap().1["layout"]["block"]["options"].take();
    assert_eq!(options, json!({"shell":"zsh","cwd":"/srv/app"}));
}

/// A fixed-seed xorshift, so a run repeats.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// The blocks that come and go: a terminal, two that draw one, one that draws nothing and one
/// that draws what no client knows yet.
const MADE: [(&str, &[&str]); 5] = [
    (activity::TERMINAL, &["terminal"]),
    (NOTES, &["terminal"]),
    (FILES, &["terminal"]),
    (FILES, &[]),
    ("demo.later", &["canvas"]),
];

fn made(id: &str) -> (&'static str, &'static [&'static str]) {
    MADE[id.split('-').nth(1).map_or(0, |i| i.parse().unwrap())]
}

fn event(seq: u64, event: Value) -> Value {
    json!({"type":"event","seq":seq,"payload":{"type":"session_event",
        "payload":{"session_id":SESSION,"event":event}}})
}

/// The server's side of one run: blocks appear, change, report and go in `rng`'s order, with
/// their events before or after the layout that has them. Ends with `front` working.
struct Churn {
    rng: Rng,
    blocks: Vec<Value>,
    revision: u64,
    seq: u64,
    made: usize,
}

impl Churn {
    fn view(&self) -> Value {
        json!({"session_id":SESSION,"revision":self.revision,"active_window_id":"tab",
            "windows":[{"window_id":"tab","focused_block_id":"front",
            "layers":[{"kind":"tiled","blocks":self.blocks}]}]})
    }

    fn report(&mut self, id: &str, name: &str, payload: Value) -> Value {
        self.seq += 1;
        let payload =
            json!({"block_id":id,"creator_name":made(id).0,"name":name,"payload":payload});
        event(self.seq, json!({"type":"block_event","payload":payload}))
    }

    fn relaid(&mut self) -> Value {
        self.revision += 1;
        self.seq += 1;
        let payload = json!({"revision":self.revision});
        event(
            self.seq,
            json!({"type":"session_view_changed","payload":payload}),
        )
    }

    /// What a program that waits, works and rings would say.
    fn loud(&mut self, id: &str) -> [Value; 3] {
        let blocked = json!({"id":"","record":{"state":"blocked","kind":"question"}});
        [
            self.report(id, "program_status_changed", blocked),
            self.report(id, "progress_report", json!({"state":"indeterminate"})),
            self.report(id, "bell", json!({})),
        ]
    }

    fn step(&mut self) -> Vec<Value> {
        let any = self.rng.below(self.blocks.len());
        let id = self.blocks[any]["block_id"].as_str().unwrap().to_owned();
        let foreign = made(&id).0 != activity::TERMINAL;
        match self.rng.below(4) {
            0 | 1 => {
                let kind = self.rng.below(MADE.len());
                self.made += 1;
                let id = format!("b{}-{kind}", self.made);
                self.blocks
                    .push(block(&id, MADE[kind].0, json!(MADE[kind].1)));
                let mut sent = Vec::new();
                if MADE[kind].0 != activity::TERMINAL && self.rng.below(2) == 0 {
                    sent.extend(self.loud(&id));
                }
                sent.push(self.relaid());
                sent
            }
            2 if id != "front" => {
                self.blocks.remove(any);
                self.seq += 1;
                let closed = json!({"type":"block_closed","payload":{"block_id":id}});
                let mut sent = vec![event(self.seq, closed), self.relaid()];
                if foreign {
                    sent.extend(self.loud(&id));
                }
                sent
            }
            _ if foreign => {
                let down = json!({"state":"unavailable","reason":"plugin_failed"});
                let was = self.blocks[any]["availability"].is_null();
                self.blocks[any]["availability"] = if was { down } else { Value::Null };
                let mut sent = vec![self.relaid()];
                sent.extend(self.loud(&id));
                sent
            }
            _ => vec![self.relaid()],
        }
    }
}

async fn churned(seed: u64) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (done, mut ended) = tokio::sync::mpsc::unbounded_channel();
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 57).await;
        let request = read(&mut ws).await;
        let mut churn = Churn {
            rng: Rng(0x9e37_79b9_7f4a_7c15 ^ (seed + 1)),
            blocks: vec![block("front", activity::TERMINAL, json!(["terminal"]))],
            revision: 1,
            seq: 1,
            made: 0,
        };
        let mut boot = boot_with(&[]);
        boot["selected_session"]["view"] = churn.view();
        reply(&mut ws, &request, 1, boot).await;
        let mut steps = 25;
        loop {
            let wait = Duration::from_millis(churn.rng.below(4) as u64);
            tokio::select! {
                message = ws.next() => {
                    let Some(Ok(Message::Text(text))) = message else { break };
                    let request: Value = serde_json::from_str(&text).unwrap();
                    let method = request["method"].as_str().unwrap_or_default();
                    if let Some(id) = request["payload"]["block_id"].as_str() {
                        let (creator, ui) = made(id);
                        assert!(ui.contains(&"terminal"), "{seed}: {method} asked of {id}");
                        let own = method.strip_prefix(creator).and_then(|m| m.strip_prefix('.'));
                        let allowed = match own {
                            None => method == "data.connect",
                            Some(own) if creator != activity::TERMINAL => {
                                ["title", "resize", "set_theme"].contains(&own)
                            }
                            Some(_) => true,
                        };
                        assert!(allowed, "{seed}: {method} asked of {id}");
                    }
                    let answer = match method {
                        "session.view" => churn.view(),
                        "session.attach" => json!({"client_id":"client:test","view":churn.view()}),
                        _ => json!({}),
                    };
                    reply(&mut ws, &request, churn.seq, answer).await;
                }
                _ = tokio::time::sleep(wait), if steps > 0 => {
                    steps -= 1;
                    let mut sent = churn.step();
                    if steps == 0 {
                        let working = json!({"id":"","record":{"state":"working"}});
                        sent.push(churn.report("front", "program_status_changed", working));
                        done.send(churn.blocks.clone()).unwrap();
                    }
                    for event in sent {
                        send(&mut ws, event).await;
                    }
                }
            }
        }
    });
    let theme = SetTheme::new().background("#001528");
    let host = HostConnection::spawn(endpoint, None, None, None, true, Some(theme));
    let Some(left) = ended.recv().await else {
        return server.await.unwrap();
    };
    let ids = |keep: &dyn Fn(&str) -> bool| -> HashSet<String> {
        let ids = left.iter().filter_map(|b| b["block_id"].as_str());
        ids.filter(|id| keep(id)).map(str::to_owned).collect()
    };
    // One that is down at the end has a stream only if it opened before.
    let up = |id: &str| {
        let mut blocks = left.iter();
        blocks.any(|b| b["block_id"] == id && b["availability"].is_null())
    };
    let all = ids(&|_| true);
    let drawn = ids(&|id| made(id).1.contains(&"terminal") && up(id));
    let state = |m: &HostModel| {
        let shown = m.views.get(SESSION).map(|v| {
            let blocks = blocks::all(v).filter_map(|b| b.block_id.clone());
            blocks.collect::<HashSet<_>>()
        });
        let panes = m.terminals.keys().filter(|id| up(id));
        let panes: HashSet<_> = panes.cloned().collect();
        (m.activity.contains_key("front"), shown, panes)
    };
    let end = (true, Some(all), drawn);
    let settled = tokio::time::timeout(Duration::from_secs(5), until(&host, |m| state(m) == end));
    if settled.await.is_err() {
        if server.is_finished() {
            server.await.unwrap();
        }
        let now = state(&host.model.lock().unwrap());
        panic!("{seed}: ended as {now:?}, not {end:?}");
    }
    {
        let m = host.model.lock().unwrap();
        assert!(m.connected && m.notice.is_none(), "{seed}: {:?}", m.notice);
        let quiet = |id: &String| made(id).0 == activity::TERMINAL;
        assert!(m.activity.keys().all(quiet), "{seed}");
        assert!(m.progress.keys().all(quiet), "{seed}");
        assert!(m.bells.iter().all(|(_, id)| quiet(id)), "{seed}");
    }
    drop(host);
    server.await.unwrap();
}

#[tokio::test]
async fn blocks_that_appear_change_and_go_in_any_order_leave_the_terminals_working() {
    for seed in 0..8 {
        churned(seed).await;
    }
}
