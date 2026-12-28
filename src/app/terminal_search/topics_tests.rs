//! Find a terminal's search by topic, with the made-up terminals of `tests/data/topics.json`.
use super::*;
use crate::app::terminal_search::topics::{FAILED, GROUP, LOOKING};
use rex_rune::topic_search::{Answer, Found, TopicSearch};

/// Two machines with the made-up terminals, and a command that never answers by itself, so a
/// test answers in its place. Also the file's searches, each with what it finds: by topic
/// alone, and beside names.
struct Made {
    ws: Workspace,
    rx: Vec<flume::Receiver<HostCommand>>,
    searches: Vec<(String, Answer)>,
    _folder: tempfile::TempDir,
}

fn made_up() -> Made {
    let set: Value = serde_json::from_str(include_str!("../../../tests/data/topics.json")).unwrap();
    let (mut ws, rx, base) = by_state();
    let terminals = set["terminals"].as_array().unwrap();
    let on_laptop = terminals.len() / 4;
    let mut ids = Vec::new();
    for (h, (label, tabs)) in [
        ("laptop", &terminals[..on_laptop]),
        ("build-server", &terminals[on_laptop..]),
    ]
    .into_iter()
    .enumerate()
    {
        ws.settings.hosts[h].label = label.into();
        let windows: Vec<_> = tabs
            .iter()
            .enumerate()
            .map(|(i, tab)| {
                ids.push(format!("{}:{}", ws.hosts[h].id.0, window_id("s", i)));
                let block = format!("s-{i}-0");
                json!({"window_id": window_id("s", i), "label": tab["title"],
                    "focused_block_id": block, "layers": [{"kind": "tiled", "blocks":
                        [{"block_id": block, "creator_name": activity::TERMINAL}]}]})
            })
            .collect();
        let m = &mut ws.hosts[h].model;
        m.sessions.truncate(1);
        m.activity.clear();
        m.progress.clear();
        m.views = [(
            "s".into(),
            serde_json::from_value(json!({"session_id": "s", "revision": 1,
                "active_window_id": window_id("s", 0), "windows": windows}))
            .unwrap(),
        )]
        .into();
        for (i, tab) in tabs.iter().enumerate() {
            let block = format!("s-{i}-0");
            let repo = tab["repo"].as_str().unwrap();
            let state = match i % 5 {
                1 => ProgramState::Blocked,
                3 => ProgramState::Working,
                _ => ProgramState::Done,
            };
            let ago = 200 + 1300 * i as u64;
            record(&mut ws, h, &block, (state, ""), base, ago);
            report(
                &mut ws,
                h,
                &block,
                process("claude", &format!("/home/me/{repo}")),
            );
            report(&mut ws, h, &block, fact("repo", repo, 7));
            ws.hosts[h].model.status_read.insert(block);
        }
    }
    let found = |found: &Value| Found {
        id: ids[found["terminal"].as_u64().unwrap() as usize].clone(),
        score: found["score"].as_f64().unwrap(),
        reason: found["reason"].as_str().map(str::to_owned),
    };
    let searches = set["searches"].as_array().unwrap().iter().map(|search| {
        let all = search["found"].as_array().unwrap().iter().map(found);
        (
            search["search"].as_str().unwrap().into(),
            Answer {
                terminals: all.collect(),
                note: None,
            },
        )
    });
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(
        folder.path().join("topic-search.json"),
        r#"{"command": ["sleep", "600"]}"#,
    )
    .unwrap();
    ws.topic_search = TopicSearch::start(&folder.path().join("workspace.json"), |_, _| {});
    Made {
        ws,
        rx,
        searches: searches.collect(),
        _folder: folder,
    }
}

fn type_search(ws: &mut Workspace, text: &str) {
    ws.panel.as_mut().unwrap().inputs[0].text = text.into();
    ws.query_changed();
}

fn asked(ws: &Workspace) -> Option<u64> {
    ws.panel.as_ref()?.topics.as_ref().map(|t| t.id)
}

fn ids(ws: &Workspace) -> Vec<String> {
    let entries = ws.entries().into_iter();
    entries.map(|e| e.id.unwrap().into_owned()).collect()
}

fn lit(ws: &Workspace) -> Option<String> {
    let at = ws.highlighted_row(&ws.entries())?;
    ids(ws).into_iter().nth(at)
}

/// The terminals found by topic, by their names.
fn by_topic(ws: &Workspace) -> Vec<String> {
    let entries = ws.entries().into_iter();
    entries
        .filter(|e| e.group == GROUP)
        .map(|e| e.label)
        .collect()
}

#[test]
fn a_terminal_is_found_by_its_topic_and_enter_opens_it() {
    let Made {
        mut ws,
        rx,
        searches,
        ..
    } = made_up();
    let (search, found) = &searches[0];
    ws.find_terminals();
    type_search(&mut ws, search);
    assert!(ws.entries().is_empty(), "no name has these words");
    assert_eq!(ws.search_coverage().as_deref(), Some(LOOKING));
    ws.topics_answered(asked(&ws).unwrap(), Ok(found.clone()));
    let entries = ws.entries();
    let order: Vec<_> = ids(&ws);
    let expected: Vec<_> = found
        .terminals
        .iter()
        .map(|f| format!("topic:{}", f.id))
        .collect();
    assert_eq!(order, expected);
    let shown = entries[0].activity.as_ref().unwrap();
    assert!(
        shown
            .place
            .ends_with(found.terminals[0].reason.as_deref().unwrap())
    );
    assert!(!shown.marks.is_empty());
    assert_eq!(ws.search_coverage(), None);
    assert_eq!(ws.highlighted_row(&entries), Some(0));
    let Intent::ActivityTab(target) = entries[0].action.clone() else {
        panic!("a terminal")
    };
    let host = ws.host_index(target.host).unwrap();
    rx[host].drain();
    ws.submit(&mut rune::Tx::default());
    assert!(
        rx[host].try_iter().any(|c| {
            matches!(c, HostCommand::Navigate { window, .. } if window == target.window)
        })
    );
}

#[test]
fn what_a_name_found_stays_in_place_and_lit_when_the_topics_come() {
    let Made {
        mut ws, searches, ..
    } = made_up();
    let (search, found) = &searches[1];
    ws.find_terminals();
    type_search(&mut ws, search);
    let before = ids(&ws);
    assert!(before.len() > 2);
    for at in 0..before.len() {
        type_search(&mut ws, "");
        type_search(&mut ws, search);
        ws.select_row(at);
        ws.topics_answered(asked(&ws).unwrap(), Ok(found.clone()));
        let after = ids(&ws);
        assert_eq!(after[..before.len()], before);
        assert_eq!(lit(&ws).as_ref(), Some(&before[at]));
        // Nothing found by name comes a second time.
        for topic in &after[before.len()..] {
            assert!(!before.contains(&topic.replace("topic:", "terminal:")));
        }
    }
    assert!(!by_topic(&ws).is_empty());
}

#[test]
fn an_answer_shows_only_for_the_search_it_is_for() {
    let Made {
        mut ws, searches, ..
    } = made_up();
    let (search, found) = &searches[0];
    ws.find_terminals();
    type_search(&mut ws, search);
    let first = asked(&ws).unwrap();
    // A space at the end asks nothing new.
    type_search(&mut ws, &format!("{search} "));
    assert_eq!(asked(&ws), Some(first));
    type_search(&mut ws, "winter tyres");
    ws.topics_answered(first, Ok(found.clone()));
    assert!(by_topic(&ws).is_empty());
    assert_eq!(ws.search_coverage().as_deref(), Some(LOOKING));
    ws.topics_answered(asked(&ws).unwrap(), Ok(found.clone()));
    assert!(!by_topic(&ws).is_empty());
    type_search(&mut ws, "winter tyre");
    assert!(by_topic(&ws).is_empty(), "gone with its search");
    let last = asked(&ws).unwrap();
    ws.close_panel(&mut rune::Tx::default());
    ws.topics_answered(last, Ok(found.clone()));
    ws.find_terminals();
    assert_eq!((asked(&ws), ws.search_coverage()), (None, None));
    // Two letters say no topic.
    type_search(&mut ws, "wi");
    assert_eq!(asked(&ws), None);
}

#[test]
fn a_failed_search_leaves_the_list_and_says_so_in_one_line() {
    let Made { mut ws, .. } = made_up();
    ws.find_terminals();
    type_search(&mut ws, "shop");
    let (before, row) = (ids(&ws), lit(&ws));
    ws.topics_answered(asked(&ws).unwrap(), Err(()));
    assert_eq!((ids(&ws), lit(&ws)), (before, row));
    assert_eq!(ws.search_coverage().as_deref(), Some(FAILED));
    // A command that didn't search can say why.
    let note = "Paused until Monday.";
    type_search(&mut ws, "sho");
    let answer = Answer {
        terminals: Vec::new(),
        note: Some(note.into()),
    };
    ws.topics_answered(asked(&ws).unwrap(), Ok(answer));
    assert_eq!(ws.search_coverage().as_deref(), Some(note));
    // Without the command the list is as it was.
    ws.close_panel(&mut rune::Tx::default());
    ws.topic_search = None;
    ws.find_terminals();
    type_search(&mut ws, "nothing has this name");
    assert_eq!((asked(&ws), ws.search_coverage()), (None, None));
}

#[test]
fn topics_go_below_the_matching_lines_once_he_moved_to_one() {
    use rex_rune::{connection::texts::Texts, terminal_text::Text};
    // The search, and how often he moves down. "Release" also finds a name, so one move gets him
    // to the first line.
    for (search, moves) in [("disk full", 0), ("disk full", 1), ("release", 1)] {
        let Made {
            mut ws, searches, ..
        } = made_up();
        ws.find_terminals();
        type_search(&mut ws, search);
        let id = ws.panel.as_ref().unwrap().text_reads.as_ref().unwrap().id;
        ws.hosts[1].model.texts = Texts {
            id,
            read: [0, 1]
                .map(|i| {
                    let text = Text::new("no release: disk full".into());
                    (format!("s-{i}-0"), std::sync::Arc::new(text))
                })
                .into(),
            ..Default::default()
        };
        ws.restore_row_selection();
        for _ in 0..moves {
            ws.navigate_panel(1);
        }
        let row = lit(&ws);
        ws.topics_answered(asked(&ws).unwrap(), Ok(searches[0].1.clone()));
        assert_eq!(lit(&ws), row, "the row he is on stays lit");
        let entries = ws.entries();
        let line = entries.iter().position(|e| e.text_match.is_some());
        let topic = entries.iter().position(|e| e.group == GROUP);
        assert_eq!(line.unwrap() < topic.unwrap(), moves > 0);
    }
}

/// Find a terminal with what it found by topic, in both schemes, at 1024x700 and
/// twice the scale. Run individually with REX_TEST_SNAP_DIR.
#[test]
fn topics_draw() {
    use super::super::pane_verb_tests::{Camera, rect, studio};
    use rex_rune::settings::ChromeTheme;
    let Some(mut camera) = Camera::new() else {
        return;
    };
    let Made {
        mut ws,
        rx: _rx,
        searches,
        ..
    } = made_up();
    let size = (1024., 700.);
    ws.viewport = [size.0, size.1];
    let mut rt = studio(ws, size, Env::new(true, 2.), true);
    for (scheme, theme) in [
        ("dark", ChromeTheme::from_id("s2-dark")),
        ("light", ChromeTheme::light_default()),
    ] {
        rt.update(|s, tx| {
            s.set_chrome(theme, tx);
            s.find_terminals();
        });
        settle(&mut rt);
        // What the search shows without the setting.
        let mut topics = None;
        rt.update(|s, _| topics = s.topic_search.take());
        rt.ime(rune::Ime::Commit(searches[0].0.clone()));
        settle(&mut rt);
        camera.snap(&mut rt, &format!("names-only-{scheme}"));
        rt.update(|s, _| s.topic_search = topics);
        for ((search, found), name) in searches.iter().zip(["topic", "names-and-topics"]) {
            rt.update(|s, _| type_search(s, ""));
            rt.ime(rune::Ime::Commit(search.clone()));
            settle(&mut rt);
            camera.snap(&mut rt, &format!("{name}-looking-{scheme}"));
            rt.update(|s, _| s.topics_answered(asked(s).unwrap(), Ok(found.clone())));
            settle(&mut rt);
            camera.snap(&mut rt, &format!("{name}-{scheme}"));
            for key in keys(&rt, "entry:") {
                println!("{name} {scheme} {key} {:?}", rect(&rt, &key));
            }
        }
        rt.update(|s, _| {
            type_search(s, "");
            type_search(s, &searches[1].0);
            s.topics_answered(asked(s).unwrap(), Err(()));
        });
        settle(&mut rt);
        camera.snap(&mut rt, &format!("failed-{scheme}"));
        rt.update(|s, tx| s.close_panel(tx));
        settle(&mut rt);
    }
}
