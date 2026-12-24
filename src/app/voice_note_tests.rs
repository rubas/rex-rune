use super::*;
use pane_verb_tests::rect;
use rex_rune::connection::activity::StatusRecord;

/// A tab whose pane "block:a" runs an agent that listens.
fn agent(size: (f32, f32), recorder: &str) -> (Runtime<Workspace>, flume::Receiver<HostCommand>) {
    let (mut ws, rx) = tabbed_workspace("single");
    ws.spoken = recorder_named(recorder);
    let app = rune::App::new(AppSpec {
        fonts: rune_theme_opencode::FONTS,
        families: crate::app::fonts::TEST_FAMILIES,
        on_key: Some(crate::app::input::on_window_key),
        ..AppSpec::new("Rex", size, placeholder, view)
    });
    ws.handle = app.handle();
    let tx = ws.hosts[0].connection.commands.clone();
    live_terminal(&mut ws, "block:a", &tx);
    let model = &mut ws.hosts[0].model;
    model.protocol.api_revision = Some(37);
    model.foreground.insert("block:a".into(), vec![132]);
    model.programs.insert("block:a".into(), "codex".into());
    model_fact(&mut ws, "astra");
    ws.viewport = [size.0, size.1];
    let mut rt = app
        .init(move || ws)
        .headless_runtime(size, Env::new(true, 1.));
    rt.frame(0.);
    rt.frame(1.);
    (rt, rx)
}

fn recorder_named(recorder: &str) -> crate::app::spoken::Spoken {
    let folder = tempfile::tempdir().unwrap();
    let config = serde_json::json!({"note": "", "recorder": recorder});
    std::fs::write(folder.path().join("voice.json"), config.to_string()).unwrap();
    crate::app::spoken::Spoken::start(&folder.path().join("workspace.json"))
}

fn model_fact(ws: &mut Workspace, name: &str) {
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
}

fn uploads(rx: &flume::Receiver<HostCommand>) -> usize {
    rx.try_iter()
        .filter(|c| matches!(c, HostCommand::Upload { .. }))
        .count()
}

#[test]
fn another_recording_neither_sends_nor_drops_the_one_for_a_terminal() {
    if !crate::app::platform::voice::SUPPORTED {
        return;
    }
    let (mut rt, rx) = agent((1024., 700.), "ffmpeg");
    ctrl_shift(&mut rt, 'm');
    let says = "We’re still recording for “server”. Send or cancel that note first.";
    // The microphone in Answer Stack.
    rt.update(|s, tx| s.switch_recording(tx));
    assert!(rt.state.notices.iter().any(|n| n.text == says));
    // The one in Open project, whose shortcut is the task's.
    rt.update(|s, tx| {
        s.open_projects();
        s.switch_recording(tx);
    });
    assert_eq!(
        rt.state.panel.as_ref().unwrap().error.as_deref(),
        Some(says)
    );
    ctrl_shift(&mut rt, 'm');
    assert!(rt.state.voice.recording() && !rt.state.records());
    assert_eq!(uploads(&rx), 0);
    rt.update(|s, tx| s.close_panel(tx));
    ctrl_shift(&mut rt, 'm');
    assert!(!rt.state.voice.recording());
    assert_eq!(uploads(&rx), 1);
}

/// Opens Answer Stack on the tab "dev", whose agent asks which way to go.
fn answer(rt: &mut Runtime<Workspace>) {
    rt.poll = Some(crate::app::poll);
    question_card_tests::wake(rt, |s| {
        question_card_tests::asks(s, 0, "block:b", "Which way?", &["Left", "Right"]);
    });
    rt.update(|s, tx| {
        let panes = s.waiting_panes(std::time::Instant::now());
        s.open_round(&panes, 0, tx);
    });
    question_card_tests::settle(rt);
    // It takes no key in its first moment.
    std::thread::sleep(std::time::Duration::from_millis(400));
}

#[test]
fn in_answer_stack_the_shortcut_does_what_the_microphone_does() {
    if !crate::app::platform::voice::SUPPORTED {
        return;
    }
    let (mut rt, rx) = agent((1280., 800.), "ffmpeg");
    ctrl_shift(&mut rt, 'm');
    answer(&mut rt);
    question_card_tests::write(&mut rt, "Go on");
    assert!(has(&rt, "reply-voice") && has(&rt, "voice-bar"));
    ctrl_shift(&mut rt, 'm');
    let says = "We’re still recording for “server”. Send or cancel that note first.";
    assert!(rt.state.notices.iter().any(|n| n.text == says));
    assert!(rt.state.voice.recording() && !rt.state.records());
    assert_eq!(uploads(&rx), 0);

    // Without a microphone it's for the terminal's note, as everywhere else.
    rt.update(|s, _| s.spoken = Default::default());
    question_card_tests::settle(&mut rt);
    assert!(!has(&rt, "reply-voice"));
    ctrl_shift(&mut rt, 'm');
    assert!(!rt.state.voice.recording());
    assert_eq!(uploads(&rx), 1);
}

#[test]
fn a_note_on_its_way_leaves_the_shortcut_to_the_next_recording() {
    if !crate::app::platform::voice::SUPPORTED {
        return;
    }
    let (mut rt, _rx) = agent((1280., 800.), "slow");
    ctrl_shift(&mut rt, 'm');
    ctrl_shift(&mut rt, 'm');
    ctrl_shift(&mut rt, 'm');
    assert!(!has(&rt, "voice-bar"), "the first one still ends");
    let says = "Sending your voice note…";
    assert!(rt.state.notices.iter().any(|n| n.text == says));
    answer(&mut rt);
    click(&mut rt, "reply-voice");
    assert!(rt.state.records());
    ctrl_shift(&mut rt, 'm');
    assert!(!rt.state.records());
    assert!(rt.state.voice.recording());
}

#[test]
fn any_new_recording_clears_an_old_failure() {
    if !crate::app::platform::voice::SUPPORTED {
        return;
    }
    let (mut rt, _rx) = agent((1280., 800.), "empty");
    ctrl_shift(&mut rt, 'm');
    ctrl_shift(&mut rt, 'm');
    assert!(rt.state.lost_voice_note().is_some());
    answer(&mut rt);
    assert!(has(&rt, "voice-lost"));
    click(&mut rt, "reply-voice");
    assert!(rt.state.records() && rt.state.lost_voice_note().is_none());
}

#[test]
fn copy_mode_starts_no_note_but_sends_one() {
    if !crate::app::platform::voice::SUPPORTED {
        return;
    }
    let (mut rt, rx) = agent((1024., 700.), "ffmpeg");
    let tx = rt.state.hosts[0].connection.commands.clone();
    pane_verb_tests::framed_terminal(&mut rt.state, "block:a", &tx, b"prompt");
    let target = crate::app::overlay::Target {
        host: rt.state.hosts[0].id,
        session: "s".into(),
        window: "split".into(),
    };
    for preview in [true, false] {
        ctrl_shift(&mut rt, 'm');
        rt.update(|s, tx| {
            s.enter_copy_mode(tx);
            if preview {
                s.open_quick_preview(target.clone(), tx);
            }
        });
        rt.frame(1.);
        assert!(rt.state.in_copy_mode() && rt.state.voice.recording());
        ctrl_shift(&mut rt, 'm');
        assert!(!rt.state.voice.recording());
        assert_eq!(uploads(&rx), 1);
        rt.update(|s, tx| {
            s.close_overlay(tx);
            s.voice = Default::default();
        });
        ctrl_shift(&mut rt, 'm');
        assert!(rt.state.in_copy_mode() && !rt.state.voice.recording());
        rt.update(|s, _| s.exit_copy_mode());
    }
}

#[test]
fn nothing_cancels_a_note_that_he_sent() {
    if !crate::app::platform::voice::SUPPORTED {
        return;
    }
    let (mut rt, _rx) = agent((1024., 700.), "slow");
    ctrl_shift(&mut rt, 'm');
    rt.frame(1.);
    click(&mut rt, "voice-send");
    rt.frame(0.);
    rt.frame(1.);
    assert!(!has(&rt, "voice-bar"));
    press(&mut rt, Key::Escape);
    assert!(rt.state.voice.recording(), "Esc is not for it");
    rt.update(|s, _| s.cancel_voice_note());
    assert!(rt.state.voice.recording());
}

#[test]
fn the_shortcut_sends_from_quick_preview_and_from_a_dialog() {
    if !crate::app::platform::voice::SUPPORTED {
        return;
    }
    let (mut rt, rx) = agent((1024., 700.), "ffmpeg");
    let (keys, terminal) = flume::unbounded();
    live_terminal(&mut rt.state, "block:b", &keys);
    let target = crate::app::overlay::Target {
        host: rt.state.hosts[0].id,
        session: "s".into(),
        window: "split".into(),
    };
    for covers in ["preview", "settings"] {
        ctrl_shift(&mut rt, 'm');
        assert!(rt.state.voice.recording());
        rt.update(|s, tx| match covers {
            "preview" => s.open_quick_preview(target.clone(), tx),
            _ => s.open_section(crate::app::panel::SettingsSection::Terminal),
        });
        rt.frame(1.);
        assert_eq!(rt.state.is_quick_preview_open(), covers == "preview");
        ctrl_shift(&mut rt, 'm');
        assert!(!rt.state.voice.recording(), "{covers}");
        assert_eq!(uploads(&rx), 1);
        assert!(terminal.is_empty(), "no key for the terminal in front");
        rt.update(|s, tx| {
            s.close_overlay(tx);
            s.close_panel(tx);
            s.voice = Default::default();
        });
        rt.frame(1.);
    }
}

#[test]
fn a_narrow_bar_shows_the_mark_and_the_wave() {
    if !crate::app::platform::voice::SUPPORTED {
        return;
    }
    for (width, bar) in [(352., 340.), (400., 388.), (480., 468.)] {
        let (mut rt, _rx) = agent((width, 480.), "ffmpeg");
        ctrl_shift(&mut rt, 'm');
        rt.frame(1.);
        let [x, _, w, _] = rect(&rt, "voice-bar");
        assert_eq!(w, bar);
        assert!(has(&rt, "voice-mark"));
        let wave = rect(&rt, "voice-wave");
        assert!(wave[2] >= 40. && wave[0] + wave[2] < x + w, "{wave:?}");
        for button in ["voice-send", "voice-cancel"] {
            let [bx, _, bw, _] = rect(&rt, button);
            assert!(bx > x && bx + bw < x + w);
        }
    }
}

#[test]
fn a_failure_behind_a_dialog_stays_until_he_closes_it() {
    if !crate::app::platform::voice::SUPPORTED {
        return;
    }
    let (mut rt, _rx) = agent((1024., 700.), "empty");
    ctrl_shift(&mut rt, 'm');
    rt.update(|s, _| {
        s.open_projects();
        s.finish_voice_note();
    });
    rt.frame(0.);
    let says =
        "We couldn’t record your voice note for server. Nothing was sent. Check your microphone.";
    assert_eq!(
        rt.state.panel.as_ref().unwrap().error.as_deref(),
        Some(says)
    );
    rt.update(|s, tx| s.close_panel(tx));
    rt.frame(1.);
    assert_eq!(rt.state.lost_voice_note(), Some(says));
    click(&mut rt, "voice-lost-close");
    assert!(rt.state.lost_voice_note().is_none());
}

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
    let (mut rt, rx) = agent((1024., 700.), "ffmpeg");
    rt.state.spoken = Default::default();
    let programs = &mut rt.state.hosts[0].model.programs;
    programs.insert("block:a".into(), "zsh".into());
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
    rt.state.spoken = recorder_named("broken");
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

/// Films the bar: REX_WAVE names a file with a level per line.
#[test]
#[ignore]
fn voice_bar_draw() {
    use std::time::{Duration, Instant};
    let Some(mut camera) = pane_verb_tests::Camera::new() else {
        return;
    };
    let text = std::fs::read_to_string(std::env::var("REX_WAVE").unwrap()).unwrap();
    let levels: Vec<f32> = text.lines().filter_map(|l| l.parse().ok()).collect();
    let screen = std::fs::read(std::env::var("REX_SCREEN").unwrap()).unwrap();
    let (mut ws, rx) = tabbed_workspace("single");
    ws.spoken = recorder_named("ffmpeg");
    let size = (1100., 700.);
    let app = rune::App::new(AppSpec {
        fonts: rune_theme_opencode::FONTS,
        families: crate::app::fonts::TEST_FAMILIES,
        on_key: Some(crate::app::input::on_window_key),
        ..AppSpec::new("Rex", size, placeholder, view)
    });
    ws.handle = app.handle();
    let tx = ws.hosts[0].connection.commands.clone();
    ws.settings.chrome_theme = rex_rune::settings::ChromeTheme::GruvboxDark;
    let mut harness = super::copy_mode_tests::Harness::new(88, 34, "block:a", &screen);
    harness.attach(&mut ws, &tx);
    let model = &mut ws.hosts[0].model;
    model.protocol.api_revision = Some(37);
    model.foreground.insert("block:a".into(), vec![132]);
    model.programs.insert("block:a".into(), "codex".into());
    model_fact(&mut ws, "astra");
    ws.viewport = [size.0, size.1];
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    let mut rt = app
        .init(move || ws)
        .headless_runtime(size, Env::new(true, 2.));
    rt.frame(0.);
    rt.frame(1.);
    let start = Instant::now();
    let now = &crate::app::voice_level::NOW;
    now.set(Some(start));
    ctrl_shift(&mut rt, 'm');
    assert!(rt.state.voice.recording());
    let mut sent = 0;
    for frame in 0..levels.len() - 6 {
        let at = Duration::from_secs_f32(frame as f32 / 60.);
        now.set(Some(start + at));
        let level = rt.state.level_mut().unwrap();
        // In bursts of 21 ms, as FFmpeg hands them over.
        let come = ((at.as_secs_f32() / 0.0213).floor() * 0.0213 * 60.) as usize;
        while sent < come {
            level.push_at(levels[sent], start + at);
            sent += 1;
        }
        level.draw();
        rt.update(|_, _| ());
        rt.frame(1. / 60.);
        camera.snap(&mut rt, &format!("f{frame:04}"));
    }
    now.set(None);
    drop(rx);
}
