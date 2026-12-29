//! The microphone at the foot of the sidebar. The recorder of the tests hands over a fixture once it
//! ends.
use super::*;
use crate::app::{spoken::Spoken, theme, voice_task::VoiceTask};
use rex_rune::{drops, settings::interface::SidebarMode};

const BUTTON: &str = "voice-task";

/// The list by state. `script` gets the folder of a recording as `$1`.
fn speaking(size: (f32, f32), scale: f32, script: &str) -> (Runtime<Workspace>, tempfile::TempDir) {
    let (mut ws, _rx) = drawn_terminals();
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path().join("workspace.json");
    let command = json!({"command": ["sh", "-c", script, "sh"]});
    std::fs::write(folder.path().join("drop.json"), command.to_string()).unwrap();
    let recorder = json!({"note": "", "recorder": "ffmpeg"});
    std::fs::write(folder.path().join("voice.json"), recorder.to_string()).unwrap();
    ws.spoken = Spoken::start(&settings);
    ws.voice_task = VoiceTask::start(&settings);
    ws.drops = folder.path().join("drops");
    ws.settings.hosts[0].icon = Some("laptop".into());
    ws.settings.hosts[1].icon = Some("server".into());
    ws.viewport = [size.0, size.1];
    let app = rune::App::new(AppSpec {
        fonts: rune_theme_opencode::FONTS,
        families: crate::app::fonts::TEST_FAMILIES,
        on_key: Some(crate::app::input::on_window_key),
        ..AppSpec::new("Rex", size, placeholder, crate::app::view)
    });
    ws.handle = app.handle();
    let mut rt = app
        .init(move || ws)
        .headless_runtime(size, Env::new(true, scale));
    rt.poll = Some(crate::app::poll);
    settle(&mut rt);
    (rt, folder)
}

fn until(rt: &mut Runtime<Workspace>, met: impl Fn(&Workspace) -> bool) {
    let start = Instant::now();
    while !met(&rt.state) {
        assert!(start.elapsed() < Duration::from_secs(10), "it never came");
        std::thread::sleep(Duration::from_millis(5));
        settle(rt);
    }
}

fn says(s: &Workspace, words: &str) -> bool {
    s.notices.iter().any(|n| n.text.contains(words))
}

fn saved(folder: &tempfile::TempDir) -> usize {
    std::fs::read_dir(folder.path().join("drops")).map_or(0, |saved| saved.count())
}

#[test]
fn two_clicks_hand_a_spoken_task_over_and_the_notice_stays_until_it_runs() {
    let script = r#"cp "$1/note.mp3" "$1/../../heard""#;
    let (mut rt, folder) = speaking((1024., 700.), 1., script);
    click(&mut rt, BUTTON);
    settle(&mut rt);
    assert!(has(&rt, "voice-bar") && saved(&folder) == 0);
    click(&mut rt, BUTTON);
    settle(&mut rt);
    assert!(!has(&rt, "voice-bar") && says(&rt.state, "Sorting it out"));
    let heard = folder.path().join("heard");
    until(&mut rt, |_| heard.exists());
    assert_eq!(std::fs::read(heard).unwrap(), b"ID3 test fixture");
    assert!(says(&rt.state, "Sorting it out"));
    rt.update(|s, _| {
        let block = s.terminals(1, Instant::now())[0].blocks[0].clone();
        report(s, 1, &block, fact("voice", "1", 7));
    });
    settle(&mut rt);
    assert!(rt.state.notices.is_empty());
}

#[test]
fn a_recording_that_was_not_taken_goes_again_with_a_click() {
    let script = r#"echo "$1" >> "$1/../../asked"; [ -e "$1/../../up" ]"#;
    let (mut rt, folder) = speaking((1024., 700.), 1., script);
    click(&mut rt, BUTTON);
    click(&mut rt, BUTTON);
    until(&mut rt, |s| says(s, "didn’t go through"));
    assert!(!says(&rt.state, "Sorting it out"));
    // Newer notices don't lose it.
    rt.update(|s, _| (0..4).for_each(|n| s.notify(format!("Error {n}"))));
    settle(&mut rt);
    assert!(says(&rt.state, "didn’t go through"));

    std::fs::write(folder.path().join("up"), "").unwrap();
    click(&mut rt, BUTTON);
    settle(&mut rt);
    assert!(!has(&rt, "voice-bar") && says(&rt.state, "Sorting it out"));
    let asked = || std::fs::read_to_string(folder.path().join("asked")).unwrap();
    until(&mut rt, |_| asked().lines().count() == 2);
    let asked = asked();
    let folders: Vec<_> = asked.lines().collect();
    assert_eq!(folders[0], folders[1]);
}

#[test]
fn a_second_recording_that_was_not_taken_keeps_the_first() {
    let script = r#"echo "$1" >> "$1/../../asked"; [ -e "$1/../../up" ]"#;
    let (mut rt, folder) = speaking((1024., 700.), 1., script);
    let asked = || {
        let asked = std::fs::read_to_string(folder.path().join("asked")).unwrap_or_default();
        asked.lines().map(String::from).collect::<Vec<_>>()
    };
    let first = drops::save(&rt.state.drops, b"ID3 first").unwrap();
    click(&mut rt, BUTTON);
    // The first one comes back while he speaks the second.
    rt.update(|s, _| s.keep_voice_task(vec![first.clone()]));
    click(&mut rt, BUTTON);
    until(&mut rt, |s| {
        asked().len() == 1 && !says(s, "Sorting it out")
    });
    assert_eq!(rt.state.notices.len(), 1);
    std::fs::write(folder.path().join("up"), "").unwrap();
    click(&mut rt, BUTTON);
    until(&mut rt, |_| asked().len() == 3);
    assert!(asked()[1..].contains(&first.display().to_string()));
}

#[test]
fn closing_the_notice_of_a_recording_that_was_not_taken_drops_it() {
    let (mut rt, folder) = speaking((1024., 700.), 1., "exit 1");
    click(&mut rt, BUTTON);
    click(&mut rt, BUTTON);
    until(&mut rt, |s| says(s, "didn’t go through"));
    let id = rt.state.notices[0].id;
    rt.update(|s, _| s.close_notice(id));
    settle(&mut rt);
    assert!(rt.state.notices.is_empty() && saved(&folder) == 0);
    click(&mut rt, BUTTON);
    settle(&mut rt);
    assert!(has(&rt, "voice-bar"));
}

#[test]
fn escape_and_discard_cancel() {
    let (mut rt, folder) = speaking((1024., 700.), 1., "exit 0");
    click(&mut rt, BUTTON);
    settle(&mut rt);
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(!has(&rt, "voice-bar"));
    click(&mut rt, BUTTON);
    settle(&mut rt);
    click(&mut rt, "voice-discard");
    settle(&mut rt);
    assert!(!has(&rt, "voice-bar"));
    assert!(rt.state.notices.is_empty() && saved(&folder) == 0);
}

#[test]
fn one_recording_runs_at_a_time() {
    let (mut rt, folder) = speaking((1024., 700.), 1., "exit 0");
    click(&mut rt, BUTTON);
    rt.update(|s, tx| s.toggle_voice_note(tx));
    settle(&mut rt);
    assert!(says(&rt.state, "still recording for “New task”"));
    assert!(has(&rt, "voice-bar") && saved(&folder) == 0);
}

#[test]
fn without_a_command_there_is_no_button() {
    let (mut rt, _folder) = speaking((1024., 700.), 1., "exit 0");
    rt.update(|s, _| s.voice_task = Default::default());
    settle(&mut rt);
    assert!(!has(&rt, BUTTON));
    rt.update(|s, _| s.toggle_voice_task());
    settle(&mut rt);
    assert!(says(&rt.state, "drop.json") && !has(&rt, "voice-bar"));
}

/// The servers stay in the middle of the foot, and every list has the button.
#[test]
fn the_button_is_in_every_sidebar() {
    let (mut rt, _folder) = speaking((1024., 700.), 1., "exit 0");
    let id = rt.state.hosts[0].id.0;
    let server = |rt: &Runtime<Workspace>| {
        super::super::pane_verb_tests::rect(rt, &format!("open-projects:{id}"))
    };
    let beside = server(&rt);
    let task = std::mem::take(&mut rt.state.voice_task);
    settle(&mut rt);
    assert_eq!(server(&rt), beside);
    rt.state.voice_task = task;
    rt.update(|s, _| s.set_tab_position(TabPosition::Sidebar));
    for mode in [SidebarMode::Focus, SidebarMode::default()] {
        rt.update(|s, _| s.settings.interface.sidebar_mode = mode);
        settle(&mut rt);
        assert!(has(&rt, BUTTON));
    }
}

/// Run alone with REX_TEST_SNAP_DIR.
#[test]
fn voice_task_draw() {
    let Some(mut camera) = super::super::pane_verb_tests::Camera::new() else {
        return;
    };
    let fonts = crate::app::fonts::load("IBM Plex Mono", &[]);
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    for light in [false, true] {
        let (mut ws, _rx) = drawn_terminals();
        ws.settings.hosts[0].icon = Some("laptop".into());
        ws.settings.hosts[1].icon = Some("server".into());
        if light {
            ws.chrome.palette = theme::palette_of(&rex_rune::chrome_theme::ChromeTheme::from_id(
                "catppuccin_latte",
            ));
        }
        let size = (1180., 760.);
        ws.viewport = [size.0, size.1];
        let system = rune::text::TextSystem::new(fonts.files, fonts.families);
        let mut rt = Runtime::with_text(ws, crate::app::view, size, Env::new(!light, 2.), system);
        rt.poll = Some(crate::app::poll);
        let name = |what: &str| format!("voice-task-{what}{}", if light { "-light" } else { "" });
        settle(&mut rt);
        camera.snap(&mut rt, &name("before"));
        let folder = tempfile::tempdir().unwrap();
        let command = json!({"command": ["true"]}).to_string();
        std::fs::write(folder.path().join("drop.json"), command).unwrap();
        let settings = folder.path().join("workspace.json");
        rt.update(|s, _| s.voice_task = VoiceTask::start(&settings));
        settle(&mut rt);
        camera.snap(&mut rt, &name("idle"));
        let [x, y, w, h] = super::super::pane_verb_tests::rect(&rt, BUTTON);
        rt.pointer_move(x + w / 2., y + h / 2.);
        rt.frame(20.);
        rt.frame(22.);
        camera.snap(&mut rt, &name("hover"));
        rt.pointer_move(600., 300.);
        rt.update(|s, _| {
            s.toggle_voice_task();
            let level = s.voice_task.hears(1).unwrap();
            for i in 0..400 {
                let word = (i as f32 * 0.09).sin() * (i as f32 * 0.31).cos();
                level.push(-30. + 14. * word);
            }
        });
        settle(&mut rt);
        camera.snap(&mut rt, &name("records"));
        rt.update(|s, _| {
            s.cancel_voice_task();
            s.push_sticky_notice(
                "Got your note. Sorting it out…",
                crate::app::workspace::NoticeTone::Info,
            );
        });
        settle(&mut rt);
        camera.snap(&mut rt, &name("sorts"));
        rt.update(|s, _| {
            s.notices.clear();
            s.set_tab_position(TabPosition::Sidebar);
        });
        settle(&mut rt);
        camera.snap(&mut rt, &name("sidebar"));
        std::fs::remove_file(&rt.state.settings_path).ok();
    }
}
