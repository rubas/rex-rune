use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
};

/// Answers one request with `status` and returns its first line and its body.
fn serve(listener: &TcpListener, status: &str) -> (String, Value) {
    let (mut stream, _) = listener.accept().unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = || {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        line.trim_end().to_owned()
    };
    let first = line();
    let mut length = 0;
    loop {
        let header = line().to_lowercase();
        if header.is_empty() {
            break;
        }
        if let Some(n) = header.strip_prefix("content-length:") {
            length = n.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    write!(
        stream,
        "HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
    )
    .unwrap();
    (first, serde_json::from_slice(&body).unwrap())
}

fn records(body: &Value) -> &Vec<Value> {
    body["resourceLogs"][0]["scopeLogs"][0]["logRecords"]
        .as_array()
        .unwrap()
}

#[test]
fn events_reach_the_collector_and_wait_while_it_fails() {
    let folder = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/", listener.local_addr().unwrap());
    let config = json!({ "endpoint": endpoint }).to_string();
    std::fs::write(folder.path().join("usage.json"), config).unwrap();
    let log = UsageLog::start(&folder.path().join("workspace.json"));

    log.action("client.sidebar.toggle", "key");
    let (first, body) = serve(&listener, "503 Busy");
    assert_eq!(first, "POST /v1/logs HTTP/1.1");
    assert_eq!(records(&body).len(), 1);

    log.note(
        "rex_rune.tab",
        [("duration_ms", 1200.into()), ("waits", true.into())],
    );
    let (_, body) = serve(&listener, "200 OK");
    let sent = records(&body);
    assert_eq!(sent.len(), 2, "the first one comes again");
    let fields = sent[1]["attributes"].as_array().unwrap();
    let field = |key: &str| &fields.iter().find(|f| f["key"] == key).unwrap()["value"];
    assert_eq!(field("event.name")["stringValue"], "rex_rune.tab");
    assert_eq!(field("duration_ms")["intValue"], "1200");
    assert_eq!(field("waits")["boolValue"], true);

    log.action("client.settings", "pointer");
    assert_eq!(records(&serve(&listener, "200 OK").1).len(), 1);
}

#[test]
fn it_is_off_without_a_file_and_never_sends_in_the_clear_over_a_network() {
    let folder = tempfile::tempdir().unwrap();
    assert!(!UsageLog::start(&folder.path().join("workspace.json")).is_on());
    assert!(logs_url("http://collector.example:4318").is_err());
    assert_eq!(
        logs_url("https://collector.example").unwrap(),
        "https://collector.example/v1/logs"
    );
}

#[test]
fn a_variant_leaves_out_what_it_holds() {
    #[derive(Debug)]
    #[allow(dead_code)]
    enum Pick {
        Path(String),
        Tab { name: String },
        Close,
    }
    assert_eq!(variant(&Pick::Path("/home/me".into())), "Path");
    assert_eq!(variant(&Pick::Tab { name: "me".into() }), "Tab");
    assert_eq!(variant(&Pick::Close), "Close");
}
