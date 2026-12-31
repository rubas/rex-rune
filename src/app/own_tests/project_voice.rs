//! Voice notes as the task of a new agent. The recorder of the tests hands over a fixture once it
//! ends.
use super::*;

const NOTE: &str = "Read them.";

/// The chooser on "build-server", whose agents take a voice note. `note` is that of voice.json.
fn speaking(note: Option<&str>) -> (Runtime<Workspace>, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx) = projects();
    let folder = tempfile::tempdir().unwrap();
    if let Some(note) = note {
        let config = json!({ "note": note });
        std::fs::write(folder.path().join("voice.json"), config.to_string()).unwrap();
    }
    // The fixture's server names no shortcuts.
    let map = crate::app::actions::resolve(&Default::default());
    for host in &mut ws.hosts {
        let keymap = host.model.keymap.as_mut().unwrap();
        std::sync::Arc::make_mut(keymap).resolved = map.clone();
    }
    ws.local_keymap = map;
    ws.spoken = crate::app::spoken::Spoken::start(&folder.path().join("workspace.json"));
    let app = rune::App::new(AppSpec {
        fonts: rune_theme_opencode::FONTS,
        families: crate::app::fonts::TEST_FAMILIES,
        on_key: Some(crate::app::input::on_window_key),
        ..AppSpec::new("Rex", (1024., 700.), placeholder, crate::app::view)
    });
    ws.handle = app.handle();
    let mut rt = app
        .init(move || ws)
        .headless_runtime((1024., 700.), Env::new(true, 1.));
    rt.poll = Some(crate::app::poll);
    settle(&mut rt);
    rt.update(|s, _| s.open_projects());
    let paths = ["team/editor", "team/search"];
    let all = [Agent::Codex, Agent::Claude, Agent::Agy];
    let catalogs = [false, true].map(|voice_notes| Catalog {
        voice_notes,
        prepare: true,
        ..catalog(&paths, &all, true)
    });
    list(&mut rt, &rx, catalogs);
    (rt, rx)
}

#[test]
fn spoken_task_draw() {
    let Some(mut camera) = Camera::new() else {
        return;
    };
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    for (size, light) in [((1120., 720.), false), ((640., 480.), true)] {
        let (mut ws, rx) = projects();
        for (host, icon) in ws.settings.hosts.iter_mut().zip(["laptop", "server"]) {
            host.icon = Some(icon.into());
        }
        ws.settings.pinned_projects.clear();
        if light {
            ws.chrome.palette = crate::app::theme::palette_of(
                &rex_rune::chrome_theme::ChromeTheme::from_id("catppuccin_latte"),
            );
        }
        ws.viewport = [size.0, size.1];
        let mut rt = studio(ws, size, Env::new(!light, 1.), true);
        settle(&mut rt);
        rt.update(|s, _| s.open_projects());
        let all = [Agent::Codex, Agent::Claude, Agent::Agy];
        let mut here = catalog(
            &["studio/docs", "team/editor", "team/phone", "team/search"],
            &all,
            true,
        );
        here.origins = [("team/phone".into(), ORIGIN.into())].into();
        let there = Catalog {
            clone: true,
            voice_notes: true,
            ..catalog(&["studio/docs", "team/editor", "team/search"], &all, true)
        };
        list(&mut rt, &rx, [here, there]);
        let mut snap = |rt: &mut Runtime<Workspace>, name: &str| {
            settle(rt);
            camera.snap(rt, &format!("{name}{}", if light { "-small" } else { "" }));
        };
        click(&mut rt, "project:team/phone");
        press(&mut rt, Key::Tab);
        snap(&mut rt, "clone");
        click(&mut rt, "project-host");
        snap(&mut rt, "clone-servers");
        press(&mut rt, Key::Escape);
        rt.update(|s, tx| s.toggle_spoken_task(tx));
        snap(&mut rt, "recording");
        press(&mut rt, Key::Escape);
        rt.update(|s, _| {
            let about = s.about_task().unwrap();
            for seconds in [42, 7] {
                let length = std::time::Duration::from_secs(seconds);
                s.spoken.keep(about.clone(), length);
            }
        });
        snap(&mut rt, "spoken");
        rt.ime(rune::Ime::Commit("Start with the settings page.".into()));
        snap(&mut rt, "spoken-and-typed");
    }
}

fn space(rt: &mut Runtime<Workspace>) {
    press(rt, Key::Text(" ".into()));
    settle(rt);
}

fn shortcut(rt: &mut Runtime<Workspace>) {
    rt.key(KeyEvent {
        key: Key::Command('m'),
        mods: Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        },
    });
    settle(rt);
}

fn projects_sent(rx: &flume::Receiver<HostCommand>) -> Vec<Request> {
    let sent = rx.try_iter().filter_map(|c| match c {
        HostCommand::Project { request, .. } => Some(*request),
        _ => None,
    });
    sent.filter(|r| !matches!(r, Request::Prepare(_))).collect()
}

/// Takes the recordings, which nothing else may come with, and answers with a path for each.
fn upload(rt: &mut Runtime<Workspace>, rx: &flume::Receiver<HostCommand>) -> usize {
    let mut sent = projects_sent(rx);
    let Some(Request::VoiceNotes { sounds, reply }) = sent.pop() else {
        panic!("no voice notes")
    };
    assert!(sent.is_empty(), "the start waits for the files");
    assert!(sounds.iter().all(|s| s.as_ref() == b"ID3 test fixture"));
    let paths = (1..=sounds.len()).map(|i| format!("/notes/{i}.mp3"));
    reply.send(Ok(paths.collect())).unwrap();
    settle(rt);
    sounds.len()
}

type Started = flume::Sender<projects::Reply<projects::Opened>>;

fn started(rx: &flume::Receiver<HostCommand>) -> (String, Started) {
    match projects_sent(rx).pop() {
        Some(Request::Start { task, reply, .. }) => (task, reply),
        _ => panic!("no start"),
    }
}

fn notes(rt: &Runtime<Workspace>) -> usize {
    keys(rt, "voice-note:").len()
}

#[test]
fn a_spoken_task_goes_to_the_agent_as_the_recording_itself() {
    let (mut rt, rx) = speaking(None);
    choose_model(&mut rt, "6.3 astra");
    space(&mut rt);
    assert!(rt.state.records());
    let prepared = rx[1].try_iter().any(|c| match c {
        HostCommand::Project { request, .. } => matches!(*request, Request::Prepare(_)),
        _ => false,
    });
    assert!(prepared, "the fetch begins while he speaks");
    // The end of the recording starts the agent.
    space(&mut rt);
    assert!(!rt.state.records());
    assert_eq!(notes(&rt), 1);
    assert_eq!(rt.state.task_text(), "");
    assert_eq!(upload(&mut rt, &rx[1]), 1);
    let (task, reply) = started(&rx[1]);
    assert_eq!(
        task,
        "Voice note 1: /notes/1.mp3\n\nThe voice notes are the MP3 files named above, in that \
         order. Listen to each with functions.exec audio() (audio/mpeg, base64 without \
         whitespace). Follow them directly without transcribing."
    );
    // A failed start keeps the recording for the next Enter.
    reply.send(Err("Fetch failed".into())).unwrap();
    settle(&mut rt);
    assert_eq!(element_text(&rt, "project-error"), ["Fetch failed"]);
    assert_eq!(notes(&rt), 1);
    press(&mut rt, Key::Enter);
    assert_eq!(upload(&mut rt, &rx[1]), 1);
    let (_, reply) = started(&rx[1]);
    reply
        .send(Ok(projects::Opened {
            session_id: "new".into(),
            window_id: "tab".into(),
            warning: None,
        }))
        .unwrap();
    settle(&mut rt);
    rt.update(|s, tx| {
        s.close_panel(tx);
        s.project_launch = None;
        s.open_projects();
    });
    settle(&mut rt);
    assert_eq!(notes(&rt), 0);
}

#[test]
fn a_voice_note_goes_along_with_typed_words_for_any_agent_that_he_tells_what_to_do() {
    let (mut rt, rx) = speaking(Some(NOTE));
    choose_model(&mut rt, "opus");
    rt.ime(rune::Ime::Commit("Dim the lights".into()));
    // With words in the field, the space bar types.
    rt.ime(rune::Ime::Commit(" ".into()));
    assert!(!rt.state.records());
    shortcut(&mut rt);
    shortcut(&mut rt);
    assert_eq!(upload(&mut rt, &rx[1]), 1);
    let (_, reply) = started(&rx[1]);
    reply.send(Err("Fetch failed".into())).unwrap();
    settle(&mut rt);
    // What he says after a failed start goes along with what he said before.
    shortcut(&mut rt);
    shortcut(&mut rt);
    assert_eq!(upload(&mut rt, &rx[1]), 2);
    let (task, _) = started(&rx[1]);
    assert_eq!(
        task,
        "Dim the lights\n\nVoice note 1: /notes/1.mp3\nVoice note 2: /notes/2.mp3\n\nRead them."
    );
}

#[test]
fn escape_drops_what_he_records_and_every_other_end_starts_the_agent() {
    let (mut rt, rx) = speaking(Some(NOTE));
    // From the search, the task gets the keyboard.
    shortcut(&mut rt);
    assert!(rt.state.records() && focused(&rt).unwrap().contains("project-task"));
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(!rt.state.records() && has(&rt, "project-task"));
    assert_eq!(notes(&rt), 0);
    assert!(projects_sent(&rx[1]).is_empty());
    let ends: [fn(&mut Runtime<Workspace>); 5] = [
        space,
        shortcut,
        |rt| press(rt, Key::Enter),
        |rt| click(rt, "task-voice"),
        |rt| click(rt, "project-start"),
    ];
    for end in ends {
        shortcut(&mut rt);
        assert!(rt.state.records());
        end(&mut rt);
        settle(&mut rt);
        assert_eq!(upload(&mut rt, &rx[1]), 1);
        let (_, reply) = started(&rx[1]);
        reply.send(Err("Fetch failed".into())).unwrap();
        settle(&mut rt);
        let chip = keys(&rt, "voice-note:").remove(0);
        click(&mut rt, &chip);
        settle(&mut rt);
        assert_eq!(notes(&rt), 0);
    }
}

#[test]
fn a_recording_stays_with_its_project_until_its_agent_starts() {
    let (mut rt, rx) = speaking(Some(NOTE));
    click(&mut rt, "project:team/search");
    click(&mut rt, "project-task");
    space(&mut rt);
    // Another project ends it without a start and shows nothing of it.
    click(&mut rt, "project:team/editor");
    settle(&mut rt);
    assert!(!rt.state.records() && projects_sent(&rx[1]).is_empty());
    assert_eq!(notes(&rt), 0);
    click(&mut rt, "project:team/search");
    settle(&mut rt);
    assert_eq!(notes(&rt), 1);
    // The chooser opens on it again.
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(rt.state.panel.is_none());
    rt.update(|s, _| s.open_projects());
    settle(&mut rt);
    assert_eq!(notes(&rt), 1);
    projects_sent(&rx[1]);
    // The next task shows without it, and it's back if the start fails.
    click(&mut rt, "project-task");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    settle(&mut rt);
    assert_eq!(notes(&rt), 0);
    assert_eq!(upload(&mut rt, &rx[1]), 1);
    let (_, reply) = started(&rx[1]);
    reply.send(Err("Fetch failed".into())).unwrap();
    settle(&mut rt);
    assert_eq!(notes(&rt), 1);
}

#[test]
fn the_chooser_says_who_takes_no_voice_note() {
    let (mut rt, rx) = speaking(None);
    press(&mut rt, Key::Tab);
    rt.update(|s, _| {
        let about = s.about_task().unwrap();
        s.spoken.keep(about, std::time::Duration::from_secs(7));
    });
    choose_model(&mut rt, "opus");
    settle(&mut rt);
    let error = "Opus can’t listen to voice notes. Choose another model.";
    assert_eq!(element_text(&rt, "project-error"), [error]);
    assert!(!has(&rt, "task-voice"));
    press(&mut rt, Key::Enter);
    assert!(projects_sent(&rx[1]).is_empty());
    choose_model(&mut rt, "gemini neon");
    settle(&mut rt);
    assert!(!has(&rt, "project-error") && has(&rt, "task-voice"));
    // He sees that he records, and can stop, where he picks another that takes none.
    shortcut(&mut rt);
    choose_model(&mut rt, "opus");
    settle(&mut rt);
    assert!(rt.state.records() && has(&rt, "voice-status"));
    click(&mut rt, "task-voice");
    settle(&mut rt);
    assert!(!rt.state.records() && !has(&rt, "task-voice"));
    assert_eq!(notes(&rt), 2);
    assert!(projects_sent(&rx[1]).is_empty(), "Opus can't listen");
    switch_server(&mut rt, 0);
    let error = "laptop doesn’t accept voice notes. Choose another server.";
    assert_eq!(element_text(&rt, "project-error"), [error]);
    assert_eq!(notes(&rt), 2);
}
