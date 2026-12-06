//! A detached reply is handed to the host loop while the socket is read, so a live report
//! right behind it on the wire can be handled first. Over random orders of server changes,
//! background reads, replies and live reports across several sessions, the client never goes
//! back to a value older than one it was told live, and once everything has arrived it holds
//! what the server holds.
use super::*;
use futures_util::FutureExt;
use status_sweep::Kind;
use std::collections::BTreeMap;

/// A fixed-seed xorshift, so the property runs the same way every time.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const SESSIONS: [&str; 3] = ["session:one", "session:two", "session:three"];
const RECORDS: [&str; 2] = ["", "agent"];
const STATES: [&str; 4] = ["working", "blocked", "error", "done"];
const RUNS: u64 = 300;
const STEPS: usize = 160;

fn blocks(session: &str) -> [String; 2] {
    [0, 1].map(|i| format!("{session}/{i}"))
}

fn session_of(block: &str) -> &str {
    block.rsplit_once('/').expect("a pane of a session").0
}

/// Every change takes the next version, and the value carries it: `t7`, `p7`, `a7`.
fn title(version: u64) -> Value {
    json!({"title":format!("t{version}"),"owner":{"pid":7}})
}
fn process(version: u64) -> Value {
    json!({"foreground":{"pid":7,"name":format!("p{version}")},"child":{"pid":1,"name":"zsh"}})
}
fn record(version: u64) -> Value {
    json!({"state":STATES[version as usize % STATES.len()],"app":format!("a{version}")})
}
fn version(value: &str) -> u64 {
    value[1..].parse().expect("a versioned value")
}

/// What a live report told: a value and its version, by pane and by what it names
/// (`title`, `process` or a status record's id); `false` for a record removed.
type Told = (String, String, u64, bool);

enum Frame {
    Event(rexrs::Event, Told),
    /// A read's id, its reply's seq and what it holds.
    Reply(u64, u64, Value),
}

/// The server's side: what each pane holds, the reads it has not answered, and the
/// frames on the wire in the order it sent them.
#[derive(Default)]
struct Server {
    panes: BTreeMap<String, (u64, u64, BTreeMap<String, u64>)>,
    version: u64,
    seq: u64,
    /// Each status record removal: its pane, id and version.
    removals: Vec<(String, String, u64)>,
    asked: Vec<(u64, String, Kind)>,
    wire: VecDeque<Frame>,
}

impl Server {
    fn new() -> Self {
        let mut server = Self::default();
        for block in SESSIONS.iter().flat_map(|s| blocks(s)) {
            // What was there before this client connected: only a read tells it.
            server.version += 1;
            let status = BTreeMap::from([(String::new(), server.version)]);
            server
                .panes
                .insert(block, (server.version, server.version, status));
        }
        server
    }

    fn change(&mut self, rng: &mut Rng) {
        let block = self
            .panes
            .keys()
            .nth(rng.below(self.panes.len()))
            .unwrap()
            .clone();
        self.version += 1;
        self.seq += 1;
        let v = self.version;
        let pane = self.panes.get_mut(&block).unwrap();
        let id = RECORDS[rng.below(RECORDS.len())];
        let (name, body, told) = match rng.below(4) {
            0 => {
                pane.0 = v;
                ("title_changed", title(v), ("title", true))
            }
            1 => {
                pane.1 = v;
                ("process_changed", process(v), ("process", true))
            }
            2 if pane.2.remove(id).is_some() => {
                self.removals.push((block.clone(), id.to_owned(), v));
                ("program_status_removed", json!({"ids":[id]}), (id, false))
            }
            _ => {
                pane.2.insert(id.into(), v);
                (
                    "program_status_changed",
                    json!({"id":id,"record":record(v)}),
                    (id, true),
                )
            }
        };
        let event = rexrs::Event {
            name: "block_event".into(),
            seq: self.seq,
            session_id: Some(session_of(&block).into()),
            payload: json!({"block_id":block,"creator_name":activity::TERMINAL,
                "name":name,"payload":body}),
        };
        let told = (block, told.0.to_owned(), v, told.1);
        self.wire.push_back(Frame::Event(event, told));
    }

    /// Answer a read with what the pane holds now: it starts and answers at once, after
    /// the last event sent.
    fn answer(&mut self, index: usize) {
        let (id, block, kind) = self.asked.remove(index);
        let (t, p, status) = &self.panes[&block];
        let payload = match kind {
            Kind::Title => title(*t),
            Kind::Process => process(*p),
            Kind::Status => json!({"records":status.iter().map(|(id, v)| {
                let mut r = record(*v);
                r["id"] = json!(id);
                r
            }).collect::<Vec<_>>()}),
        };
        self.wire.push_back(Frame::Reply(id, self.seq, payload));
    }
}

/// The host worker's side, with the state its loop keeps, and the newest live report of
/// each value it has handled.
struct Host {
    shared: Shared,
    state: ControlState,
    sweep: status_sweep::Reader,
    events: VecDeque<(rexrs::Event, Told)>,
    replies: HashMap<u64, tokio::sync::oneshot::Sender<String>>,
    reading: HashSet<(String, Kind)>,
    told: HashMap<(String, String), (u64, bool)>,
    next_id: u64,
}

impl Host {
    fn new() -> Self {
        let model = HostModel {
            sessions: SESSIONS
                .iter()
                .map(|id| session::Session {
                    session_id: (*id).into(),
                    label: (*id).into(),
                })
                .collect(),
            views: SESSIONS
                .iter()
                .map(|id| {
                    let blocks = blocks(id).map(|b| json!({"block_id":b,"creator_name":activity::TERMINAL}));
                    let view = json!({"session_id":id,"revision":1,"windows":[{"window_id":format!("{id}/tab"),
                        "layers":[{"kind":"tiled","blocks":blocks}]}]});
                    ((*id).to_owned(), serde_json::from_value(view).unwrap())
                })
                .collect(),
            ..Default::default()
        };
        Self {
            shared: Shared {
                wake: title_wake::HostWake::new(flume::unbounded().0),
                model: Arc::new(Mutex::new(model)),
            },
            state: ControlState::default(),
            sweep: status_sweep::Reader::default(),
            events: VecDeque::new(),
            replies: HashMap::new(),
            reading: HashSet::new(),
            told: HashMap::new(),
            next_id: 0,
        }
    }

    /// Send a read the way the host loop's paced arm does.
    fn read(&mut self, server: &mut Server, block: String, kind: Kind) {
        if !self.reading.insert((block.clone(), kind)) {
            return;
        }
        self.next_id += 1;
        let (sender, receiver) = tokio::sync::oneshot::channel();
        self.replies.insert(self.next_id, sender);
        server.asked.push((self.next_id, block.clone(), kind));
        self.state.ask(kind, &block);
        let session = session_of(&block).to_owned();
        self.sweep.track(session, block, kind, receiver);
    }

    /// The transport reads the next frame: a reply goes to its read, an event to the loop.
    fn receive(&mut self, server: &mut Server) {
        match server.wire.pop_front() {
            Some(Frame::Event(event, told)) => self.events.push_back((event, told)),
            Some(Frame::Reply(id, seq, payload)) => {
                let text =
                    json!({"type":"response","id":id,"seq":seq,"payload":payload}).to_string();
                self.replies.remove(&id).unwrap().send(text).unwrap();
            }
            None => {}
        }
    }

    async fn event(&mut self, control: &mut Client) {
        let Some((event, (block, what, version, present))) = self.events.pop_front() else {
            return;
        };
        handle_event(
            event,
            control,
            &self.shared,
            &mut HashMap::new(),
            &mut self.state,
            &mut self.sweep,
            None,
            &mut Default::default(),
            &mut Default::default(),
        )
        .await
        .unwrap();
        self.told.insert((block, what), (version, present));
    }

    /// The host loop's `sweep.finished()` arm, when a reply is there to take.
    fn reply(&mut self) -> bool {
        // Outside tokio's cooperative budget, which this loop never yields to refill.
        let Some(answer) = tokio::task::unconstrained(self.sweep.finished()).now_or_never() else {
            return false;
        };
        let status_sweep::Answer {
            session,
            block,
            kind,
            reply,
        } = answer;
        self.reading.remove(&(block.clone(), kind));
        status_sweep::record(&self.shared, &mut self.state, &session, &block, kind, reply);
        true
    }

    /// The version the client holds of a value, if it holds one.
    fn held(&self, block: &str, what: &str) -> Option<u64> {
        let m = self.shared.model.lock().unwrap();
        match what {
            "title" => m.titles.get(block).map(|(text, _)| version(text)),
            "process" => m.programs.get(block).map(|name| version(name)),
            id => m
                .activity
                .get(block)
                .and_then(|records| records.get(id))
                .map(|r| version(r.app.as_deref().unwrap())),
        }
    }

    /// Nothing the client holds is older than what a live report told it.
    fn check_never_older(&self, server: &Server, run: u64, step: usize) {
        for ((block, what), (told, present)) in &self.told {
            let held = self.held(block, what);
            let fine = match held {
                Some(held) if *present => held >= *told,
                // Set again since the removal: a read may bring that before its event.
                Some(held) => held > *told,
                // Removed since: a read may bring that before its event too.
                None => {
                    !present
                        || server
                            .removals
                            .iter()
                            .any(|(b, id, v)| b == block && id == what && v > told)
                }
            };
            assert!(
                fine,
                "run {run} step {step}: {block} {what:?} holds {held:?} after a live report of \
                 version {told} ({})",
                if *present { "set" } else { "removed" }
            );
        }
    }

    /// Once every read has answered and every frame arrived, the client holds what the
    /// server holds, for every pane of every session.
    fn check_same(&self, server: &Server, run: u64, step: usize) {
        for (block, (t, p, status)) in &server.panes {
            assert_eq!(
                self.held(block, "title"),
                Some(*t),
                "run {run} step {step}: {block}"
            );
            assert_eq!(
                self.held(block, "process"),
                Some(*p),
                "run {run} step {step}: {block}"
            );
            let held: BTreeMap<String, u64> = RECORDS
                .iter()
                .filter_map(|id| Some(((*id).to_owned(), self.held(block, id)?)))
                .collect();
            assert_eq!(&held, status, "run {run} step {step}: {block} status");
        }
    }
}

/// Read every value not read yet, as the pass does, then let everything arrive, in any
/// order the host loop could take it.
async fn settle(host: &mut Host, server: &mut Server, control: &mut Client, rng: &mut Rng) {
    let panes: Vec<_> = server.panes.keys().cloned().collect();
    for block in panes {
        for kind in Kind::ALL {
            if !host.state.asked(kind, &block) {
                host.read(server, block.clone(), kind);
            }
        }
    }
    while !server.asked.is_empty() {
        server.answer(rng.below(server.asked.len()));
    }
    for _ in 0..10_000 {
        if server.wire.is_empty() && host.events.is_empty() && host.sweep.in_flight() == 0 {
            return;
        }
        match rng.below(3) {
            0 => host.receive(server),
            1 => host.event(control).await,
            _ => {
                host.reply();
            }
        }
    }
    panic!(
        "delivery did not end: wire {} events {} reads {} reading {:?} replies {:?}",
        server.wire.len(),
        host.events.len(),
        host.sweep.in_flight(),
        host.reading,
        host.replies.keys().collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn background_reads_and_live_reports_in_any_order_never_go_back_and_end_equal() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (client, _socket) = tokio::join!(transport::control(&endpoint, None), async {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 31).await;
        ws
    });
    let mut control = client.unwrap();
    let mut rng = Rng(0x5eed_0de2_c0de_f00d);
    let (mut overtaken, mut settled) = (0, 0);
    for run in 0..RUNS {
        let mut server = Server::new();
        let mut host = Host::new();
        for step in 0..STEPS {
            match rng.below(6) {
                0 => server.change(&mut rng),
                1 => {
                    let block = server
                        .panes
                        .keys()
                        .nth(rng.below(server.panes.len()))
                        .unwrap()
                        .clone();
                    host.read(&mut server, block, Kind::ALL[rng.below(3)]);
                }
                2 if !server.asked.is_empty() => server.answer(rng.below(server.asked.len())),
                3 => host.receive(&mut server),
                4 => host.event(&mut control).await,
                _ => {
                    let behind = host.events.len();
                    if host.reply() && behind > 0 {
                        overtaken += 1;
                    }
                }
            }
            host.check_never_older(&server, run, step);
            if rng.below(25) == 0 {
                settle(&mut host, &mut server, &mut control, &mut rng).await;
                host.check_same(&server, run, step);
                settled += 1;
            }
        }
        settle(&mut host, &mut server, &mut control, &mut rng).await;
        host.check_same(&server, run, STEPS);
    }
    // The orders that matter came up: replies taken with live reports still waiting behind.
    assert!(overtaken > RUNS as usize, "{overtaken}");
    assert!(settled > RUNS as usize, "{settled}");
}
