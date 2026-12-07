//! Reading what a host's terminals show for Find a terminal: a read's requests, and the reads
//! of searches that replace one another and of a connection that ends.
use super::*;
use crate::terminal_text::MAX_BYTES;
use texts::{Next, Step, advance, first};

const A: &str = "block:00000000-0000-0000-0000-00000000000a";
const B: &str = "block:00000000-0000-0000-0000-00000000000b";
const C: &str = "block:00000000-0000-0000-0000-00000000000c";

fn format_reply(content: &str, more: Option<(u64, usize)>) -> Value {
    match more {
        None => json!({"content": content}),
        Some((id, total)) => json!({"content": content, "id": id, "total": total, "eof": false}),
    }
}

fn part(id: u64, total: usize, data: &str, eof: bool) -> Value {
    json!({"id": id, "data": data, "total": total, "eof": eof})
}

/// The request a read asks for next, as (method, args).
fn asks(next: &Next) -> (&'static str, &Value) {
    match next {
        Next::Ask(_, method, args) => (method, args),
        other => panic!("expected a request, got {other:?}"),
    }
}

fn step(next: Next) -> Step {
    match next {
        Next::Ask(step, ..) => step,
        other => panic!("expected a request, got {other:?}"),
    }
}

#[test]
fn a_read_starts_with_plain_unwrapped_text_and_a_short_first_part() {
    let (step, method, args) = first();
    assert_eq!(step, Step::Format);
    assert_eq!(method, "com.superlogical.terminal.format");
    assert_eq!(
        args,
        json!({"format": "text", "trim": true, "unwrap": true, "max_bytes": 65536})
    );
}

#[test]
fn a_terminal_that_fits_one_reply_is_read_in_one_request() {
    let next = advance(Step::Format, Some(format_reply("$ make\nok\n$", None)));
    assert_eq!(next, Next::Done("$ make\nok\n$".into()));
}

#[test]
fn a_terminal_under_the_limit_is_read_on_from_the_first_part() {
    let total = 70 * 1024;
    let head = "h".repeat(64 * 1024);
    let next = advance(Step::Format, Some(format_reply(&head, Some((9, total)))));
    let (method, args) = asks(&next);
    assert_eq!(method, "com.superlogical.terminal.blob_read");
    assert_eq!(
        args,
        &json!({"id": 9, "offset": 64 * 1024, "max_bytes": 983_040})
    );
    let rest = "t".repeat(6 * 1024);
    let next = advance(step(next), Some(part(9, total, &rest[..1024], false)));
    assert_eq!(asks(&next).1["offset"], 65 * 1024, "on from what came");
    let next = advance(step(next), Some(part(9, total, &rest[1024..], true)));
    assert_eq!(next, Next::Done(head + &rest));
}

#[test]
fn a_huge_terminal_is_read_from_where_its_newest_part_starts() {
    let total = MAX_BYTES * 40;
    let next = advance(
        Step::Format,
        Some(format_reply("oldest lines", Some((3, total)))),
    );
    assert_eq!(asks(&next).1["offset"], total - MAX_BYTES);
    // The read starts inside a line, and on the last byte of a character: the server sends
    // that byte as a replacement character.
    let rest = format!("f a cut line\n{}", "n".repeat(MAX_BYTES - 14));
    let next = advance(
        step(next),
        Some(part(3, total, &format!("\u{FFFD}{rest}"), true)),
    );
    let Next::Done(text) = next else {
        panic!("expected the text, got {next:?}")
    };
    assert_eq!(text, rest);
}

#[test]
fn a_read_from_inside_a_character_counts_each_stray_byte_once() {
    let total = MAX_BYTES * 2;
    let next = advance(Step::Format, Some(format_reply("a", Some((5, total)))));
    let start = total - MAX_BYTES;
    // Two bytes of a three-byte character, then a short part.
    let first = format!("\u{FFFD}\u{FFFD}{}", "a".repeat(1000));
    let next = advance(step(next), Some(part(5, total, &first, false)));
    assert_eq!(asks(&next).1["offset"], start + 2 + 1000);
    // A later part starts on a character: one that shows a replacement character keeps it.
    let second = format!("\u{FFFD}{}", "b".repeat(MAX_BYTES - 1005));
    let next = advance(step(next), Some(part(5, total, &second, true)));
    let Next::Done(text) = next else {
        panic!("expected the text, got {next:?}")
    };
    assert_eq!(text, format!("{}{second}", "a".repeat(1000)));
}

#[test]
fn a_line_longer_than_a_capped_read_keeps_its_end() {
    let total = MAX_BYTES * 3;
    let next = advance(Step::Format, Some(format_reply("start", Some((8, total)))));
    let newest = format!("\u{FFFD}{}needle\n$ ", "x".repeat(MAX_BYTES - 10));
    let next = advance(step(next), Some(part(8, total, &newest, true)));
    let Next::Done(text) = next else {
        panic!("expected the text, got {next:?}")
    };
    assert!(text.starts_with('x') && text.ends_with("needle\n$ "));
}

#[test]
fn a_read_fails_on_an_error_a_changed_result_no_progress_or_a_short_end() {
    let total = 100 * 1024;
    let tail = || {
        step(advance(
            Step::Format,
            Some(format_reply(&"h".repeat(64 * 1024), Some((5, total)))),
        ))
    };
    assert_eq!(advance(Step::Format, None), Next::Failed, "no answer");
    assert_eq!(
        advance(tail(), Some(part(6, total, "x", false))),
        Next::Failed
    );
    assert_eq!(
        advance(tail(), Some(part(5, total + 1, "x", false))),
        Next::Failed
    );
    assert_eq!(
        advance(tail(), Some(part(5, total, "", false))),
        Next::Failed
    );
    assert_eq!(
        advance(tail(), Some(part(5, total, "x", true))),
        Next::Failed
    );
    let past = "x".repeat(total);
    assert_eq!(
        advance(tail(), Some(part(5, total, &past, false))),
        Next::Failed
    );
    assert_eq!(
        advance(tail(), Some(json!({"unexpected": true}))),
        Next::Failed
    );
}

/// A server that answers everything but the reads of terminal text at once, and hands those
/// to the test.
async fn read_requests(ws: &mut WebSocketStream<TcpStream>, count: usize) -> Vec<Value> {
    let mut reads = Vec::new();
    while reads.len() < count {
        let request = next(ws).await;
        let method = request["method"].as_str().unwrap_or_default().to_owned();
        if method.ends_with(".format") || method.ends_with(".blob_read") {
            reads.push(request);
        } else if method.ends_with(".program_status") {
            reply(ws, &request, 2, json!({"records": []})).await;
        } else {
            reply(ws, &request, 2, json!({})).await;
        }
    }
    reads
}

fn read_of<'a>(reads: &'a [Value], block: &str) -> &'a Value {
    reads
        .iter()
        .find(|r| r["payload"]["block_id"] == block)
        .unwrap_or_else(|| panic!("no read of {block}"))
}

fn texts_of(model: &HostModel) -> (u64, Vec<(String, String)>, Vec<String>, usize) {
    let mut read: Vec<(String, String)> = model
        .texts
        .read
        .iter()
        .map(|(block, text)| {
            (
                block.clone(),
                text.find("needle").map(|l| l.text).unwrap_or_default(),
            )
        })
        .collect();
    read.sort();
    let mut failed: Vec<String> = model.texts.failed.iter().cloned().collect();
    failed.sort();
    (model.texts.id, read, failed, model.texts.reading.len())
}

#[tokio::test]
async fn a_search_reads_its_terminals_a_new_one_replaces_it_and_a_dropped_connection_ends_it() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (step_tx, mut step_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let (go_tx, mut go_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 31).await;
        let request = recv(&mut ws).await;
        let mut boot = boot_with(&[]);
        boot["selected_session"]["view"] =
            super::status_sweep_tests::terminal_view(SESSION, &[A, B, C]);
        reply(&mut ws, &request, 1, boot).await;
        step_tx.send(()).unwrap();

        // The first search: A fits one reply, B is read from where its newest part starts,
        // and C has closed.
        let reads = read_requests(&mut ws, 3).await;
        reply(
            &mut ws,
            read_of(&reads, A),
            2,
            format_reply("an old needle\n$", None),
        )
        .await;
        let total = MAX_BYTES + 100;
        reply(
            &mut ws,
            read_of(&reads, B),
            2,
            format_reply("x", Some((4, total))),
        )
        .await;
        let error = json!({"type":"response","id":read_of(&reads, C)["id"],"seq":2,
            "error":{"code":"not_found","status":404,"message":"no such block"}});
        send(&mut ws, error).await;
        let tail = read_requests(&mut ws, 1).await.remove(0);
        assert_eq!(tail["method"], "com.superlogical.terminal.blob_read");
        assert_eq!(tail["payload"]["args"]["offset"], 100);
        let newest = format!("cut\nthe newest needle\n{}", " ".repeat(MAX_BYTES - 22));
        reply(&mut ws, &tail, 2, part(4, total, &newest, true)).await;
        step_tx.send(()).unwrap();

        // A second search goes out before the first one's answers come back: those are
        // dropped, and only the second one's are kept.
        go_rx.recv().await.unwrap();
        let first = read_requests(&mut ws, 1).await.remove(0);
        go_rx.recv().await.unwrap();
        let second = read_requests(&mut ws, 1).await.remove(0);
        reply(&mut ws, &first, 3, format_reply("a stale needle", None)).await;
        reply(&mut ws, &second, 3, format_reply("a fresh needle", None)).await;
        step_tx.send(()).unwrap();

        // The same search asks for a terminal it read and one more: only the new one is read.
        go_rx.recv().await.unwrap();
        let more = read_requests(&mut ws, 1).await.remove(0);
        assert_eq!(more["payload"]["block_id"], B);
        reply(&mut ws, &more, 3, format_reply("b needle", None)).await;
        step_tx.send(()).unwrap();

        // A third search, and the connection drops before it answers.
        go_rx.recv().await.unwrap();
        read_requests(&mut ws, 1).await;
        drop(ws);
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    step_rx.recv().await.unwrap();
    connected(&host).await;
    let blocks = |ids: &[&str]| {
        ids.iter()
            .map(|b| (SESSION.to_owned(), (*b).to_owned()))
            .collect()
    };
    host.commands
        .send(HostCommand::ReadTexts {
            id: 1,
            blocks: blocks(&[A, B, C]),
        })
        .unwrap();
    step_rx.recv().await.unwrap();
    until(&host, |m| m.texts.reading.is_empty()).await;
    assert_eq!(
        texts_of(&host.model.lock().unwrap()),
        (
            1,
            vec![
                (A.into(), "an old needle".into()),
                (B.into(), "the newest needle".into())
            ],
            vec![C.into()],
            0
        )
    );

    host.commands
        .send(HostCommand::ReadTexts {
            id: 2,
            blocks: blocks(&[A]),
        })
        .unwrap();
    go_tx.send(()).unwrap();
    until(&host, |m| m.texts.id == 2).await;
    host.commands
        .send(HostCommand::ReadTexts {
            id: 3,
            blocks: blocks(&[A]),
        })
        .unwrap();
    go_tx.send(()).unwrap();
    step_rx.recv().await.unwrap();
    until(&host, |m| m.texts.reading.is_empty()).await;
    assert_eq!(
        texts_of(&host.model.lock().unwrap()),
        (3, vec![(A.into(), "a fresh needle".into())], vec![], 0)
    );

    host.commands
        .send(HostCommand::ReadTexts {
            id: 3,
            blocks: blocks(&[A, B]),
        })
        .unwrap();
    go_tx.send(()).unwrap();
    step_rx.recv().await.unwrap();
    until(&host, |m| m.texts.reading.is_empty()).await;
    assert_eq!(
        texts_of(&host.model.lock().unwrap()),
        (
            3,
            vec![
                (A.into(), "a fresh needle".into()),
                (B.into(), "b needle".into())
            ],
            vec![],
            0
        )
    );

    host.commands
        .send(HostCommand::ReadTexts {
            id: 4,
            blocks: blocks(&[A]),
        })
        .unwrap();
    go_tx.send(()).unwrap();
    // The server has the read's request when it drops the connection.
    until(&host, |m| !m.connected).await;
    assert_eq!(
        texts_of(&host.model.lock().unwrap()),
        (0, vec![], vec![], 0)
    );
    server.await.unwrap();
}

#[tokio::test]
async fn closing_the_list_stops_its_reads_and_drops_their_text() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (step_tx, mut step_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 31).await;
        let request = recv(&mut ws).await;
        let mut boot = boot_with(&[]);
        boot["selected_session"]["view"] =
            super::status_sweep_tests::terminal_view(SESSION, &[A, B]);
        reply(&mut ws, &request, 1, boot).await;
        step_tx.send(()).unwrap();
        let reads = read_requests(&mut ws, 2).await;
        reply(
            &mut ws,
            read_of(&reads, A),
            2,
            format_reply("a needle", None),
        )
        .await;
        step_tx.send(()).unwrap();
        // Closed before B answers: its answer finds nothing to join.
        tokio::time::sleep(Duration::from_millis(100)).await;
        reply(
            &mut ws,
            read_of(&reads, B),
            2,
            format_reply("b needle", None),
        )
        .await;
        step_tx.send(()).unwrap();
        // Still connected, and quiet: nothing reads again.
        while let Ok(Some(Ok(message))) =
            tokio::time::timeout(Duration::from_millis(300), ws.next()).await
        {
            let Ok(request) = serde_json::from_str::<Value>(message.to_text().unwrap_or_default())
            else {
                break;
            };
            let method = request["method"].as_str().unwrap_or_default();
            assert!(!method.ends_with(".format") && !method.ends_with(".blob_read"));
            reply(&mut ws, &request, 3, json!({})).await;
        }
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    step_rx.recv().await.unwrap();
    connected(&host).await;
    host.commands
        .send(HostCommand::ReadTexts {
            id: 7,
            blocks: vec![(SESSION.into(), A.into()), (SESSION.into(), B.into())],
        })
        .unwrap();
    step_rx.recv().await.unwrap();
    until(&host, |m| m.texts.read.contains_key(A)).await;
    host.commands.send(HostCommand::StopTexts).unwrap();
    until(&host, |m| m.texts.id == 0).await;
    step_rx.recv().await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        texts_of(&host.model.lock().unwrap()),
        (0, vec![], vec![], 0)
    );
    drop(host);
    server.await.unwrap();
}
