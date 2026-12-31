//! The microphone in the bottom right corner and the card that it opens. The recorder of the tests
//! hands over a fixture once it ends.
use super::project_tests::{catalog, projects};
use super::*;
use crate::app::{
    platform::voice, projects::Listing, tests::voice_note_tests::recorder_named, theme,
    voice_task::VoiceTask,
};
use rex_rune::{
    connection::{keymap::Snapshot, projects::Agent},
    drops,
    keymap::Overrides,
    session_link::{LinkHost, SessionLink},
    settings::NoticePosition,
};
use std::path::PathBuf;

const BUTTON: &str = "voice-task";

struct Desk {
    rt: Runtime<Workspace>,
    folder: tempfile::TempDir,
    _rx: Vec<flume::Receiver<HostCommand>>,
}

/// The first server offers Claude Code and Codex, the second one also Antigravity.
fn offer(ws: &mut Workspace) {
    let all = [Agent::Codex, Agent::Claude, Agent::Agy];
    for (host, agents) in ws.hosts.iter_mut().zip([&all[..2], &all[..]]) {
        let catalog = catalog(&["team/editor"], agents, true);
        let epoch = host.model.connection_epoch;
        host.projects = Some((epoch, Listing::Ready(catalog.into(), None)));
    }
}

/// Dominic's shortcut, which a terminal would otherwise get.
fn bind(ws: &mut Workspace) {
    let overrides = Overrides::parse(&json!([{"keys": "ctrl+n", "action": "client.voice_task"}]));
    ws.local_keymap = crate::app::actions::resolve(&overrides);
    for host in &mut ws.hosts {
        let reply = host.model.keymap.take().unwrap().reply.clone();
        host.model.keymap = Some(std::sync::Arc::new(Snapshot {
            generation: ws.keymap_generation,
            resolved: ws.local_keymap.clone(),
            reply,
        }));
    }
    ws.settings.shortcut_file.overrides = overrides;
}

/// The list by state. `script` gets the folder of a task as `$1`.
fn desk(size: (f32, f32), script: &str) -> Desk {
    let (mut ws, rx) = projects();
    offer(&mut ws);
    bind(&mut ws);
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path().join("workspace.json");
    let command = json!({"command": ["sh", "-c", script, "sh"]});
    std::fs::write(folder.path().join("drop.json"), command.to_string()).unwrap();
    ws.voice_task = VoiceTask::start(&settings);
    ws.drops = folder.path().join("drops");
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
        .headless_runtime(size, Env::new(true, 1.));
    rt.poll = Some(crate::app::poll);
    settle(&mut rt);
    Desk {
        rt,
        folder,
        _rx: rx,
    }
}

impl Desk {
    fn new() -> Self {
        desk((1024., 700.), "exit 0")
    }

    fn click(&mut self, key: &str) {
        click(&mut self.rt, key);
        settle(&mut self.rt);
    }

    fn key(&mut self, key: Key) {
        press(&mut self.rt, key);
        settle(&mut self.rt);
    }

    fn holds(&mut self, key: Key) {
        self.rt.repeat_key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(&mut self.rt);
    }

    fn back_tab(&mut self) {
        self.rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        });
        settle(&mut self.rt);
    }

    fn shortcut(&mut self) {
        self.rt.key(KeyEvent {
            key: Key::Text("n".into()),
            mods: Mods {
                ctrl: true,
                ..Mods::default()
            },
        });
        settle(&mut self.rt);
    }

    fn click_beside(&mut self) {
        self.rt.pointer_down(5., 5.);
        self.rt.pointer_up(5., 5.);
        settle(&mut self.rt);
    }

    fn types(&mut self, text: &str) {
        self.rt.ime(rune::Ime::Commit(text.into()));
        settle(&mut self.rt);
    }

    /// Half a second of his voice.
    fn speaks(&mut self) {
        self.rt.update(|s, _| speak(s, voice::RATE / 2));
        settle(&mut self.rt);
    }

    fn has(&self, key: &str) -> bool {
        has(&self.rt, key)
    }

    fn reads(&self, key: &str) -> String {
        element_text(&self.rt, key).join(" ")
    }

    fn until(&mut self, met: impl Fn(&Workspace) -> bool) {
        let start = Instant::now();
        while !met(&self.rt.state) {
            assert!(start.elapsed() < Duration::from_secs(10), "it never came");
            std::thread::sleep(Duration::from_millis(5));
            settle(&mut self.rt);
        }
    }

    fn says(&self, words: &str) -> bool {
        says(&self.rt.state, words)
    }

    fn drops(&self) -> Vec<PathBuf> {
        let drops = std::fs::read_dir(&self.rt.state.drops);
        drops.map_or(vec![], |all| all.map(|one| one.unwrap().path()).collect())
    }

    /// The only task that was sent, and whether a recording went along.
    fn sent(&mut self) -> (Value, bool) {
        let drops = self.rt.state.drops.clone();
        self.until(|_| std::fs::read_dir(&drops).is_ok_and(|all| all.count() > 0));
        let all = self.drops();
        assert_eq!(all.len(), 1);
        let task = std::fs::read(all[0].join("task.json")).unwrap();
        let sound = std::fs::read(all[0].join(drops::NOTE)).ok();
        assert!(sound.as_ref().is_none_or(|s| s == b"ID3 test fixture"));
        (serde_json::from_slice(&task).unwrap(), sound.is_some())
    }
}

/// As a screenshot tool copies it.
fn picture(width: u32, height: u32) -> rune::clipboard::ClipboardImage {
    let pixel = |i: u32| {
        let (x, y) = (i % width * 200 / width, i / width * 200 / height);
        [40 + x as u8, 90, 240 - y as u8, 255]
    };
    let rgba: Vec<u8> = (0..width * height).flat_map(pixel).collect();
    rune::clipboard::ClipboardImage::from_rgba(width, height, &rgba).unwrap()
}

impl Desk {
    fn copies(&mut self, content: rune::ClipboardContent) {
        let clipboard = rune::clipboard::memory();
        clipboard.set_content(content);
        self.rt.use_clipboard(&clipboard);
    }

    fn pastes(&mut self) {
        self.rt.key(KeyEvent {
            key: Key::Text("v".into()),
            mods: Mods {
                ctrl: true,
                ..Mods::default()
            },
        });
        settle(&mut self.rt);
    }

    fn pictures(&self) -> Vec<String> {
        keys(&self.rt, "task-image:")
    }

    /// Reading and shrinking happens beside the window.
    fn until_pictures(&mut self, count: usize) {
        let start = Instant::now();
        while self.pictures().len() != count {
            assert!(start.elapsed() < Duration::from_secs(10), "it never came");
            std::thread::sleep(Duration::from_millis(5));
            settle(&mut self.rt);
        }
    }

    /// The names and contents of what went along with the only task.
    fn sent_pictures(&mut self) -> Vec<(String, Vec<u8>)> {
        self.sent();
        let folder = self.drops()[0].join(drops::IMAGES);
        let files = std::fs::read_dir(folder).unwrap().map(|file| file.unwrap());
        let mut files: Vec<_> = files
            .map(|file| {
                let name = file.file_name().into_string().unwrap();
                (name, std::fs::read(file.path()).unwrap())
            })
            .collect();
        files.sort();
        files
    }
}

fn speak(s: &mut Workspace, levels: usize) {
    let level = s.voice_task.level().unwrap();
    (0..levels).for_each(|_| level.push(-20.));
}

fn says(s: &Workspace, words: &str) -> bool {
    s.notices.iter().any(|n| n.text.contains(words))
}

fn rect(rt: &Runtime<Workspace>, key: &str) -> [f32; 4] {
    super::super::pane_verb_tests::rect(rt, key)
}

#[test]
fn he_speaks_and_enter_sends_and_the_notice_stays_until_it_runs() {
    let mut d = desk((1024., 700.), r#"cp "$1/note.mp3" "$1/../../heard""#);
    d.click(BUTTON);
    assert!(d.has("task-time") && !d.has(BUTTON) && d.drops().is_empty());
    d.speaks();
    d.key(Key::Enter);
    assert!(!d.has("dialog") && d.says("Got your note"));
    let preset = json!({"agent": "claude", "model": "opus", "effort": "high"});
    assert_eq!(d.sent(), (preset, true));
    let heard = d.folder.path().join("heard");
    d.until(|_| heard.exists());
    assert!(d.says("Sorting it out"));
    d.rt.update(|s, _| {
        let block = s.terminals(1, Instant::now())[0].blocks[0].clone();
        report(s, 1, &block, fact("voice", "1", 7));
    });
    settle(&mut d.rt);
    assert!(d.rt.state.notices.is_empty());
}

#[test]
fn the_first_letter_drops_a_recording_without_his_voice_and_keeps_one_with_it() {
    for spoke in [false, true] {
        let mut d = Desk::new();
        d.click(BUTTON);
        if spoke {
            d.speaks();
        }
        d.types("Fix it");
        assert!(!d.has("task-time") && d.has("task-record"));
        assert_eq!(d.has("task-kept"), spoke);
        d.key(Key::Enter);
        let (task, sound) = d.sent();
        assert_eq!((&task["text"], sound), (&json!("Fix it"), spoke));
        assert!(d.says(if spoke {
            "Got your note"
        } else {
            "Got your task"
        }));
    }
}

#[test]
fn paste_shortcuts_write_in_the_task() {
    let mut d = Desk::new();
    let keys = json!([{"keys": "ctrl+shift+j", "action": "pane.paste"}]);
    crate::app::tests::bindings_integration_tests::overrides(&mut d.rt.state, keys);
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("Fix it. ");
    d.rt.use_clipboard(&clipboard);
    d.click(BUTTON);
    for (key, text) in [('v', "Fix it. "), ('j', "Fix it. Fix it. ")] {
        d.rt.key(KeyEvent {
            key: Key::Command(key),
            mods: Mods {
                cmd: true,
                ctrl: true,
                shift: true,
                ..Mods::default()
            },
        });
        settle(&mut d.rt);
        assert_eq!(d.rt.state.panel.as_ref().unwrap().inputs[0].text, text);
    }
    for (key, count) in [('v', 1), ('j', 2)] {
        d.copies(rune::ClipboardContent::new("").with_image(picture(8, 8)));
        ctrl_shift(&mut d.rt, key);
        d.until_pictures(count);
    }
    assert!(d.drops().is_empty(), "it waits for Enter");
}

#[test]
fn a_paste_key_held_as_the_card_closes_reaches_no_terminal() {
    let mut d = Desk::new();
    let keys = json!([{"keys": "ctrl+v", "action": "pane.paste"}]);
    crate::app::tests::bindings_integration_tests::overrides(&mut d.rt.state, keys);
    let block = d.rt.state.focused_block().unwrap();
    let (sender, sent) = flume::unbounded();
    crate::app::tests::pane_verb_tests::framed_terminal(&mut d.rt.state, &block, &sender, b"$ ");
    d.copies(rune::ClipboardContent::new("Fix it"));
    d.click(BUTTON);
    let held = KeyEvent {
        key: Key::Command('v'),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    };
    d.rt.key(held.clone());
    settle(&mut d.rt);
    d.click("task-send");
    assert!(!d.has("dialog") && !d.drops().is_empty());
    let pasted = |c: HostCommand| {
        matches!(
            c,
            HostCommand::Terminal {
                command: rex_rune::connection::Command::Paste(_),
                ..
            }
        )
    };
    d.rt.repeat_key(held.clone());
    settle(&mut d.rt);
    assert!(!sent.try_iter().any(pasted));
    d.rt.key(held);
    settle(&mut d.rt);
    assert!(
        sent.try_iter().any(pasted),
        "a fresh press is the terminal's"
    );
}

#[test]
fn a_kept_recording_can_go_and_another_one_replaces_it() {
    let mut d = Desk::new();
    d.click(BUTTON);
    d.speaks();
    d.types("a");
    d.click("task-record");
    assert!(d.has("task-time") && !d.has("task-kept"));
    // Nothing is heard in the second one, so the first one stays.
    d.types("b");
    assert!(d.has("task-kept"));
    d.click("task-remove");
    assert!(!d.has("task-kept"));
    d.key(Key::Enter);
    let (task, sound) = d.sent();
    assert_eq!((&task["text"], sound), (&json!("ab"), false));
}

#[test]
fn the_shortcut_again_sends_or_goes_on_to_the_projects() {
    let opened = |d: &Desk| d.has("project-search");
    let mut d = Desk::new();
    d.shortcut();
    assert!(d.has("task-time"));
    d.shortcut();
    assert!(!d.has("task-time") && opened(&d) && d.drops().is_empty());

    let mut d = Desk::new();
    d.shortcut();
    d.speaks();
    d.shortcut();
    assert!(!opened(&d) && d.sent().1);

    // With a menu open it takes the row, as Enter does.
    let mut d = Desk::new();
    d.shortcut();
    d.types("Fix it");
    d.key(Key::Tab);
    d.key(Key::Down);
    d.shortcut();
    assert!(!d.has("dialog"));
    assert_eq!(d.sent().0["server"], "laptop");
}

#[test]
fn without_a_command_the_shortcut_opens_the_projects() {
    let mut d = Desk::new();
    d.rt.update(|s, _| s.voice_task = Default::default());
    settle(&mut d.rt);
    assert!(!d.has(BUTTON));
    d.shortcut();
    assert!(d.has("project-search"));
}

#[test]
fn the_keys_choose_a_server_a_model_and_an_effort() {
    let mut d = Desk::new();
    d.click(BUTTON);
    assert_eq!(d.reads("task-server"), "Auto server");
    assert_eq!(d.reads("task-agent"), "Opus High");
    d.key(Key::Tab);
    assert_eq!(keys(&d.rt, "task-row:").len(), 3);
    d.key(Key::Down);
    d.key(Key::Down);
    d.key(Key::Tab);
    assert_eq!(d.reads("task-server"), "build-server");
    // Up from the default, the first model of Claude Code, is the last one of Antigravity.
    d.key(Key::Up);
    assert_eq!(d.reads("task-row:7"), "Claude Sonnet 5.5");
    d.key(Key::Down);
    d.key(Key::Down);
    for _ in 0..3 {
        d.key(Key::Down);
    }
    assert!(d.has("task-agent:Codex"));
    d.key(Key::Right);
    d.key(Key::Enter);
    assert!(!d.has("task-menu"));
    assert_eq!(d.reads("task-agent"), "GPT-6.3 Astra Extra high");
    d.types("Fix it");
    d.key(Key::Enter);
    let task = json!({
        "text": "Fix it", "server": "build-server", "changed": true,
        "agent": "codex", "model": "gpt-6.3-astra", "effort": "xhigh",
    });
    assert_eq!(d.sent(), (task, false));
}

#[test]
fn a_click_chooses_and_the_next_task_starts_at_the_preset() {
    let mut d = Desk::new();
    d.click(BUTTON);
    d.click("task-server");
    d.click("task-row:1");
    assert_eq!(d.reads("task-server"), "laptop");
    d.click("task-agent");
    // That server has no Antigravity.
    assert_eq!(keys(&d.rt, "task-agent:").len(), 2);
    d.click("task-row:2");
    assert_eq!(d.reads("task-agent"), "Sonnet High");
    d.click("task-agent");
    d.click("task-effort:low");
    d.click_beside();
    assert!(!d.has("task-menu") && d.has("dialog"));
    d.click_beside();
    assert!(d.has("task-time"), "a click beside it does nothing");
    d.click("task-send");
    let task = json!({
        "server": "laptop", "changed": true,
        "agent": "claude", "model": "sonnet", "effort": "low",
    });
    assert_eq!(d.sent(), (task, true));
    d.click(BUTTON);
    assert_eq!(d.reads("task-server"), "Auto server");
    assert_eq!(d.reads("task-agent"), "Opus High");
}

#[test]
fn a_server_without_the_chosen_agent_starts_with_its_own() {
    let mut d = Desk::new();
    d.click(BUTTON);
    d.click("task-agent");
    d.click("task-agent:Antigravity");
    d.click("task-row:1");
    assert_eq!(d.reads("task-agent"), "Gemini Carbon High");
    d.click("task-server");
    d.click("task-row:1");
    assert_eq!(d.reads("task-agent"), "Opus High");
    d.types("Fix it");
    d.key(Key::Enter);
    assert_eq!(d.sent().0["changed"], Value::Null);
}

#[test]
fn an_effort_goes_to_the_agent_that_shows() {
    let mut d = Desk::new();
    d.click(BUTTON);
    d.click("task-agent");
    d.click("task-agent:Antigravity");
    d.click("task-row:1");
    d.click("task-server");
    d.click("task-row:1");
    d.click("task-agent");
    d.click("task-effort:low");
    d.key(Key::Enter);
    assert_eq!(d.reads("task-agent"), "Opus Low");
    d.types("Fix it");
    d.key(Key::Enter);
    let task = json!({
        "text": "Fix it", "server": "laptop", "changed": true,
        "agent": "claude", "model": "opus", "effort": "low",
    });
    assert_eq!(d.sent(), (task, false));
}

#[test]
fn only_escape_discards_what_he_writes() {
    let mut d = Desk::new();
    let ctrl = |d: &mut Desk, key: &str, shift: bool| {
        d.rt.key(KeyEvent {
            key: Key::Text(key.into()),
            mods: Mods {
                ctrl: true,
                shift,
                ..Mods::default()
            },
        });
        settle(&mut d.rt);
    };
    d.click(BUTTON);
    d.types("Fix it");
    ctrl(&mut d, "j", true);
    assert!(d.has("dialog") && !d.rt.state.is_answer_stack_open());
    let zoom = d.rt.state.settings.ui_scale;
    ctrl(&mut d, "=", false);
    assert!(d.has("dialog") && d.rt.state.settings.ui_scale > zoom);
    let link = SessionLink {
        host: LinkHost::Endpoint(d.rt.state.settings.hosts[1].endpoint.clone()),
        session: "s".into(),
        window: None,
    };
    d.rt.update(|s, tx| s.open_session_link(link, tx));
    settle(&mut d.rt);
    assert!(d.has("dialog"));
    d.key(Key::Escape);
    assert!(!d.has("dialog"));
    // A pane waits for him all along.
    ctrl(&mut d, "j", true);
    assert!(d.rt.state.is_answer_stack_open());
}

#[test]
fn without_a_catalog_there_is_nothing_to_choose() {
    let mut d = Desk::new();
    d.rt.update(|s, _| {
        for host in &mut s.hosts {
            host.model.keymap = None;
        }
    });
    d.click(BUTTON);
    assert!(!d.has("task-server") && !d.has("task-agent"));
    d.key(Key::Tab);
    d.types("Fix it");
    d.key(Key::Enter);
    assert_eq!(d.sent(), (json!({"text": "Fix it"}), false));
}

#[test]
fn escape_closes_the_menu_first_and_then_discards() {
    let mut d = Desk::new();
    d.click(BUTTON);
    d.speaks();
    d.key(Key::Tab);
    d.key(Key::Down);
    d.key(Key::Escape);
    d.holds(Key::Escape);
    assert!(!d.has("task-menu") && d.has("task-time"));
    assert_eq!(d.reads("task-server"), "Auto server");
    d.back_tab();
    assert!(d.has("task-agent:Codex"), "Shift+Tab goes the other way");
    d.back_tab();
    d.back_tab();
    assert!(!d.has("task-menu"));
    d.key(Key::Escape);
    assert!(!d.has("dialog") && d.has(BUTTON));
    assert!(d.rt.state.notices.is_empty() && d.drops().is_empty());
}

#[test]
fn a_task_that_was_not_taken_goes_again_with_a_click() {
    let script = r#"echo "$1" >> "$1/../../asked"; [ -e "$1/../../up" ]"#;
    let mut d = desk((1024., 700.), script);
    let file = d.folder.path().join("asked");
    let asked = || {
        let asked = std::fs::read_to_string(&file).unwrap_or_default();
        asked.lines().map(String::from).collect::<Vec<_>>()
    };
    let spoken = drops::Files {
        sound: Some(b"ID3"),
        ..Default::default()
    };
    let first = drops::save(&d.rt.state.drops, &drops::Task::default(), &spoken).unwrap();
    d.click(BUTTON);
    // The first one comes back while he speaks the second.
    d.rt.update(|s, _| s.keep_tasks(vec![first.clone()]));
    d.key(Key::Enter);
    d.until(|s| asked().len() == 1 && !says(s, "Sorting it out"));
    assert_eq!(d.rt.state.notices.len(), 1);
    // Newer notices don't lose it.
    d.rt.update(|s, _| (0..4).for_each(|n| s.notify(format!("Error {n}"))));
    settle(&mut d.rt);
    assert!(d.says("couldn’t send your task"));
    std::fs::write(d.folder.path().join("up"), "").unwrap();
    d.click(BUTTON);
    assert!(!d.has("dialog") && d.says("Sorting it out"));
    d.until(|_| asked().len() == 3);
    let asked = asked();
    assert!(asked[1..].contains(&first.display().to_string()) && asked[1..].contains(&asked[0]));
}

#[test]
fn after_closing_the_notice_a_click_starts_a_new_task() {
    let mut d = desk((1024., 700.), "exit 1");
    d.click(BUTTON);
    d.key(Key::Enter);
    d.until(|s| says(s, "couldn’t send your task"));
    let id = d.rt.state.notices[0].id;
    d.rt.update(|s, _| s.close_notice(id));
    settle(&mut d.rt);
    assert!(d.rt.state.notices.is_empty() && d.drops().len() == 1);
    d.click(BUTTON);
    assert!(d.has("task-time"));
}

#[test]
fn a_recorder_that_fails_leaves_the_text() {
    let mut d = Desk::new();
    d.rt.update(|s, _| s.spoken = recorder_named("broken"));
    d.click(BUTTON);
    assert!(!d.has("task-time") && d.reads("task-error").contains("couldn’t record"));
    d.types("Fix it");
    d.key(Key::Enter);
    assert_eq!(d.sent().0["text"], "Fix it");

    // Another try takes the words about it away.
    let mut d = Desk::new();
    d.rt.update(|s, _| s.spoken = recorder_named("broken"));
    d.click(BUTTON);
    d.rt.update(|s, _| s.spoken = recorder_named("ffmpeg"));
    d.click("task-record");
    d.speaks();
    d.types("Fix it");
    assert!(d.has("task-kept") && !d.has("task-error"));

    // One that only fails at the end brings his text back.
    let mut d = Desk::new();
    d.rt.update(|s, _| s.spoken = recorder_named("empty"));
    d.click(BUTTON);
    d.speaks();
    d.rt.update(|s, _| s.panel.as_mut().unwrap().inputs[0].text = "Fix it".into());
    d.key(Key::Enter);
    d.until(|s| says(s, "couldn’t record"));
    assert!(d.drops().is_empty());
    d.click(BUTTON);
    assert_eq!(d.rt.state.panel.as_ref().unwrap().inputs[0].text, "Fix it");
}

#[test]
fn the_microphone_keeps_its_corner_and_the_card_its_buttons() {
    for size in [(640., 480.), (1024., 700.)] {
        let mut d = desk(size, "exit 0");
        let mic = rect(&d.rt, BUTTON);
        assert_eq!(
            [mic[0] + mic[2], mic[1] + mic[3]],
            [size.0 - 16., size.1 - 16.]
        );
        d.rt.update(|s, _| {
            s.settings.notice_position = NoticePosition::BottomRight;
            s.toggle_sidebar();
            s.notify("Something else");
        });
        settle(&mut d.rt);
        assert_eq!(rect(&d.rt, BUTTON), mic);
        let [_, top, _, high] = rect(&d.rt, "toasts");
        assert!(top + high <= mic[1]);

        d.click(BUTTON);
        let place =
            |d: &Desk| ["task-recording", "task-server", "task-send"].map(|k| rect(&d.rt, k));
        let before = place(&d);
        d.speaks();
        d.types("a");
        assert_eq!(place(&d), before);
        let card = rect(&d.rt, "dialog");
        for chip in ["task-server", "task-agent"] {
            d.click(chip);
            let [x, y, w, h] = rect(&d.rt, "task-menu");
            assert!(y > card[1] + card[3] - 13. && y + h <= size.1 - 7.);
            assert!(x >= card[0] && x + w <= card[0] + card[2]);
            d.key(Key::Escape);
        }
    }
}

/// Run alone with REX_TEST_SNAP_DIR.
#[test]
fn voice_task_draw() {
    let Some(mut camera) = super::super::pane_verb_tests::Camera::new() else {
        return;
    };
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    let wave = |s: &mut Workspace, levels: usize| {
        let level = s.voice_task.level().unwrap();
        for i in 0..levels {
            let word = (i as f32 * 0.09).sin() * (i as f32 * 0.31).cos();
            level.push(-30. + 14. * word);
        }
    };
    for light in [false, true] {
        for (size, width) in [((1180., 760.), "wide"), ((640., 480.), "small")] {
            let (mut ws, _rx) = projects();
            offer(&mut ws);
            ws.settings.hosts[0].icon = Some("laptop".into());
            ws.settings.hosts[1].icon = Some("server".into());
            if light {
                ws.chrome.palette = theme::palette_of(
                    &rex_rune::chrome_theme::ChromeTheme::from_id("catppuccin_latte"),
                );
            }
            ws.viewport = [size.0, size.1];
            let folder = tempfile::tempdir().unwrap();
            let command = json!({"command": ["true"]}).to_string();
            std::fs::write(folder.path().join("drop.json"), command).unwrap();
            ws.voice_task = VoiceTask::start(&folder.path().join("workspace.json"));
            let env = Env::new(!light, 2.);
            let mut rt = super::super::pane_verb_tests::studio(ws, size, env, true);
            rt.poll = Some(crate::app::poll);
            settle(&mut rt);
            let ink = if light { "light" } else { "dark" };
            let mut snap = |rt: &mut Runtime<Workspace>, what: &str| {
                settle(rt);
                camera.snap(rt, &format!("{width}-{ink}-{what}"));
            };
            snap(&mut rt, "1-idle");
            rt.update(|s, tx| s.new_task(tx));
            rt.update(|s, _| wave(s, 90));
            snap(&mut rt, "2-listens");
            rt.update(|s, _| wave(s, 700));
            snap(&mut rt, "3-full");
            // A window, a phone, a square and a strip, which are cropped to fit.
            let shots = [(1600, 900), (500, 1400), (900, 900), (3000, 400)];
            let shots = shots.map(|(w, h)| picture(w, h).png().to_vec());
            rt.update(|s, _| s.show_task_images(shots.to_vec()));
            snap(&mut rt, "3-pictures");
            rt.ime(rune::Ime::Commit("Please fix the ".into()));
            snap(&mut rt, "4-kept");
            click(&mut rt, "task-server");
            snap(&mut rt, "5-servers");
            click(&mut rt, "task-row:2");
            click(&mut rt, "task-agent");
            snap(&mut rt, "6-claude");
            click(&mut rt, "task-agent:Codex");
            snap(&mut rt, "7-codex");
            click(&mut rt, "task-agent:Antigravity");
            (0..5).for_each(|_| press(&mut rt, Key::Down));
            snap(&mut rt, "8-antigravity");
            press(&mut rt, Key::Enter);
            click(&mut rt, "task-remove");
            snap(&mut rt, "9-long-model");
            let long = "headline that jumps on slow phones. ".repeat(12);
            rt.ime(rune::Ime::Commit(long));
            snap(&mut rt, "10-long-text");
            press(&mut rt, Key::Escape);
            rt.update(|s, tx| s.new_task(tx));
            // Nothing is heard, first for a moment and then for too long.
            for (wait, what) in [(2100, "11-waits"), (4000, "12-deaf")] {
                std::thread::sleep(Duration::from_millis(wait));
                snap(&mut rt, what);
            }
            rt.update(|s, _| {
                s.typed_into_task();
                s.say_in_dialog(crate::app::voice_level::lost(None));
            });
            snap(&mut rt, "13-lost");
        }
    }
}

#[test]
fn a_pasted_picture_goes_along_and_the_recording_runs_on() {
    let mut d = Desk::new();
    let image = picture(800, 400);
    d.copies(rune::ClipboardContent::new("").with_image(image.clone()));
    d.shortcut();
    d.speaks();
    d.pastes();
    d.until_pictures(1);
    assert!(d.has("task-time"), "he can talk about it");
    d.pastes();
    d.until_pictures(2);
    let first = d.pictures()[0].replace("task-image:", "task-image-remove:");
    d.click(&first);
    d.until_pictures(1);
    d.key(Key::Enter);
    assert!(d.sent().1);
    let sent = d.sent_pictures();
    assert_eq!(sent, [("1.png".to_owned(), image.png().to_vec())]);
}

#[test]
fn enter_right_after_a_paste_waits_for_the_picture_which_needs_no_words() {
    let mut d = Desk::new();
    d.copies(rune::ClipboardContent::new("").with_image(picture(3000, 2000)));
    d.shortcut();
    d.rt.key(KeyEvent {
        key: Key::Text("v".into()),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    d.key(Key::Enter);
    assert_eq!(d.sent_pictures().len(), 1);
    assert!(!d.sent().1, "nobody spoke");
    assert!(!d.has("dialog"));
}

#[test]
fn enter_sends_nothing_when_the_picture_that_it_waits_for_fails() {
    let mut d = Desk::new();
    d.copies(rune::ClipboardContent::new("").with_type("image/png", b"no picture"));
    d.shortcut();
    d.types("Fix it");
    d.rt.update(|s, tx| {
        s.paste_into_task(tx);
        s.new_task(tx);
    });
    d.until(|s| s.panel.as_ref().is_some_and(|p| p.error.is_some()));
    assert!(d.has("dialog") && d.drops().is_empty());
    d.key(Key::Enter);
    assert_eq!(d.sent().0["text"], "Fix it");
}

#[test]
fn enter_ends_the_recording_while_a_picture_is_read() {
    let mut d = Desk::new();
    d.copies(rune::ClipboardContent::new("").with_image(picture(3000, 2000)));
    d.shortcut();
    d.speaks();
    d.rt.update(|s, tx| {
        s.paste_into_task(tx);
        s.new_task(tx);
        assert!(s.voice_task.level().is_none(), "he is done");
    });
    settle(&mut d.rt);
    assert!(d.sent().1);
    assert_eq!(d.sent_pictures().len(), 1);
}

#[test]
fn copied_text_still_goes_into_the_field() {
    let mut d = Desk::new();
    let both = rune::ClipboardContent::new("Fix it").with_image(picture(8, 8));
    d.copies(both);
    d.shortcut();
    d.pastes();
    d.until(|s| {
        s.panel
            .as_ref()
            .is_some_and(|p| p.inputs[0].text == "Fix it")
    });
    assert!(!d.has("task-time") && d.pictures().is_empty());
}

#[test]
fn picture_files_go_along_and_one_that_is_none_says_so() {
    let mut d = Desk::new();
    let [good, bad, other] = ["shot.PNG", "bad.png", "notes.txt"].map(|n| d.folder.path().join(n));
    std::fs::write(&good, picture(40, 400).png()).unwrap();
    std::fs::write(&bad, "no picture").unwrap();
    std::fs::write(&other, "no picture").unwrap();
    d.shortcut();
    d.types("Fix it");
    // A file manager also offers the path as text.
    let copied = rune::ClipboardContent::new("shot.PNG").with_files(vec![good.clone()]);
    d.copies(copied);
    d.pastes();
    d.until_pictures(1);
    assert_eq!(d.rt.state.panel.as_ref().unwrap().inputs[0].text, "Fix it");
    let [x, y, w, h] = rect(&d.rt, "task-text");
    let at = Some((x + w / 2., y + h / 2.));
    d.rt.drop_files(vec![other], at);
    d.rt.drop_files(vec![bad, good], at);
    settle(&mut d.rt);
    d.until_pictures(2);
    assert!(d.has("task-error"));
    d.click("task-record");
    assert!(!d.has("task-error"));
    d.key(Key::Enter);
    assert_eq!(d.sent_pictures().len(), 2);
}
