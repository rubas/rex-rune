use super::*;
use crate::app::{appearance::ChromeSlot, panel::SettingsSection, theme::palette};
use rex_rune::{
    platform::dirs::themes_dir_for, settings::ChromeTheme, terminal_theme::TerminalTheme,
};
use serde_json::{Value, json, to_value};
use std::fs;

fn theme_messages(rx: &flume::Receiver<HostCommand>) -> Vec<Value> {
    rx.try_iter()
        .filter_map(|command| match command {
            HostCommand::Theme(Some(args)) => Some(to_value(args).unwrap()),
            _ => None,
        })
        .collect()
}

fn open_chromes(rt: &mut Runtime<Workspace>, slot: ChromeSlot) {
    rt.update(|s, tx| s.perform(Intent::ChooseChromeSlot(slot), tx));
    assert!(
        matches!(rt.state.panel.as_ref().unwrap().kind, PanelKind::Chromes(found) if found == slot)
    );
}

fn choose_chrome(rt: &mut Runtime<Workspace>, label: &str) {
    let row = rt
        .state
        .entries()
        .iter()
        .position(|e| e.label == label)
        .unwrap();
    rt.update(|s, tx| s.perform(s.entries()[row].action.clone(), tx));
}

fn checked(rt: &Runtime<Workspace>) -> String {
    rt.state
        .entries()
        .into_iter()
        .find(|e| e.current)
        .unwrap()
        .label
}

#[test]
fn chrome_picker_refreshes_both_file_sources_and_follows_their_terminal_colours() {
    let mut ws = workspace();
    let rx = capture_host(&mut ws, 0);
    // The directory follows the actual settings file, not the running user's settings.
    ws.settings_path.set_file_name("personal.json");
    let dir = themes_dir_for(&ws.settings_path);
    let ghostty = ws.settings_path.with_extension("ghostty");
    fs::create_dir(&dir).unwrap();
    fs::create_dir(&ghostty).unwrap();
    ws.theme_dirs = ThemeDirs {
        user: Some(ghostty.clone()),
        system: vec![],
    };
    ws.settings.terminal_theme = TerminalThemeChoice::FollowChrome;
    ws.term_theme = Some(TerminalTheme::midnight());
    let mut rt = runtime(ws);
    open_chromes(&mut rt, ChromeSlot::Manual);
    assert_eq!(rt.state.entries().len(), 50);

    let custom_file = dir.join("quiet.toml");
    fs::write(&custom_file, "name = 'Quiet'\nground = '#182433'\nink = '#efefef'\naccent = '#88cfff'\n[terminal]\ncursor = '#33accf'\n").unwrap();
    let ghostty_file = ghostty.join("Paper Moth");
    fs::write(
        &ghostty_file,
        "background = #f2efe8\nforeground = #233047\npalette = 4=#3456a3\n",
    )
    .unwrap();
    open_chromes(&mut rt, ChromeSlot::Manual);
    let rows = rt.state.entries();
    assert_eq!(rows.len(), 52);
    assert_eq!(
        (
            &*rows[0].group,
            &*rows[1].group,
            &*rows[36].group,
            &*rows[51].group
        ),
        ("Custom", "Dark", "Light", "Ghostty")
    );
    assert_eq!(rows[0].label, "Quiet");
    assert_eq!(rows[51].label, "Paper Moth");
    for (query, expected) in [
        ("custom dark", "Quiet"),
        ("ghostty light", "Paper Moth"),
        ("custom:quiet", "Quiet"),
    ] {
        rt.update(|s, _| s.panel.as_mut().unwrap().inputs[0] = rune::TextEdit::new(query));
        assert_eq!(
            rt.state
                .entries()
                .iter()
                .map(|e| e.label.as_str())
                .collect::<Vec<_>>(),
            [expected]
        );
    }
    open_chromes(&mut rt, ChromeSlot::Manual);
    choose_chrome(&mut rt, "Quiet");
    rt.frame(1. / 60.);
    assert_eq!(rt.state.settings.chrome_theme.id(), "custom:quiet");
    assert_eq!(palette().ground, 0x182433);
    assert_eq!(palette().kit().c.page, crate::app::theme::rgb(0x182433));
    assert_eq!(
        theme_messages(&rx),
        [json!({"background":"#182433","foreground":"#efefef","cursor":"#33accf","scheme":"dark"})]
    );

    open_chromes(&mut rt, ChromeSlot::Manual);
    assert_eq!(checked(&rt), "Quiet");
    choose_chrome(&mut rt, "Paper Moth");
    rt.frame(1. / 60.);
    assert_eq!(rt.state.settings.chrome_theme.id(), "ghostty:Paper Moth");
    assert_eq!(palette().ground, 0xf2efe8);
    assert_eq!(
        theme_messages(&rx),
        [json!({"background":"#f2efe8","foreground":"#233047","palette":["4=#3456a3"]})]
    );

    fs::remove_file(ghostty_file).unwrap();
    open_chromes(&mut rt, ChromeSlot::Manual);
    assert_eq!(checked(&rt), "Midnight");
    assert_eq!(rt.state.chrome.palette.ground, 0x001528);
    assert_eq!(
        theme_messages(&rx),
        [json!({"background":"#001528","scheme":"dark"})]
    );
    assert_eq!(
        Settings::load(&rt.state.settings_path)
            .unwrap()
            .chrome_theme
            .id(),
        "ghostty:Paper Moth"
    );
}

#[test]
fn a_background_save_in_another_window_keeps_the_chosen_theme() {
    let mut seed = workspace();
    seed.settings.chrome_theme = ChromeTheme::from_id("ghostty:Iceberg Dark");
    seed.settings.save(&seed.settings_path).unwrap();
    let mut chooser = relaunch_owning(&mut seed);
    drop(seed);
    let mut idle = relaunch(&chooser);
    assert_eq!(idle.settings.chrome_theme.id(), "ghostty:Iceberg Dark");

    chooser.set_chrome(ChromeTheme::from_id("s2-dark"), &mut rune::Tx::default());
    for _ in 0..2 {
        idle.viewport = [900., 600.];
        idle.resized = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        assert_eq!(idle.save_window_size(), None);
        idle.save();
    }

    let saved = Settings::load(&chooser.settings_path).unwrap();
    assert_eq!(saved.chrome_theme.id(), "s2-dark");
    assert_eq!(saved.window_size, Some([900., 600.]));
}

#[test]
fn a_window_that_fell_back_to_a_host_keeps_another_windows_choice() {
    let scratch = crate::app::scratch::Folder::new("rebase");
    let path = scratch.join("workspace.json");
    let endpoint = |i: usize| format!("unix:///nonexistent/rex-rebase-{i}.sock");
    Settings {
        hosts: (0..2)
            .map(|i| Host {
                label: format!("test-{i}"),
                endpoint: endpoint(i),
                remote_control: false,
                prompts: true,
                collapsed: false,
                shell: None,
                shared: None,
                session_directory: None,
                icon: None,
            })
            .collect(),
        last_host: Some("unix:///nonexistent/removed.sock".into()),
        sidebar_width: 250.4,
        chrome_theme: ChromeTheme::from_id("ghostty:Iceberg Dark"),
        ..Settings::default()
    }
    .save(&path)
    .unwrap();
    let launch = || {
        offline_launch(
            &["rex-rune"],
            Settings::load(&path).unwrap(),
            path.clone(),
            None,
        )
        .0
    };
    let mut chooser = launch();
    let mut idle = launch();
    assert_eq!(idle.active, 0, "the removed host falls back to the first");

    chooser.active = 1;
    chooser.set_chrome(ChromeTheme::from_id("s2-dark"), &mut rune::Tx::default());
    for _ in 0..2 {
        idle.save();
    }

    let saved = Settings::load(&path).unwrap();
    assert_eq!(saved.last_host, Some(endpoint(1)));
    assert_eq!(saved.chrome_theme.id(), "s2-dark");
    let raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        raw["sidebar_width"], 250.4,
        "the rounded width is not a change"
    );
}

#[test]
fn a_launch_endpoint_joins_the_implicit_local_host_of_an_empty_file() {
    let scratch = crate::app::scratch::Folder::new("implicit-host");
    let path = scratch.join("workspace.json");
    fs::write(&path, b"{}").unwrap();
    let settings = Settings::load(&path).unwrap();
    let local = settings.hosts[0].endpoint.clone();
    let endpoint = "unix:///nonexistent/rex-launched.sock";
    let (mut ws, _) = offline_launch(
        &["rex-rune", "--endpoint", endpoint],
        settings,
        path.clone(),
        None,
    );
    ws.save();
    let saved = Settings::load(&path).unwrap();
    let endpoints: Vec<_> = saved.hosts.iter().map(|h| h.endpoint.as_str()).collect();
    assert_eq!(endpoints, [local.as_str(), endpoint]);
    assert_eq!(saved.last_host.as_deref(), Some(endpoint));
}

#[test]
fn system_appearance_switches_palette_and_pair_in_the_same_frame() {
    let mut ws = workspace();
    ws.theme_dirs = ThemeDirs {
        user: None,
        system: vec![],
    };
    let rx = capture_host(&mut ws, 0);
    ws.set_chrome(
        ChromeTheme::from_id("merino-light"),
        &mut rune::Tx::default(),
    );
    ws.set_chrome(
        ChromeTheme::from_id("catppuccin_latte"),
        &mut rune::Tx::default(),
    );
    theme_messages(&rx);
    ws.perform(Intent::Settings, &mut rune::Tx::default());
    let mut rt = polled_runtime_at(ws, (640., 480.));
    rt.set_system_dark(false);
    rt.frame(1. / 60.);
    assert!(theme_messages(&rx).is_empty());
    assert!(!palette().dark, "manual theme stays unchanged");
    for _ in 0..40 {
        rt.frame(1. / 60.);
    }
    click(&mut rt, "match-system-appearance");
    assert!(rt.state.settings.match_system_appearance);
    assert_eq!(
        rt.state.settings.light_chrome_theme.id(),
        "catppuccin_latte"
    );
    assert_eq!(rt.state.settings.dark_chrome_theme, ChromeTheme::Midnight);
    assert!(theme_messages(&rx).is_empty());

    open_chromes(&mut rt, ChromeSlot::Dark);
    assert_eq!(checked(&rt), "Midnight");
    choose_chrome(&mut rt, "S2Code Dark");
    assert_eq!(rt.state.settings.dark_chrome_theme.id(), "s2-dark");
    assert_eq!(rt.state.settings.chrome_theme.id(), "catppuccin_latte");
    assert!(!rt.state.chrome.palette.dark);
    assert!(
        theme_messages(&rx).is_empty(),
        "editing the inactive slot sends no declaration"
    );

    rt.set_system_dark(true);
    rt.frame(1. / 60.);
    assert_eq!(palette().ground, 0x0c1119);
    assert_eq!(palette().kit().c.page, crate::app::theme::rgb(0x0c1119));
    let commands = theme_messages(&rx);
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0]["background"], "#0c1119");
    assert_eq!(commands[0]["scheme"], "dark");

    rt.set_system_dark(false);
    rt.frame(1. / 60.);
    assert!(!palette().dark);
    assert_eq!(theme_messages(&rx)[0]["scheme"], "light");
    open_chromes(&mut rt, ChromeSlot::Light);
    assert_eq!(checked(&rt), "Catppuccin Latte");
    rt.update(|s, tx| s.toggle_system_appearance(tx));
    rt.set_system_dark(true);
    rt.frame(1. / 60.);
    assert!(!palette().dark, "turning it off restores the manual theme");
    assert!(theme_messages(&rx).is_empty());
    let saved = Settings::load(&rt.state.settings_path).unwrap();
    assert!(saved.appearance_slots_seeded);
    assert!(!saved.match_system_appearance);
    assert_eq!(saved.dark_chrome_theme.id(), "s2-dark");
    assert_eq!(saved.light_chrome_theme.id(), "catppuccin_latte");
}

#[test]
fn appearance_settings_are_searchable_even_when_a_slot_is_hidden() {
    let mut ws = workspace();
    ws.perform(Intent::Settings, &mut rune::Tx::default());
    let mut rt = runtime(ws);
    for label in [
        "Match system appearance",
        "Light theme",
        "Dark theme",
        "Custom themes",
    ] {
        rt.update(|s, tx| {
            s.settings_nav.search = rune::TextEdit::new(label);
            s.settings_search_changed();
            let first = &s.settings_nav.hits()[0];
            assert_eq!(first.label, label);
            assert_eq!(
                first.page,
                crate::app::settings_nav::Page::Section(SettingsSection::Interface)
            );
            s.open_settings_hit(0, tx);
        });
        rt.frame(1. / 60.);
        assert!(
            has(&rt, "settings-found"),
            "{label} should land on a visible row"
        );
    }
}

#[test]
fn chrome_appearance_draws_at_normal_and_minimum_size() {
    if std::env::var_os("REX_TEST_SNAP_DIR").is_none() {
        return;
    }
    for (name, size) in [("normal", (1024., 700.)), ("minimum", (640., 480.))] {
        let mut ws = workspace();
        let dir = themes_dir_for(&ws.settings_path);
        let ghostty = ws.settings_path.with_extension("ghostty");
        fs::create_dir(&dir).unwrap();
        fs::create_dir(&ghostty).unwrap();
        fs::write(dir.join("quiet.toml"), "name = 'Quiet Evening over the Pacific Northwest'\nground = '#142133'\naccent = '#91d4ff'\n").unwrap();
        fs::write(
            ghostty.join("Paper Moth"),
            "background = #f2efe8\nforeground = #233047\npalette = 4=#3456a3\n",
        )
        .unwrap();
        ws.theme_dirs = ThemeDirs {
            user: Some(ghostty),
            system: vec![],
        };
        ws.chrome.library = rex_rune::chrome_theme::ThemeLibrary::scan(&dir, &ws.theme_dirs);
        ws.settings.chrome_theme = ChromeTheme::from_id("custom:quiet");
        ws.sync_chrome(&mut rune::Tx::default());
        ws.perform(Intent::Settings, &mut rune::Tx::default());
        let mut rt = crate::app::fonts::test_runtime(ws, view, size, Env::new(true, 2.));
        let mut camera = super::pane_verb_tests::Camera::new().unwrap();
        let settle = |rt: &mut Runtime<Workspace>| {
            for _ in 0..60 {
                rt.frame(1. / 60.);
            }
        };
        settle(&mut rt);
        camera.snap(&mut rt, &format!("chrome-manual-{name}"));
        click(&mut rt, "match-system-appearance");
        settle(&mut rt);
        camera.snap(&mut rt, &format!("chrome-auto-{name}"));
        click(&mut rt, "dark-chrome-theme");
        settle(&mut rt);
        assert!(matches!(
            rt.state.panel.as_ref().unwrap().kind,
            PanelKind::Chromes(ChromeSlot::Dark)
        ));
        camera.snap(&mut rt, &format!("chrome-picker-{name}"));
    }
}

/// Omarchy themes as its theme-set hook writes them: appearance, ground, ink and accent.
/// Tokyo Night and Kanagawa are dark, Catppuccin Latte and Rosé Pine Dawn light.
const OMARCHY: [(&str, u32, u32, u32); 4] = [
    ("dark", 0x1a1b26, 0xa9b1d6, 0x7aa2f7),
    ("dark", 0x1f1f28, 0xdcd7ba, 0x7e9cd8),
    ("light", 0xeff1f5, 0x4c4f69, 0x1e66f5),
    ("light", 0xfaf4ed, 0x575279, 0x56949f),
];
const MIDNIGHT_GROUND: u32 = 0x001528;

fn omarchy(index: usize) -> String {
    let (appearance, ground, ink, accent) = OMARCHY[index];
    format!(
        "name = \"Omarchy\"\nappearance = \"{appearance}\"\nground = \"#{ground:06x}\"\n\
         ink = \"#{ink:06x}\"\naccent = \"#{accent:06x}\"\nsidebar = \"#{ground:06x}\"\n\n\
         [terminal]\nbackground = \"#{ground:06x}\"\nforeground = \"#{ink:06x}\"\n\
         ansi = [\"#{ground:06x}\", \"#{accent:06x}\"]\n"
    )
}

/// Writes theme `index` as the hook does: in full beside the file, then renamed over it.
fn replace(dir: &std::path::Path, index: usize) {
    let tmp = dir.join(".omarchy.tmp");
    fs::write(&tmp, omarchy(index)).unwrap();
    fs::rename(&tmp, dir.join("omarchy.toml")).unwrap();
}

/// The settings of a window that shows `custom:omarchy` and whose terminals follow it, with
/// an empty themes folder. Launch it with `relaunch_owning`.
fn omarchy_seed() -> (Workspace, std::path::PathBuf) {
    let mut seed = workspace();
    seed.settings.chrome_theme = ChromeTheme::from_id("custom:omarchy");
    seed.settings.terminal_theme = TerminalThemeChoice::FollowChrome;
    seed.settings.save(&seed.settings_path).unwrap();
    let dir = themes_dir_for(&seed.settings_path);
    fs::create_dir(&dir).unwrap();
    (seed, dir)
}

/// Runs frames, so the poll hook takes the folder's changes, until `shows` holds.
fn frames_until(rt: &mut Runtime<Workspace>, shows: impl Fn(&Workspace) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !shows(&rt.state) {
        assert!(
            std::time::Instant::now() < deadline,
            "the window kept its theme"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
        rt.frame(1. / 60.);
    }
}

#[test]
fn a_theme_file_written_while_the_window_runs_recolours_chrome_and_terminals() {
    let (mut seed, dir) = omarchy_seed();
    replace(&dir, 0);
    let mut ws = relaunch_owning(&mut seed);
    drop(seed);
    let rx = capture_host(&mut ws, 0);
    let mut rt = polled_runtime(ws);
    assert_eq!(rt.state.chrome.palette.ground, OMARCHY[0].1);
    // Dark to dark, dark to light, light to dark.
    for index in [1, 2, 0] {
        replace(&dir, index);
        let (appearance, ground, ..) = OMARCHY[index];
        frames_until(&mut rt, |s| s.chrome.palette.ground == ground);
        assert_eq!(palette().ground, ground);
        assert_eq!(palette().dark, appearance == "dark");
        let declared = theme_messages(&rx);
        assert_eq!(
            declared.len(),
            1,
            "one declaration per switch: {declared:?}"
        );
        assert_eq!(declared[0]["background"], format!("#{ground:06x}"));
        assert_eq!(declared[0]["scheme"], appearance);
    }
    // Reading the themes is no change of its own, or each read would start the next.
    std::thread::sleep(std::time::Duration::from_millis(200));
    rt.state.chrome.watch.mark();
    rt.frame(1. / 60.);
    assert!(!rt.state.chrome.watch.take());
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(
        !rt.state.chrome.watch.take(),
        "a read marked the folder changed"
    );
    assert_eq!(
        Settings::load(&rt.state.settings_path)
            .unwrap()
            .chrome_theme
            .id(),
        "custom:omarchy"
    );
}

#[test]
fn a_theme_written_while_the_window_starts_is_not_missed() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let (mut seed, dir) = omarchy_seed();
    replace(&dir, 0);
    let started = Arc::new(AtomicBool::new(false));
    let writer = std::thread::spawn({
        let (dir, started) = (dir.clone(), started.clone());
        move || {
            // Writes before, during and just after the launch, one a millisecond.
            let mut last = 0;
            while !started.load(Ordering::Acquire) {
                last = (last + 1) % OMARCHY.len();
                replace(&dir, last);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            last
        }
    });
    let ws = relaunch_owning(&mut seed);
    started.store(true, Ordering::Release);
    let last = writer.join().unwrap();
    drop(seed);
    let mut rt = polled_runtime(ws);
    frames_until(&mut rt, |s| s.chrome.palette.ground == OMARCHY[last].1);
}

/// What the theme file holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Disk {
    Missing,
    Complete(usize),
    /// Theme `usize` cut off in the middle of a colour, as a writer that writes in place
    /// leaves it until it finishes.
    Partial(usize),
}

// The window starts at any step, and the theme file is replaced whole, written in place in
// two parts, or finished, while the folder's change reaches the window late or merges with
// the next one, and frames run in between. The watch is replaced with marks the test sets, so
// each order runs the same way every time; that the watch is armed before the first read is
// `ChromeState::new`'s signature. After every frame the window shows what the model says:
// a change it was told of shows the file's theme when the file is complete and keeps the
// last one when it is not, and the chrome and the terminal declaration change together.

/// A fixed-seed xorshift, so the property runs the same way every time.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn the_last_complete_theme_wins_in_every_order() {
    const RUNS: u64 = 48;
    const STEPS: usize = 32;
    let ground = |shown: Option<usize>| shown.map_or(MIDNIGHT_GROUND, |index| OMARCHY[index].1);
    for run in 0..RUNS {
        let mut rng = Rng(0x2545_f491_4f6c_dd1d ^ (run + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let (seed, dir) = omarchy_seed();
        let file = dir.join("omarchy.toml");
        let start_at = rng.below(STEPS / 2);
        let mut seed = Some(seed);
        let mut window: Option<(Runtime<Workspace>, flume::Receiver<HostCommand>)> = None;
        let (mut disk, mut last_complete) = (Disk::Missing, None);
        // A change no watch has reported yet, and the watch's mark.
        let (mut pending, mut marked) = (false, false);
        let mut shown = None;
        let mut history = Vec::new();
        for step in 0..=STEPS {
            if step == start_at {
                let mut ws = relaunch_owning(seed.as_mut().unwrap());
                seed = None;
                ws.chrome.watch = crate::app::appearance::ThemeWatch::default();
                let rx = capture_host(&mut ws, 0);
                window = Some((polled_runtime(ws), rx));
                // The first read took every change before it.
                (pending, marked) = (false, false);
                shown = match disk {
                    Disk::Complete(index) => Some(index),
                    _ => None,
                };
                history.push("start".to_owned());
                let (rt, _) = window.as_ref().unwrap();
                assert_eq!(
                    rt.state.chrome.palette.ground,
                    ground(shown),
                    "run {run}: {history:?}"
                );
            }
            // 0 replaces the file, 1 writes part of it in place and 2 finishes that, 3 lets
            // the window hear of the change and 4 runs a frame. The last step finishes the
            // file and does both.
            let action = if step == STEPS { 5 } else { rng.below(5) };
            let theme = rng.below(OMARCHY.len());
            if action == 0 {
                replace(&dir, theme);
                (disk, last_complete, pending) = (Disk::Complete(theme), Some(theme), true);
            } else if action == 1 {
                let text = omarchy(theme);
                let colours: Vec<_> = text.match_indices("\"#").map(|(at, _)| at).collect();
                let cut = colours[rng.below(colours.len())] + 2 + rng.below(6);
                fs::write(&file, &text[..cut]).unwrap();
                (disk, pending) = (Disk::Partial(theme), true);
            } else if (action == 2 || action == 5)
                && let Disk::Partial(theme) = disk
            {
                fs::write(&file, omarchy(theme)).unwrap();
                (disk, last_complete, pending) = (Disk::Complete(theme), Some(theme), true);
            }
            if (action == 3 || action == 5) && pending {
                // Before the window starts, no watch hears the change; its first read does.
                if let Some((rt, _)) = &window {
                    rt.state.chrome.watch.mark();
                    marked = true;
                }
                pending = false;
            }
            history.push(format!("{action}:{theme} {disk:?}"));
            if (action == 4 || action == 5)
                && let Some((rt, rx)) = &mut window
            {
                rt.frame(1. / 60.);
                let before = shown;
                if std::mem::take(&mut marked)
                    && let Disk::Complete(index) = disk
                {
                    shown = Some(index);
                }
                let context = format!("run {run}: {history:?}");
                assert_eq!(rt.state.chrome.palette.ground, ground(shown), "{context}");
                assert_eq!(palette().ground, ground(shown), "{context}");
                let declared = theme_messages(rx);
                if ground(before) == ground(shown) {
                    assert!(declared.is_empty(), "{context}: {declared:?}");
                } else {
                    assert_eq!(declared.len(), 1, "{context}: {declared:?}");
                    assert_eq!(
                        declared[0]["background"],
                        format!("#{:06x}", ground(shown)),
                        "{context}"
                    );
                }
            }
        }
        assert_eq!(shown, last_complete, "run {run}: {history:?}");
    }
}

/// A window following the system, as a fresh install's is, on a desktop that said `desktop`.
fn following(desktop: crate::app::platform::appearance::Desktop) -> Runtime<Workspace> {
    let mut ws = workspace();
    ws.theme_dirs = ThemeDirs {
        user: None,
        system: vec![],
    };
    ws.settings.match_system_appearance = true;
    ws.chrome.desktop = desktop;
    let mut rt = polled_runtime_at(ws, (640., 480.));
    // Rune answers dark where a Linux desktop states no preference.
    rt.set_system_dark(true);
    rt.frame(1. / 60.);
    rt
}

#[test]
fn a_desktop_with_no_preference_is_drawn_light_while_following_the_system() {
    use crate::app::platform::appearance::Desktop;
    let rt = following(Desktop::Neither);
    assert_eq!(rt.state.current_chrome_slot(), ChromeSlot::Light);
    assert_eq!(rt.state.settings.light_chrome_theme.id(), "merino-light");
    assert!(!palette().dark);
    assert!(!rt.state.chrome.palette.dark);
    assert!(!rt.state.chrome.native_follows(&rt.state.settings));
    assert_eq!(
        crate::app::theme::native_scheme(
            rt.state.chrome.native_follows(&rt.state.settings),
            &rt.state.chrome.palette
        ),
        rune::ColorScheme::Light,
        "native popups match the light palette"
    );
    drop(rt);

    let rt = following(Desktop::Dark);
    assert_eq!(rt.state.current_chrome_slot(), ChromeSlot::Dark);
    assert!(palette().dark);
    assert_eq!(rt.state.settings.dark_chrome_theme, ChromeTheme::Midnight);
    assert_eq!(
        rt.state.chrome_choice(ChromeSlot::Dark).1.palette.ground,
        palette().ground,
        "Midnight"
    );
    assert!(rt.state.chrome.native_follows(&rt.state.settings));
    drop(rt);

    let rt = following(Desktop::Unread);
    assert!(palette().dark, "an unread desktop keeps Rune's answer");
    drop(rt);

    // A manual theme is never changed by what the desktop says.
    let mut ws = workspace();
    ws.chrome.desktop = Desktop::Neither;
    let mut rt = polled_runtime_at(ws, (640., 480.));
    rt.set_system_dark(true);
    rt.frame(1. / 60.);
    assert!(!rt.state.settings.match_system_appearance);
    assert_eq!(rt.state.current_chrome_slot(), ChromeSlot::Manual);
    assert!(palette().dark, "the manual default theme is dark");
}
