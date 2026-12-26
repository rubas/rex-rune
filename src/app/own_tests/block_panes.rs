//! Tabs and panes of Rex's file tools and Lua plugins: where the list by state puts them, what
//! they are called, what stands in one we can't draw, and the rows that open them.
use super::*;
use crate::app::block_panes::problem;
use rex_rune::connection::blocks::{FILE_BROWSER, FILE_VIEWER, kinds::Kind};

fn kind(flavor: &str, title: &str, opens: bool) -> Kind {
    Kind {
        flavor: flavor.into(),
        title: title.into(),
        description: "A list.".into(),
        opens,
    }
}

/// Gives tab `i` of "s" these panes, each a creator and the flavor it made.
fn put(ws: &mut Workspace, i: usize, made: &[(&str, &str)]) {
    let blocks = made.iter().enumerate().map(|(n, (creator, flavor))| {
        json!({"block_id":format!("s-{i}-{n}"),"creator_name":creator,"flavor":flavor,
            "label":flavor.rsplit('.').next(),"ui":["terminal"]})
    });
    let layers = json!([{"kind":"tiled","blocks":blocks.collect::<Vec<_>>()}]);
    let view = ws.hosts[0].model.views.get_mut("s").unwrap();
    view.windows[i].layers = serde_json::from_value(layers).unwrap();
    view.windows[i].focused_block_id = Some(format!("s-{i}-0"));
}

fn row(ws: &Workspace, i: usize) -> Terminal {
    let terminals = ws.terminals(0, Instant::now());
    let id = window_id("s", i);
    terminals.into_iter().find(|t| t.window == id).unwrap()
}

const NOTES: (&str, &str) = ("demo.notes", "demo.notes.list");
const FILES: (&str, &str) = ("com.superlogical.fs", FILE_BROWSER);
const SHELL: (&str, &str) = (activity::TERMINAL, "com.superlogical.terminal.shell");

#[test]
fn a_tab_of_tools_is_listed_under_tools_and_one_with_a_terminal_by_its_state() {
    let (mut ws, _rx) = fixture();
    ws.hosts[0].model.kinds = vec![kind(NOTES.1, "Notes", true)];
    put(&mut ws, 0, &[NOTES, FILES]);
    put(&mut ws, 1, &[SHELL, NOTES]);
    let tools = row(&ws, 0);
    assert_eq!(tools.section, Section::Tools);
    assert_eq!(tools.name, "Notes", "a plugin without a title");
    assert_eq!(row(&ws, 1).section, Section::Ready);
    // Muting hides what programs say; there is none here to hide.
    let muted = Terminal {
        shown: false,
        ..tools
    };
    assert_eq!(Section::of(&muted, false), Section::Tools);

    put(&mut ws, 0, &[SHELL]);
    assert_eq!(row(&ws, 0).section, Section::Ready);
}

#[test]
fn a_file_browser_is_called_by_its_folder_and_a_persons_name_stays() {
    let (mut ws, _rx) = fixture();
    put(&mut ws, 0, &[FILES]);
    put(&mut ws, 1, &[FILES]);
    let shell = process("zsh", "/home/u");
    let m = &mut ws.hosts[0].model;
    m.apply_block_event("other", "other-1-0".into(), shell);
    for i in 0..2 {
        let folder = title("/home/u/projects/garden/plans/spring");
        m.apply_block_event("s", format!("s-{i}-0"), folder);
    }
    let home = m.places.get_mut("other-1-0").unwrap();
    home.home = Some("/home/u".into());
    assert_eq!(row(&ws, 0).name, "…/garden/plans/spring");
    let named = row(&ws, 1);
    assert_eq!(named.name, "Build");
    assert_eq!(named.pane_title.as_deref(), Some("…/garden/plans/spring"));
}

#[test]
fn a_pane_we_cannot_draw_says_why() {
    let (mut ws, _rx) = fixture();
    let model = &mut ws.hosts[0].model;
    model.protocol.api_revision = Some(57);
    let why = |model: &rex_rune::connection::HostModel, block: Value| {
        problem(model, &serde_json::from_value(block).unwrap())
    };
    let block = |ui: Value, availability: Value| {
        json!({"block_id":"b","creator_name":"demo.notes","label":"Notes","ui":ui,
            "availability":availability})
    };
    let (heading, detail) = why(model, block(json!(["canvas"]), Value::Null)).unwrap();
    assert_eq!(heading, "We can't show Notes here");
    assert!(detail.contains("no terminal view"), "{detail}");

    let terminal = json!(["terminal"]);
    assert_eq!(why(model, block(terminal.clone(), Value::Null)), None);
    let starting = json!({"state":"starting","reason":"plugin_starting"});
    assert_eq!(why(model, block(terminal.clone(), starting)), None);
    let down = json!({"state":"unavailable","reason":"plugin_failed",
        "message":"the plugin failed to start"});
    let (heading, detail) = why(model, block(terminal, down)).unwrap();
    assert_eq!(heading, "Notes isn't running");
    assert!(
        detail.starts_with("The plugin failed to start. We'll"),
        "{detail}"
    );

    // A server that says nothing of what blocks draw, and one block it says nothing about.
    model.protocol.api_revision = Some(41);
    let (_, detail) = why(model, block(json!([]), Value::Null)).unwrap();
    assert!(detail.contains("Updating Rex"), "{detail}");
    // A label that only repeats the flavor names nothing.
    let unnamed = json!({"block_id":"b","creator_name":"com.superlogical.fs",
        "flavor":"com.superlogical.fs.fs","label":"fs"});
    let (heading, _) = why(model, unnamed).unwrap();
    assert_eq!(heading, "We can't show this pane here");
    assert_eq!(why(model, json!({"block_id":"b"})), None);
}

#[test]
fn a_preview_of_a_pane_we_cannot_draw_says_why_too() {
    let (mut ws, _rx) = fixture();
    put(&mut ws, 1, &[FILES]);
    let model = &mut ws.hosts[0].model;
    model.views.get_mut("s").unwrap().windows[1].layers[0].blocks[0].ui = vec!["canvas".into()];
    let target = crate::app::overlay::Target {
        host: ws.hosts[0].id,
        session: "s".into(),
        window: window_id("s", 1),
    };
    ws.open_quick_preview(target, &mut rune::Tx::default());
    let mut rt = runtime_at(ws, (1200., 800.));
    settle(&mut rt);
    let shown: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    let why = "We can't show this pane here";
    assert!(shown.iter().any(|text| text == why), "{shown:?}");
}

#[test]
fn files_go_only_through_a_terminal() {
    let uploads = |made: (&str, &str)| {
        let (mut ws, rx) = fixture();
        put(&mut ws, 0, &[made]);
        let (send, _keys) = flume::unbounded();
        let _screen =
            crate::app::tests::pane_verb_tests::framed_terminal(&mut ws, "s-0-0", &send, b"");
        ws.upload("s-0-0", vec![]);
        rx[0]
            .try_iter()
            .any(|c| matches!(c, HostCommand::Upload { .. }))
    };
    assert!(uploads(SHELL));
    assert!(!uploads(FILES));

    use crate::app::panel::{Intent, PaneAction};
    for (made, offered) in [(SHELL, true), (NOTES, false)] {
        for action in [
            PaneAction::Download,
            PaneAction::InsertPath,
            PaneAction::GoToDirectory,
        ] {
            let (mut ws, _rx) = fixture();
            put(&mut ws, 0, &[made]);
            let target = ws.target("s-0-0").unwrap();
            assert_eq!(ws.pane_verb_available(&target, action), offered);
            // Its shortcut runs whether or not the row is enabled.
            ws.perform(Intent::Pane(target, action), &mut rune::Tx::default());
            assert_eq!(ws.panel.is_some(), offered, "{action:?}");
        }
    }
}

#[test]
fn commands_open_the_kinds_of_pane_the_server_offers_beside_the_current_one() {
    let (mut ws, rx) = fixture();
    put(&mut ws, 0, &[SHELL]);
    let offered = vec![
        kind(FILE_BROWSER, "File browser", true),
        kind(FILE_VIEWER, "Viewer", true),
        kind("com.superlogical.fs.fs", "Filesystem", false),
        kind(NOTES.1, "Notes", true),
    ];
    ws.hosts[0].model.kinds = offered;
    let rows = |ws: &Workspace| -> Vec<_> {
        let rows = ws.commands().into_iter();
        rows.filter(|c| c.id.starts_with("pane.open.")).collect()
    };
    let labels: Vec<_> = rows(&ws)
        .iter()
        .map(|c| c.entry.label.to_string())
        .collect();
    assert_eq!(
        labels,
        ["Open file browser", "Open file viewer", "Open Notes"]
    );

    let open = rows(&ws).remove(0).entry.action;
    ws.perform(open, &mut rune::Tx::default());
    let sent = rx[0].try_iter().find_map(|c| match c {
        HostCommand::NewTerminal {
            method,
            payload,
            cwd_from,
        } => Some((method, payload, cwd_from)),
        _ => None,
    });
    let (method, payload, cwd_from) = sent.expect("a pane was asked for");
    assert_eq!(
        (method.as_str(), cwd_from.as_str()),
        ("session.new_split", "s-0-0")
    );
    assert_eq!(payload["anchor_id"], "s-0-0");
    assert_eq!(payload["layout"], json!({"block":{"flavor":FILE_BROWSER}}));

    // A plugin takes no folder, so nothing is read for it first.
    let open = rows(&ws).remove(2).entry.action;
    ws.perform(open, &mut rune::Tx::default());
    let plain =
        |c| matches!(c, HostCommand::Request { method, .. } if method == "session.new_split");
    assert!(rx[0].try_iter().any(plain));

    ws.hosts[0].model.connected = false;
    assert!(rows(&ws).is_empty());
}
