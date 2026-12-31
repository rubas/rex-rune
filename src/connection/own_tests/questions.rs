//! What a pane's records ask, and how an answer and a picture travel, against a mock Rex.
use super::super::reply;
use super::*;
use crate::connection::questions::{
    Answer, MAX_PICTURE, Picture, Question, Refused, Request, Sent, question,
};
use tokio::net::TcpStream;
use tokio_tungstenite::WebSocketStream;

const BLOCK: &str = "block:1";
/// The process of the agent in the pane.
const AGENT: u64 = 7;
const WAIT: Duration = Duration::from_secs(5);

fn asked(why: &str, choices: &[(&str, &str)]) -> Value {
    let mut records = vec![
        json!({"id":"mark","state":"blocked","kind":"question","msg":"Which one?","updated_at":"1"}),
        json!({"id":"mark/why","state":"idle","msg":why}),
        json!({"state":"done","app":"claude-code"}),
    ];
    records.extend(choices.iter().enumerate().map(|(i, (label, picture))| {
        json!({"id":format!("mark/{}", i + 1),"state":"idle","title":label,"msg":picture})
    }));
    for record in &mut records {
        record["owner"] = json!({"pid":AGENT,"name":"claude"});
    }
    Value::Array(records)
}

/// `program` runs in front of the pane, with these records.
fn runs(model: &mut HostModel, program: &str, pid: u64, records: &Value) {
    model.programs.insert(BLOCK.into(), program.into());
    model.foreground.insert(BLOCK.into(), vec![pid, 1]);
    let read = activity::parse_status(&json!({"records":records}));
    model
        .activity
        .insert(BLOCK.into(), read.into_iter().collect());
}

fn read(records: &Value) -> Option<Question> {
    let mut model = HostModel::default();
    runs(&mut model, "claude", AGENT, records);
    question(&model, BLOCK)
}

#[test]
fn a_question_brings_its_reason_and_its_choices_with_their_pictures() {
    let q = read(&asked(
        "Both work.",
        &[("Left", "/tmp/left.png"), ("Right", "")],
    ))
    .unwrap();
    assert_eq!((&*q.record, &*q.text), ("mark", "Which one?"));
    assert_eq!(q.why.as_deref(), Some("Both work."));
    let choices: Vec<_> = q
        .choices
        .iter()
        .map(|c| (&*c.label, c.picture.as_deref()))
        .collect();
    assert_eq!(choices, [("Left", Some("/tmp/left.png")), ("Right", None)]);
}

#[test]
fn only_a_question_that_waits_alone_under_an_id_of_its_own_is_one() {
    let with = |change: &dyn Fn(&mut Vec<Value>)| {
        let mut records = asked("", &[]);
        change(records.as_array_mut().unwrap());
        read(&records)
    };
    assert!(with(&|_| {}).is_some());
    assert!(with(&|r| r[0]["kind"] = json!("permission")).is_none());
    assert!(with(&|r| r[0]["state"] = json!("done")).is_none());
    assert!(
        with(&|r| r[0]["id"] = json!("")).is_none(),
        "a program's own dialog"
    );
    // The program waits on a dialog too, which would take the typed text.
    let dialog = json!({"state":"blocked","kind":"permission"});
    assert!(with(&|r| r[2] = dialog.clone()).is_none());
    assert!(
        with(&|r| r[0]["msg"] = json!(" \u{200b}\n")).is_none(),
        "no words"
    );
}

#[test]
fn only_the_agent_in_front_of_the_pane_asks() {
    let records = asked("", &[("Left", ""), ("Right", "")]);
    let mut named = records.clone();
    named[2]["app"] = json!("antigravity");
    let mut model = HostModel::default();
    let mut asks = |program: &str, pid: u64, records: &Value| {
        runs(&mut model, program, pid, records);
        question(&model, BLOCK)
    };
    for agent in ["claude", "codex", "agy"] {
        assert!(asks(agent, AGENT, &records).is_some(), "{agent}");
    }
    // A shell would run the answer, also the one behind `ssh`.
    for program in ["bash", "zsh", "ssh", "python3"] {
        for records in [&records, &named] {
            assert!(asks(program, AGENT, records).is_none(), "{program}");
        }
    }
    let later = AGENT + 1;
    assert!(
        asks("claude", later, &records).is_none(),
        "a shell printed it before the agent started"
    );
    let mut mixed = records.clone();
    mixed[4]["owner"]["pid"] = json!(later);
    let labels = asks("claude", AGENT, &mixed).unwrap().choices;
    assert_eq!(labels.len(), 1, "a choice of the agent's own: {labels:?}");
    let mut unknown = records;
    unknown[0].as_object_mut().unwrap().remove("owner");
    assert!(asks("claude", AGENT, &unknown).is_none());
}

#[test]
fn choices_end_at_the_first_one_missing_and_at_the_fourth() {
    let labels = |records: &Value| {
        let choices = read(records).unwrap().choices;
        choices.into_iter().map(|c| c.label).collect::<Vec<_>>()
    };
    let five = [("a", ""), ("b", ""), ("c", ""), ("d", ""), ("e", "")];
    let mut records = asked("", &five);
    assert_eq!(labels(&records), ["a", "b", "c", "d"]);
    records[4]["state"] = json!("working");
    assert_eq!(
        labels(&records),
        ["a"],
        "a number always means the choice it shows"
    );
}

#[test]
fn a_programs_text_is_one_plain_line_of_bounded_length() {
    let label = "go\u{1b}[31m \u{202e}left\u{200b}\t now\n";
    let q = read(&asked(&"w ".repeat(2000), &[(label, "")])).unwrap();
    assert_eq!(q.choices[0].label, "go [31m left now");
    let why = q.why.unwrap();
    assert!(why.chars().count() <= 700 && why.ends_with('…'), "{why}");
}

#[test]
fn a_picture_is_an_absolute_path_as_it_came_or_none() {
    let picture = |path: &str| {
        let q = read(&asked("", &[("a", path)])).unwrap();
        assert_eq!(q.choices[0].label, "a", "the choice stays");
        q.choices[0].picture.clone()
    };
    let spaced = "/tmp/a  picture é.png";
    assert_eq!(picture(spaced).as_deref(), Some(spaced));
    assert_eq!(picture("pictures/a.png"), None);
    assert_eq!(picture("https://example.com/a.png"), None);
    assert_eq!(picture("/tmp/a\n.png"), None);
    assert_eq!(picture(&format!("/{}", "a".repeat(1024))), None);
}

struct Rex {
    listener: TcpListener,
    host: HostConnection,
    ws: WebSocketStream<TcpStream>,
    /// Whether the pane takes a line at a time.
    lines: bool,
}

/// A connected host whose pane asks [`asked`].
async fn rex(revision: u32) -> (Rex, Question) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let host = HostConnection::spawn(endpoint, None, None, None, true, None);
    let ws = boot_on(&listener, revision).await;
    connected(&host).await;
    let records = asked("Both work.", &[("Left", ""), ("Right", "")]);
    let q = read(&records).unwrap();
    let rex = Rex {
        listener,
        host,
        ws,
        lines: false,
    };
    rex.records(&records);
    (rex, q)
}

async fn boot_on(listener: &TcpListener, revision: u32) -> WebSocketStream<TcpStream> {
    let mut ws = accept(listener, "rex.control.v1").await;
    welcome(&mut ws, revision).await;
    let request = recv(&mut ws).await;
    assert_eq!(request["method"], "session.bootstrap");
    reply(&mut ws, &request, 1, serde_json::to_value(boot()).unwrap()).await;
    ws
}

impl Rex {
    fn records(&self, records: &Value) {
        self.runs("claude", AGENT, records);
    }

    fn runs(&self, program: &str, pid: u64, records: &Value) {
        let mut model = self.host.model.lock().unwrap();
        runs(&mut model, program, pid, records);
    }

    fn answer(&self, question: &Question, text: &str) -> flume::Receiver<Sent> {
        let (reply, sent) = flume::bounded(1);
        let answer = Answer {
            session: SESSION.into(),
            block: BLOCK.into(),
            question: question.clone(),
            text: text.into(),
            reply,
        };
        let request = Request::Answer(answer);
        let command = HostCommand::Question(Box::new(request));
        self.host.commands.send(command).unwrap();
        sent
    }

    /// The next request that types, past what else a client asks after it connects.
    async fn typed(&mut self) -> Value {
        tokio::time::timeout(WAIT, async {
            loop {
                let request = recv(&mut self.ws).await;
                let kind = request["payload"]["event"]["type"].as_str();
                if request["method"] == "com.superlogical.terminal.input_mode" {
                    let mode = json!({"echo":self.lines,"canonical":self.lines,"signals":true});
                    reply(&mut self.ws, &request, 2, mode).await;
                }
                if request["method"] == "com.superlogical.terminal.input"
                    || matches!(kind, Some("paste" | "key"))
                {
                    return request;
                }
            }
        })
        .await
        .expect("nothing was typed")
    }

    async fn refuse(&mut self, request: &Value) {
        let error = json!({"code":"not_found","message":"no such pane","status":404});
        let response = json!({"type":"response","id":request["id"],"error":error});
        send(&mut self.ws, response).await;
    }
}

async fn sent(receiver: flume::Receiver<Sent>) -> Sent {
    let sent = tokio::time::timeout(WAIT, receiver.recv_async()).await;
    sent.expect("no outcome").expect("the worker is gone")
}

#[tokio::test]
async fn an_answer_is_one_write_of_a_paste_and_enter_into_the_pane_that_asked() {
    let (mut rex, q) = rex(35).await;
    let outcome = rex.answer(&q, "two\nlines");
    let request = rex.typed().await;
    assert_eq!(request["method"], "com.superlogical.terminal.input");
    assert_eq!(
        request["payload"],
        json!({"session_id":SESSION,"block_id":BLOCK,
            "args":{"parts":[{"paste":"two\nlines"},{"key":"enter"}]}})
    );
    reply(&mut rex.ws, &request, 2, json!({})).await;
    assert_eq!(sent(outcome).await, Sent::Yes);
}

#[tokio::test]
async fn an_answer_to_a_question_that_changed_types_nothing() {
    let (mut rex, old) = rex(35).await;
    let mut records = asked("Both work.", &[("Left", ""), ("Right", "")]);
    // The same words, asked again.
    records[0]["updated_at"] = json!("2");
    rex.records(&records);
    let refused = sent(rex.answer(&old, "1. Left")).await;
    assert_eq!(refused, Sent::No(Refused::Closed));
    // The first text that arrives is the answer to the new one.
    let new = read(&records).unwrap();
    let outcome = rex.answer(&new, "2. Right");
    let request = rex.typed().await;
    assert_eq!(request["payload"]["args"]["parts"][0]["paste"], "2. Right");
    rex.refuse(&request).await;
    let refused = sent(outcome).await;
    assert_eq!(refused, Sent::No(Refused::Server("no such pane".into())));
}

#[tokio::test]
async fn an_answer_goes_only_to_the_agent_that_asked() {
    let (mut rex, q) = rex(35).await;
    let records = asked("Both work.", &[("Left", ""), ("Right", "")]);
    // The agent ended and left the shell that started it, or another program came.
    for (program, pid) in [("bash", AGENT), ("bash", 1), ("claude", AGENT + 1)] {
        rex.runs(program, pid, &records);
        let refused = sent(rex.answer(&q, "1. Left")).await;
        assert_eq!(refused, Sent::No(Refused::Closed), "{program} {pid}");
    }
    rex.records(&records);
    let outcome = rex.answer(&q, "2. Right");
    let request = rex.typed().await;
    assert_eq!(request["payload"]["args"]["parts"][0]["paste"], "2. Right");
    reply(&mut rex.ws, &request, 2, json!({})).await;
    assert_eq!(sent(outcome).await, Sent::Yes);
}

#[tokio::test]
async fn an_agent_without_a_prompt_gets_no_answer() {
    let (mut rex, q) = rex(35).await;
    rex.lines = true;
    let refused = rex.answer(&q, "1. Left");
    tokio::select! {
        typed = rex.typed() => panic!("{typed}"),
        refused = sent(refused) => assert_eq!(refused, Sent::No(Refused::Closed)),
    }
}

#[tokio::test]
async fn an_answer_too_long_for_the_server_costs_nothing_and_a_shorter_one_goes_out() {
    let (mut rex, q) = rex(35).await;
    let long = rex.answer(&q, &"x".repeat(70_000));
    let outcome = rex.answer(&q, "short");
    let request = rex.typed().await;
    assert_eq!(sent(long).await, Sent::No(Refused::TooLong));
    assert_eq!(request["payload"]["args"]["parts"][0]["paste"], "short");
    reply(&mut rex.ws, &request, 2, json!({})).await;
    assert_eq!(sent(outcome).await, Sent::Yes);
}

#[tokio::test]
async fn an_answer_cut_off_on_its_way_is_never_sent_again() {
    let (mut rex, q) = rex(35).await;
    let outcome = rex.answer(&q, "1. Left");
    rex.typed().await;
    let Rex {
        listener, host, ws, ..
    } = rex;
    drop(ws);
    assert_eq!(sent(outcome).await, Sent::Unknown);
    let mut ws = boot_on(&listener, 35).await;
    let quiet = tokio::time::timeout(Duration::from_millis(400), async {
        loop {
            let request = recv(&mut ws).await;
            let method = request["method"].as_str().unwrap_or_default().to_owned();
            assert_ne!(method, "com.superlogical.terminal.input");
        }
    });
    assert!(quiet.await.is_err());
    drop(host);
}

#[tokio::test]
async fn an_older_server_takes_the_text_and_then_enter_and_a_lost_enter_is_unsure() {
    let (mut rex, q) = rex(34).await;
    let outcome = rex.answer(&q, "1. Left");
    let paste = rex.typed().await;
    assert!(paste["payload"].to_string().contains("1. Left"), "{paste}");
    reply(&mut rex.ws, &paste, 2, json!({})).await;
    let enter = rex.typed().await;
    assert!(enter["payload"].to_string().contains("enter"), "{enter}");
    rex.refuse(&enter).await;
    assert_eq!(
        sent(outcome).await,
        Sent::Unknown,
        "the text is in the pane"
    );
}

/// Asks for a file and answers its connection until it is attached.
async fn wanted(
    rex: &Rex,
    folder: Option<&str>,
    path: &str,
) -> (WebSocketStream<TcpStream>, flume::Receiver<Result<Vec<u8>>>) {
    let (reply_to, picture) = flume::bounded(1);
    let request = Request::Picture(Picture {
        session: OTHER.into(),
        block: BLOCK.into(),
        folder: folder.map(Into::into),
        path: path.into(),
        reply: reply_to,
    });
    let command = HostCommand::Question(Box::new(request));
    rex.host.commands.send(command).unwrap();
    let mut ws = accept(&rex.listener, "rex.control.v1").await;
    let hello = welcome(&mut ws, 35).await;
    assert_eq!(
        hello["client"]["kind"], "cli",
        "as `rex cp` connects: {hello}"
    );
    let attach = recv(&mut ws).await;
    assert_eq!(attach["method"], "session.attach");
    assert_eq!(attach["payload"]["session_id"], OTHER);
    let view = json!({"client_id":"client:test","view":view_of(OTHER)});
    reply(&mut ws, &attach, 1, view).await;
    (ws, picture)
}

/// Asks for a picture and answers its connection up to the server's word on the file.
async fn picture(rex: &Rex, begun: impl Fn(&Value) -> Value) -> flume::Receiver<Result<Vec<u8>>> {
    let (mut ws, picture) = wanted(rex, None, "/tmp/a.png").await;
    let begin = recv(&mut ws).await;
    assert_eq!(begin["method"], "com.superlogical.terminal.download_begin");
    let payload = begin["payload"].to_string();
    for part in [OTHER, BLOCK, "/tmp/a.png"] {
        assert!(payload.contains(part), "{payload}");
    }
    send(&mut ws, begun(&begin)).await;
    tokio::spawn(async move { while ws.next().await.is_some_and(|m| m.is_ok()) {} });
    picture
}

fn opened(request: &Value, size: u64) -> Value {
    json!({"type":"response","id":request["id"],"seq":2,"payload":{"ticket":TICKET,
        "expires_in_ms":60000,"path":"/tmp/a.png","name":"a.png","size":size,
        "modified_at":"2026-11-11T00:00:00Z"}})
}

#[tokio::test]
async fn a_picture_comes_whole_over_a_connection_of_its_own() {
    let (rex, _) = rex(35).await;
    let picture = picture(&rex, |begin| opened(begin, 7)).await;
    let steps = vec![
        Step::Data(b"pic".to_vec()),
        Step::Data(b"ture".to_vec()),
        Step::End,
        Step::Close(1000, ""),
    ];
    serve_data(&rex.listener, steps).await;
    let bytes = tokio::time::timeout(WAIT, picture.recv_async()).await;
    assert_eq!(bytes.unwrap().unwrap().unwrap(), b"picture");
    assert!(rex.host.model.lock().unwrap().downloads.is_empty());
}

#[tokio::test]
async fn a_picture_too_large_or_missing_is_never_read() {
    let (rex, _) = rex(35).await;
    let large = picture(&rex, |begin| opened(begin, MAX_PICTURE + 1)).await;
    // Its ticket is given back, and no byte asked for.
    let (_, ended) = serve_data(&rex.listener, vec![Step::Hold]).await;
    assert!(matches!(ended, Ended::ClientClose(_) | Ended::ClientGone));
    assert!(large.recv_async().await.unwrap().is_err());
    let missing = picture(&rex, |begin| {
        let error = json!({"code":"not_found","message":"no such file","status":404});
        json!({"type":"response","id":begin["id"],"error":error})
    })
    .await;
    assert!(missing.recv_async().await.unwrap().is_err());
}

/// A page names what it likes, and the server would follow a link out of its folder.
#[tokio::test]
async fn a_file_of_a_page_is_read_only_when_no_symbolic_link_leads_to_it() {
    let (rex, _) = rex(35).await;
    let folder = json!({"name": "img"});
    let link = json!({"name": "img", "symlink": true});
    let file = json!({"name": "a.png", "file": true});
    let linked = json!({"name": "a.png", "file": true, "symlink": true});
    let other = json!({"name": "a.png.txt", "file": true});
    for (parts, reads) in [
        ([Some(&folder), Some(&file)], true),
        ([Some(&folder), Some(&linked)], false),
        ([Some(&folder), Some(&other)], false),
        ([Some(&link), None], false),
    ] {
        let (mut ws, read) = wanted(&rex, Some("/srv/page/"), "/srv/page/img/a.png").await;
        let below = [("/srv/page/", "img"), ("/srv/page/img/", "a.png")];
        for ((path, prefix), entry) in below.into_iter().zip(parts) {
            let Some(entry) = entry else { continue };
            let list = recv(&mut ws).await;
            assert_eq!(list["method"], "com.superlogical.terminal.list_dir");
            let args = &list["payload"]["args"];
            assert_eq!(
                *args,
                json!({"path": path, "prefix": prefix, "files": true})
            );
            let listed = json!({"path": path, "home": "/home/me", "status": "ok",
                "entries": [entry], "truncated": false});
            reply(&mut ws, &list, 2, listed).await;
        }
        if reads {
            let begin = recv(&mut ws).await;
            assert_eq!(begin["method"], "com.superlogical.terminal.download_begin");
        } else {
            let read = tokio::time::timeout(WAIT, read.recv_async()).await;
            assert!(read.unwrap().unwrap().is_err(), "{parts:?}");
        }
    }
}
