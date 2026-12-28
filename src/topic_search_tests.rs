use super::*;
use std::{fs, path::PathBuf, time::Instant};
use tempfile::TempDir;

type Answers = flume::Receiver<(u64, Outcome)>;

/// A search whose command runs this shell script. `$1` is a folder of its own.
fn search(script: &str) -> (TopicSearch, Answers, TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path().to_str().unwrap();
    let config = serde_json::json!({ "command": ["sh", "-c", script, "sh", at] });
    fs::write(folder.path().join("topic-search.json"), config.to_string()).unwrap();
    let (answered, answers) = flume::unbounded();
    let settings = folder.path().join("workspace.json");
    let search = TopicSearch::start(&settings, move |id, outcome| {
        let _ = answered.send((id, outcome));
    });
    (search.unwrap(), answers, folder)
}

fn question(search: &str) -> Question {
    Question {
        search: search.into(),
        terminals: vec![Terminal {
            id: "1:a".into(),
            blocks: vec!["block:a".into()],
            title: "Boat: new sails".into(),
            repo: "home/boat".into(),
            machine: "laptop".into(),
            message: None,
        }],
    }
}

fn next(answers: &Answers) -> (u64, Outcome) {
    answers.recv_timeout(Duration::from_secs(20)).unwrap()
}

fn appears(path: &PathBuf) {
    let start = Instant::now();
    while !path.exists() {
        assert!(start.elapsed() < Duration::from_secs(20), "{path:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

const ANSWER: &str = r#"{"terminals":[{"id":"1:b","score":0.1},{"id":"1:a","score":0.2},{"id":"1:b","score":0.7,"reason":"Sew the sails"}],"note":"All read","later":1}"#;

#[test]
fn the_command_reads_the_question_and_its_best_answer_comes_first() {
    let (mut search, answers, folder) = search(&format!(
        "read -r line && echo \"$line\" > $1/asked && echo '{ANSWER}'"
    ));
    let id = search.ask(question("canvas"));
    let (answered, answer) = next(&answers);
    let Answer {
        terminals: found,
        note,
    } = answer.unwrap();
    assert_eq!(note.as_deref(), Some("All read"));
    let ids: Vec<_> = found.iter().map(|f| f.id.as_str()).collect();
    assert_eq!((answered, ids), (id, vec!["1:b", "1:a"]));
    assert_eq!(found[0].reason.as_deref(), Some("Sew the sails"));
    let asked: serde_json::Value =
        serde_json::from_slice(&fs::read(folder.path().join("asked")).unwrap()).unwrap();
    assert_eq!(
        asked,
        serde_json::json!({"search": "canvas", "terminals": [{
            "id": "1:a", "blocks": ["block:a"], "title": "Boat: new sails",
            "repo": "home/boat", "machine": "laptop",
        }]})
    );
}

#[test]
fn only_the_last_of_several_quick_searches_runs() {
    let (mut search, answers, folder) = search(&format!(
        "echo x >> $1/runs; cat > /dev/null; echo '{ANSWER}'"
    ));
    let ids = ["c", "ca", "can"].map(|text| search.ask(question(text)));
    assert_eq!(next(&answers).0, ids[2]);
    assert_eq!(
        fs::read_to_string(folder.path().join("runs")).unwrap(),
        "x\n"
    );
}

#[test]
fn a_newer_search_ends_the_one_that_runs() {
    let (mut search, answers, folder) = search(&format!(
        "if grep -q slow; then echo $$ > $1/slow; sleep 600; fi; echo '{ANSWER}'"
    ));
    search.ask(question("slow"));
    let slow = folder.path().join("slow");
    appears(&slow);
    let newer = search.ask(question("canvas"));
    let (answered, found) = next(&answers);
    assert_eq!(answered, newer);
    assert!(found.is_ok());
    assert!(answers.is_empty(), "the slow one never answers");
}

#[test]
fn a_search_nobody_waits_for_never_answers() {
    let (mut search, answers, folder) =
        search("cat > /dev/null; touch $1/runs; sleep 0.2; echo {}");
    search.ask(question("canvas"));
    appears(&folder.path().join("runs"));
    search.stop();
    drop(search);
    // The thread ends once nobody can ask.
    assert_eq!(answers.recv(), Err(flume::RecvError::Disconnected));
}

#[test]
fn a_command_that_fails_or_takes_too_long_fails_its_search_only() {
    for script in ["sleep 600", "echo no json", "exit 1"] {
        let (mut search, answers, _folder) = search(script);
        for _ in 0..2 {
            let id = search.ask(question("canvas"));
            assert_eq!(next(&answers), (id, Err(())), "{script}");
        }
    }
}

#[test]
fn it_is_off_without_a_command() {
    let folder = tempfile::tempdir().unwrap();
    let start = || TopicSearch::start(&folder.path().join("workspace.json"), |_, _| {}).is_none();
    assert!(start());
    for config in ["", "{}", r#"{"command": []}"#] {
        fs::write(folder.path().join("topic-search.json"), config).unwrap();
        assert!(start(), "{config}");
    }
}
