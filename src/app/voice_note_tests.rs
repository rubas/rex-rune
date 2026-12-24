use super::*;
use pane_verb_tests::rect;
use rex_rune::connection::activity::StatusRecord;

#[test]
fn voice_note_handoff() {
    if !crate::app::platform::voice::SUPPORTED {
        return;
    }
    let spec = crate::app::actions::find("pane.voice_note").unwrap();
    assert!(spec.requires_person());
    assert!(matches!(
        spec.remote(),
        crate::app::actions::Remote::Never(_)
    ));
    let (mut ws, rx) = tabbed_workspace("single");
    let app = rune::App::new(AppSpec {
        fonts: rune_theme_opencode::FONTS,
        families: crate::app::fonts::TEST_FAMILIES,
        on_key: Some(crate::app::input::on_window_key),
        ..AppSpec::new("Rex", (1024., 700.), placeholder, view)
    });
    ws.handle = app.handle();
    let tx = ws.hosts[0].connection.commands.clone();
    live_terminal(&mut ws, "block:a", &tx);
    let model = &mut ws.hosts[0].model;
    model.protocol.api_revision = Some(37);
    model.foreground.insert("block:a".into(), vec![132]);
    model.programs.insert("block:a".into(), "zsh".into());
    let mut rt = app
        .init(move || ws)
        .headless_runtime((1024., 700.), Env::new(true, 1.));
    rt.frame(0.);
    let model_fact = |ws: &mut Workspace, name: &str| {
        set_activity(
            ws,
            "block:a",
            &[(
                "rex-rune/model",
                StatusRecord {
                    title: Some(name.into()),
                    owner: Some(132),
                    ..Default::default()
                },
            )],
        )
    };
    model_fact(&mut rt.state, "astra");
    ctrl_shift(&mut rt, 'm');
    assert!(
        !rt.state.voice.recording(),
        "refuse a shell with old metadata"
    );
    rt.state.hosts[0]
        .model
        .programs
        .insert("block:a".into(), "codex".into());
    model_fact(&mut rt.state, "other");
    ctrl_shift(&mut rt, 'm');
    assert!(!rt.state.voice.recording(), "refuse a different model");
    model_fact(&mut rt.state, "astra");
    assert!(rt.state.last_keypress.is_some());
    assert!(rt.state.last_terminal_input.is_none());
    ctrl_shift(&mut rt, 'm');
    press(&mut rt, Key::Escape);
    assert!(!rt.state.voice.recording());
    ctrl_shift(&mut rt, 'm');
    rt.state.window_focus(false);
    rt.frame(0.);
    rt.state.typed_into_terminal();
    assert!(rt.state.voice.recording(), "another window keeps it going");
    rt.state.window_focus(true);
    rt.state.last_terminal_input = None;
    press(&mut rt, Key::Escape);
    assert!(!rt.state.voice.recording());
    // Until the server focuses the split an Activity row named, the pane may still change.
    rt.state.navigation.selecting_pane = true;
    ctrl_shift(&mut rt, 'm');
    assert!(!rt.state.voice.recording());
    rt.state.navigation.selecting_pane = false;
    ctrl_shift(&mut rt, 'm');
    assert!(rt.state.voice.recording());
    rt.state.navigation.selecting_pane = true;
    // Its bar stays at the bottom of the pane, and Cancel in it works like Esc.
    let pane = rect(&rt, "pane:block:a");
    rt.frame(0.);
    rt.frame(1.);
    let [x, y, w, h] = rect(&rt, "voice-bar");
    assert_eq!(rect(&rt, "pane:block:a"), pane, "it moves no pane");
    let middle = pane[0] + pane[2] / 2.;
    assert!((x + w / 2. - middle).abs() <= 0.5);
    assert_eq!((pane[1] + pane[3] - y - h, h), (6., 36.));
    // It takes the clicks on it, and one right beside it still reaches what is there.
    let under = |rt: &Runtime<Workspace>, [x, y]: [f32; 2]| {
        let pick = rune::Pick::new().interactive(true);
        rt.element_at_with(x, y, pick)
    };
    let beside = [
        [middle, y - 2.],
        [middle, y + h + 2.],
        [x - 2., y + h / 2.],
        [x + w + 2., y + h / 2.],
    ];
    let reached = beside.map(|at| under(&rt, at));
    let on_bar = under(&rt, [middle, y + h / 2.]);
    rt.state.navigation.selecting_pane = false;
    click(&mut rt, "voice-cancel");
    assert!(!rt.state.voice.recording());
    rt.frame(0.);
    rt.frame(1.);
    assert_eq!(beside.map(|at| under(&rt, at)), reached);
    assert_ne!(under(&rt, [middle, y + h / 2.]), on_bar);
    assert!(!has(&rt, "voice-send"));

    rt.state.local_keymap =
        crate::app::actions::resolve(&rex_rune::keymap::Overrides::parse(&serde_json::json!([
            {"keys":"ctrl+shift+m","action":null},
            {"keys":"ctrl+shift+y","action":"pane.voice_note"}
        ])));
    rt.state.keymap_generation += 1;
    ctrl_shift(&mut rt, 'm');
    assert!(
        !rt.state.voice.recording(),
        "removed shortcut must reach the PTY"
    );
    assert!(rt.state.last_terminal_input.is_some());
    for interrupt in ["sent", "typing", "away", "restarted"] {
        rt.state.notices.clear();
        rt.state.last_terminal_input = None;
        ctrl_shift(&mut rt, 'y');
        assert!(rt.state.voice.recording());
        ctrl_shift(&mut rt, 'y');
        let mut commands = rx.try_iter().filter(|cmd| {
            matches!(
                cmd,
                HostCommand::Upload { .. } | HostCommand::Request { .. }
            )
        });
        let HostCommand::Upload {
            session,
            block,
            files,
            on_paste,
        } = commands.next().expect("upload")
        else {
            panic!("sent a request before the file")
        };
        assert_eq!((session.as_str(), block.as_str()), ("s", "block:a"));
        assert_eq!(files[0].name, "voice-note.mp3");
        assert!(commands.next().is_none());
        assert!(
            rt.state.last_terminal_input.is_none(),
            "upload is not typing"
        );
        match interrupt {
            "typing" => rt.state.typed_into_terminal(),
            "away" => rt.state.window_focus(false),
            "restarted" => {
                rt.state.hosts[0]
                    .model
                    .foreground
                    .insert("block:a".into(), vec![151]);
            }
            _ => {}
        }
        on_paste.unwrap()();
        rt.frame(0.);
        let posted = rx.try_iter().find_map(|c| match c {
            HostCommand::Request { method, payload }
                if method == "com.superlogical.terminal.input" =>
            {
                Some(payload)
            }
            _ => None,
        });
        rt.state.window_focus(true);
        if interrupt == "restarted" {
            assert!(posted.is_none());
            assert!(
                rt.state
                    .notices
                    .iter()
                    .any(|n| n.sticky && n.text.contains("Nothing was submitted"))
            );
            assert!(rt.state.voice.keeps());
            let kept = rt.state.notices.last().unwrap().id;
            rt.state.close_notice(kept);
        } else {
            assert!(rt.state.last_terminal_input.is_some());
            let payload = posted.expect("input");
            assert_eq!(payload["block_id"], "block:a");
            assert_eq!(payload["args"]["parts"][1]["key"], "enter");
        }
    }

    // What the agent can't take now stays for the next one, also when the transfer fails.
    rt.state.notices.clear();
    let uploaded = |rx: &flume::Receiver<HostCommand>| {
        rx.try_iter()
            .find(|c| matches!(c, HostCommand::Upload { .. }))
    };
    let model = &mut rt.state.hosts[0].model;
    model.foreground.insert("block:a".into(), vec![132]);
    ctrl_shift(&mut rt, 'y');
    assert!(rt.state.voice.recording());
    rt.state.hosts[0].model.connected = false;
    ctrl_shift(&mut rt, 'y');
    assert!(uploaded(&rx).is_none() && rt.state.voice.keeps());
    ctrl_shift(&mut rt, 'y');
    assert!(uploaded(&rx).is_none() && rt.state.voice.keeps());
    rt.state.hosts[0].model.connected = true;
    ctrl_shift(&mut rt, 'y');
    let failed = uploaded(&rx);
    assert!(failed.is_some() && !rt.state.voice.keeps());
    drop(failed);
    assert!(rt.state.check_voice_note());
    assert!(rt.state.voice.keeps());
    let kept = rt.state.notices.last().unwrap().id;
    rt.state.close_notice(kept);
    assert!(!rt.state.voice.keeps() && !rt.state.check_voice_note());

    // A recorder that ends by itself says so until he closes it or records again.
    let folder = tempfile::tempdir().unwrap();
    let config = folder.path().join("voice.json");
    let settings = folder.path().join("workspace.json");
    std::fs::write(&config, r#"{"note": "", "recorder": "broken"}"#).unwrap();
    rt.state.spoken = crate::app::spoken::Spoken::start(&settings);
    ctrl_shift(&mut rt, 'y');
    rt.frame(0.);
    assert!(!rt.state.voice.recording());
    rt.frame(0.);
    assert!(has(&rt, "voice-lost"));
    rt.state.spoken = Default::default();
    ctrl_shift(&mut rt, 'y');
    assert!(rt.state.voice.recording() && rt.state.lost_voice_note().is_none());
    press(&mut rt, Key::Escape);

    // Any other agent gets what he tells it in voice.json, and a shell never does.
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("voice.json"), r#"{"note": "Read it."}"#).unwrap();
    rt.state.spoken = crate::app::spoken::Spoken::start(&folder.path().join("workspace.json"));
    for program in ["zsh", "claude"] {
        let programs = &mut rt.state.hosts[0].model.programs;
        programs.insert("block:a".into(), program.into());
        ctrl_shift(&mut rt, 'y');
        assert_eq!(rt.state.voice.recording(), program == "claude");
    }
    ctrl_shift(&mut rt, 'y');
    let note = |rt: &mut Runtime<Workspace>| {
        let upload = rx.try_iter().find_map(|c| match c {
            HostCommand::Upload { on_paste, .. } => on_paste,
            _ => None,
        });
        upload.expect("upload")();
        rt.frame(0.);
        let sent = rx.try_iter().find_map(|c| match c {
            HostCommand::Request { payload, .. } => payload["args"]["parts"][0]["paste"]
                .as_str()
                .map(String::from),
            _ => None,
        });
        sent.expect("note")
    };
    assert_eq!(note(&mut rt), "Read it.");
    // In Antigravity, only a Gemini model takes sound.
    let model = &mut rt.state.hosts[0].model;
    model.programs.insert("block:a".into(), "agy".into());
    model.foreground.insert("block:a".into(), vec![132]);
    for (model, listens) in [("neon", true), ("helium", true), ("sonnet", false)] {
        model_fact(&mut rt.state, model);
        ctrl_shift(&mut rt, 'y');
        ctrl_shift(&mut rt, 'y');
        assert_eq!(note(&mut rt).contains("read_file"), listens, "{model}");
    }
}
