#[path = "own_tests/appearance.rs"]
mod own;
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
        desktop: vec![],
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
                pause_retries: false,
                collapsed: false,
                shell: None,
                session_directory: None,
                icon: None,
                shared: None,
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
    let raw: Value = serde_json::from_slice(&fs::read(&chooser.state_path).unwrap()).unwrap();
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
        desktop: vec![],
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
            desktop: vec![],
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

// The window starts at any step, and the theme file is replaced whole, written in place in
// two parts, or finished, while the folder's change reaches the window late or merges with
// the next one, and frames run in between. The watch is replaced with marks the test sets, so
// each order runs the same way every time; that the watch is armed before the first read is
// `ChromeState::new`'s signature. After every frame the window shows what the model says:
// a change it was told of shows the file's theme when the file is complete and keeps the
// last one when it is not, and the chrome and the terminal declaration change together.

/// A window following the system, as a fresh install's is, on a desktop that said `desktop`.
fn following(desktop: crate::app::platform::appearance::Desktop) -> Runtime<Workspace> {
    let mut ws = workspace();
    ws.theme_dirs = ThemeDirs {
        user: None,
        system: vec![],
        desktop: vec![],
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

const DESKTOP_DARK: &str = "background = #0c1119\nforeground = #e6ebf2\npalette = 4=#60a5fa\n";
const DESKTOP_LIGHT: &str = "background = #f2efe8\nforeground = #233047\npalette = 4=#3456a3\n";

/// A window with two hosts, drawn in the theme of a desktop that keeps it in a file in the
/// window's own folder, with the terminals following the chrome. The file is not written.
fn following_desktop_theme() -> (
    Runtime<Workspace>,
    [flume::Receiver<HostCommand>; 2],
    std::path::PathBuf,
) {
    let mut ws = workspace_hosts(2);
    let file = ws.settings_path.with_file_name("ghostty.conf");
    ws.theme_dirs = ThemeDirs {
        user: None,
        system: vec![],
        desktop: vec![("Omarchy", file.clone())],
    };
    ws.settings.chrome_theme = ChromeTheme::from_id("desktop:Omarchy");
    ws.settings.terminal_theme = TerminalThemeChoice::FollowChrome;
    let hosts = [capture_host(&mut ws, 0), capture_host(&mut ws, 1)];
    let mut rt = polled_runtime_at(ws, (640., 480.));
    // The fixture's first layout schedules a window-size save on the real clock.
    rt.update(|s, _| s.resized = None);
    (rt, hosts, file)
}

/// What each host was told to declare since the last look.
fn declared(hosts: &[flume::Receiver<HostCommand>; 2]) -> [Vec<Value>; 2] {
    [theme_messages(&hosts[0]), theme_messages(&hosts[1])]
}

#[test]
fn a_desktops_theme_change_reaches_the_chrome_and_every_host_without_a_restart() {
    // The window opens before the desktop has written a theme: Midnight, and the choice stays.
    let (mut rt, hosts, file) = following_desktop_theme();
    assert_eq!(rt.state.chrome.palette.ground, 0x001528);
    assert!(rt.state.follows_theme_file());
    let midnight = json!({"background":"#001528","scheme":"dark"});
    assert_eq!(declared(&hosts), [vec![midnight.clone()], vec![midnight]]);

    // The file appears, and the next read a second later takes it.
    fs::write(&file, DESKTOP_DARK).unwrap();
    rt.frame(0.5);
    assert_eq!(rt.state.chrome.palette.ground, 0x001528, "not due yet");
    rt.frame(0.6);
    assert_eq!(rt.state.chrome.palette.ground, 0x0c1119);
    assert_eq!(palette().ground, 0x0c1119);
    assert_eq!(palette().kit().c.page, crate::app::theme::rgb(0x0c1119));
    let dark = json!({"background":"#0c1119","foreground":"#e6ebf2","palette":["4=#60a5fa"]});
    assert_eq!(declared(&hosts), [vec![dark.clone()], vec![dark.clone()]]);

    // A file that stays the same is read, and nothing is declared again.
    for _ in 0..3 {
        rt.frame(1.1);
        assert!(rt.state.follows_theme_file());
        assert!(rt.next_wake().is_some_and(|wake| wake.as_secs_f64() <= 1.));
    }
    assert!(declared(&hosts).iter().all(Vec::is_empty));

    // The desktop switches to a light theme.
    fs::write(&file, DESKTOP_LIGHT).unwrap();
    rt.frame(1.1);
    assert_eq!(rt.state.chrome.palette.ground, 0xf2efe8);
    assert!(!palette().dark);
    let light = json!({"background":"#f2efe8","foreground":"#233047","palette":["4=#3456a3"]});
    assert_eq!(declared(&hosts), [vec![light.clone()], vec![light]]);

    // While the desktop swaps its theme folder the file is gone, and what is written there
    // meanwhile may be no theme at all: the colours it had stay, on screen and on the hosts.
    fs::remove_file(&file).unwrap();
    for _ in 0..3 {
        rt.frame(1.1);
        assert_eq!(rt.state.chrome.palette.ground, 0xf2efe8, "while missing");
    }
    for (what, bytes) in [
        ("empty", b"".as_slice()),
        ("no colours", b"font-size = 13\n"),
        ("half written", b"background = #"),
        ("not text", &[0xff, 0xfe, 0x00, 0x80]),
    ] {
        fs::write(&file, bytes).unwrap();
        rt.frame(1.1);
        assert_eq!(rt.state.chrome.palette.ground, 0xf2efe8, "{what}");
        assert_eq!(palette().ground, 0xf2efe8, "{what}");
    }
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    rt.frame(1.1);
    assert_eq!(rt.state.chrome.palette.ground, 0xf2efe8, "a folder");
    fs::remove_dir(&file).unwrap();
    assert!(declared(&hosts).iter().all(Vec::is_empty));

    // The new theme arrives.
    fs::write(&file, DESKTOP_DARK).unwrap();
    rt.frame(1.1);
    assert_eq!(rt.state.chrome.palette.ground, 0x0c1119);
    assert!(palette().dark);
    assert_eq!(declared(&hosts), [vec![dark.clone()], vec![dark]]);

    // Following a file is no choice: nothing was saved, and the choice is what it was.
    assert_eq!(rt.state.settings.chrome_theme.id(), "desktop:Omarchy");
    assert!(!rt.state.settings_path.exists());
}

#[test]
fn a_theme_file_only_recolours_the_terminals_that_follow_the_chrome() {
    let (mut rt, hosts, file) = following_desktop_theme();
    declared(&hosts);
    rt.update(|s, _| {
        s.settings.terminal_theme = TerminalThemeChoice::FollowServer;
        s.term_theme = None;
    });
    fs::write(&file, DESKTOP_DARK).unwrap();
    rt.frame(1.1);
    assert_eq!(
        rt.state.chrome.palette.ground, 0x0c1119,
        "the chrome follows"
    );
    fs::write(&file, DESKTOP_LIGHT).unwrap();
    rt.frame(1.1);
    assert_eq!(rt.state.chrome.palette.ground, 0xf2efe8);
    assert_eq!(rt.state.term_theme, None);
    assert!(
        declared(&hosts).iter().all(Vec::is_empty),
        "Follow server declares nothing"
    );
}

#[test]
fn editing_a_custom_theme_file_shows_without_reopening_the_picker() {
    let mut ws = workspace();
    let dir = themes_dir_for(&ws.settings_path);
    fs::create_dir(&dir).unwrap();
    let file = dir.join("quiet.toml");
    fs::write(&file, "ground = '#182433'\nink = '#efefef'\n").unwrap();
    ws.theme_dirs = ThemeDirs {
        user: None,
        system: vec![],
        desktop: vec![],
    };
    ws.settings.chrome_theme = ChromeTheme::from_id("custom:quiet");
    ws.settings.terminal_theme = TerminalThemeChoice::FollowChrome;
    let rx = capture_host(&mut ws, 0);
    let mut rt = polled_runtime_at(ws, (640., 480.));
    assert_eq!(rt.state.chrome.palette.ground, 0x182433);
    assert_eq!(theme_messages(&rx).len(), 1);

    fs::write(&file, "ground = '#20304a'\nink = '#efefef'\n").unwrap();
    rt.frame(1.1);
    assert_eq!(rt.state.chrome.palette.ground, 0x20304a);
    assert_eq!(palette().ground, 0x20304a);
    let sent = theme_messages(&rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["background"], "#20304a");

    // A save caught half way keeps the colours of the last whole file.
    fs::write(&file, "ground = '#20").unwrap();
    rt.frame(1.1);
    assert_eq!(rt.state.chrome.palette.ground, 0x20304a);
    assert!(theme_messages(&rx).is_empty());
}

#[test]
fn a_builtin_theme_and_a_window_out_of_sight_read_no_file_and_ask_for_no_wake() {
    let (mut rt, hosts, file) = following_desktop_theme();
    fs::write(&file, DESKTOP_DARK).unwrap();
    rt.frame(2.);
    assert_eq!(rt.state.chrome.palette.ground, 0x0c1119);
    assert!(rt.state.follows_theme_file());
    assert!(rt.next_wake().is_some_and(|wake| wake.as_secs_f64() <= 1.));

    // Out of sight: the file is left alone, however long, and no timer runs.
    rt.set_live_visible(false);
    rt.frame(0.001);
    assert!(!rt.state.follows_theme_file());
    assert_eq!(rt.wake_deadline(), None);
    fs::write(&file, DESKTOP_LIGHT).unwrap();
    for _ in 0..3 {
        rt.frame(1.1);
        assert_eq!(rt.state.chrome.palette.ground, 0x0c1119);
        assert_eq!(rt.wake_deadline(), None);
    }
    // Back on screen: read at once, not a second later.
    rt.set_live_visible(true);
    rt.frame(0.001);
    assert_eq!(rt.state.chrome.palette.ground, 0xf2efe8);
    assert!(rt.state.follows_theme_file());
    declared(&hosts);

    // A built-in theme has no file to follow. The other slots' themes are not read either.
    rt.update(|s, tx| {
        s.settings.dark_chrome_theme = ChromeTheme::from_id("desktop:Omarchy");
        s.settings.light_chrome_theme = ChromeTheme::from_id("desktop:Omarchy");
        s.set_chrome(ChromeTheme::Midnight, tx);
    });
    rt.frame(0.001);
    assert_eq!(rt.state.chrome.palette.ground, 0x001528);
    assert!(!rt.state.follows_theme_file());
    assert_eq!(rt.wake_deadline(), None);
    declared(&hosts);
    fs::write(&file, DESKTOP_DARK).unwrap();
    for _ in 0..3 {
        rt.frame(1.1);
        assert_eq!(rt.state.chrome.palette.ground, 0x001528);
        assert!(!rt.state.follows_theme_file());
        assert_eq!(rt.wake_deadline(), None);
    }
    assert!(declared(&hosts).iter().all(Vec::is_empty));

    // A desktop's theme saved on another computer has no file here, and never will.
    rt.update(|s, tx| s.set_chrome(ChromeTheme::from_id("desktop:Elsewhere"), tx));
    for _ in 0..3 {
        rt.frame(1.1);
        assert_eq!(rt.state.chrome.palette.ground, 0x001528, "Midnight");
        assert!(!rt.state.follows_theme_file());
        assert_eq!(rt.wake_deadline(), None);
    }
    assert_eq!(rt.state.settings.chrome_theme.id(), "desktop:Elsewhere");

    // Choosing the desktop's theme again follows its file from the next frame.
    rt.update(|s, tx| s.set_chrome(ChromeTheme::from_id("desktop:Omarchy"), tx));
    rt.frame(0.001);
    assert_eq!(rt.state.chrome.palette.ground, 0x0c1119);
    assert!(rt.state.follows_theme_file());
}

#[test]
fn a_new_install_starts_with_the_desktops_theme_and_existing_settings_keep_theirs() {
    use crate::app::appearance::start_with_desktop_theme;
    let folder = crate::app::scratch::Folder::new("desktop-theme-install");
    let file = folder.join("ghostty.conf");
    let path = folder.join("workspace.json");
    let dirs = ThemeDirs {
        user: None,
        system: vec![],
        desktop: vec![
            ("Elsewhere", folder.join("not-installed.conf")),
            ("Omarchy", file.clone()),
        ],
    };
    let themes = |s: &Settings| {
        (
            s.chrome_theme.id().to_owned(),
            s.dark_chrome_theme.id().to_owned(),
            s.light_chrome_theme.id().to_owned(),
            s.terminal_theme.clone(),
        )
    };
    let defaults = themes(&Settings::default());
    let own = themes_dir_for(&path);

    // A new install on a desktop without a theme file, or with one that is no theme, starts
    // as it always did.
    let mut fresh = Settings::load(&path).unwrap();
    assert!(fresh.fresh_install);
    start_with_desktop_theme(&mut fresh, &own, &dirs);
    assert_eq!(themes(&fresh), defaults);
    fs::write(&file, "font-size = 13\n").unwrap();
    start_with_desktop_theme(&mut fresh, &own, &dirs);
    assert_eq!(themes(&fresh), defaults);

    // With one, every slot takes it and the terminals follow the chrome.
    fs::write(&file, DESKTOP_DARK).unwrap();
    start_with_desktop_theme(&mut fresh, &own, &dirs);
    let desktop = "desktop:Omarchy".to_owned();
    assert_eq!(
        themes(&fresh),
        (
            desktop.clone(),
            desktop.clone(),
            desktop.clone(),
            TerminalThemeChoice::FollowChrome
        )
    );
    assert!(fresh.match_system_appearance && !fresh.terminal_theme_chosen);
    assert!(!path.exists(), "a launch writes no settings file");

    // A file of the desktop's name in our own themes folder comes first.
    fs::create_dir_all(&own).unwrap();
    fs::write(
        own.join("omarchy.toml"),
        "name = \"Omarchy\"\nground = \"#0c1119\"\nink = \"#e6ebf2\"\naccent = \"#60a5fa\"\n",
    )
    .unwrap();
    let mut ours = Settings::load(&path).unwrap();
    start_with_desktop_theme(&mut ours, &own, &dirs);
    assert_eq!(ours.chrome_theme.id(), "custom:omarchy");
    assert_eq!(ours.terminal_theme, TerminalThemeChoice::FollowChrome);

    // The first save writes it like any other choice, and the next launch reads it back.
    fresh.save_merged(&path).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for key in ["chrome_theme", "dark_chrome_theme", "light_chrome_theme"] {
        assert_eq!(saved[key], "desktop:Omarchy", "{key}");
    }
    assert_eq!(saved["terminal_theme"], "follow_chrome");
    assert_eq!(saved["match_system_appearance"], true);
    let mut again = Settings::load(&path).unwrap();
    assert!(!again.fresh_install);
    assert_eq!(themes(&again), themes(&fresh));

    // Settings that exist are never changed, whatever they hold.
    again.chrome_theme = ChromeTheme::Midnight;
    again.dark_chrome_theme = ChromeTheme::from_id("s2-dark");
    again.light_chrome_theme = ChromeTheme::light_default();
    again.terminal_theme = TerminalThemeChoice::FollowServer;
    let before = themes(&again);
    start_with_desktop_theme(&mut again, &own, &dirs);
    assert_eq!(themes(&again), before);
    let mut existing: Settings = serde_json::from_value(json!({})).unwrap();
    start_with_desktop_theme(&mut existing, &own, &dirs);
    assert_eq!(themes(&existing), defaults);
}

/// A new install's window: no settings file, a desktop that keeps its theme in a file in the
/// window's own folder, and the launch's host captured.
fn new_install_on_a_desktop() -> (Workspace, usize, flume::Receiver<HostCommand>) {
    let scratch = crate::app::scratch::Folder::new("new-install");
    let path = scratch.join("workspace.json");
    let file = scratch.join("ghostty.conf");
    fs::write(&file, DESKTOP_DARK).unwrap();
    let dirs = || ThemeDirs {
        user: None,
        system: vec![],
        desktop: vec![("Omarchy", file.clone())],
    };
    let mut settings = Settings::load(&path).unwrap();
    assert!(settings.fresh_install);
    crate::app::appearance::start_with_desktop_theme(
        &mut settings,
        &themes_dir_for(&path),
        &dirs(),
    );
    let endpoint = "unix:///nonexistent/rex-test.sock";
    let options = Options::parse_from(["rex-rune", "--endpoint", endpoint]);
    let handle = rune::App::new(AppSpec::new("Rex", (1024., 700.), placeholder, view)).handle();
    let mut ws = Workspace::new(options, settings, path, handle, None);
    ws.test_folder = Some(scratch);
    ws.window_focused = true;
    // A test's window is built with no desktop listed; the app's has read the file by now.
    ws.theme_dirs = dirs();
    ws.chrome.library = rex_rune::chrome_theme::ThemeLibrary::scan(
        &themes_dir_for(&ws.settings_path),
        &ws.theme_dirs,
    );
    let index = ws.active;
    let host = capture_host(&mut ws, index);
    (ws, index, host)
}

/// The launch declares the desktop theme's terminal colours, and the server takes them, as
/// the host worker reports once `set_theme` is answered.
fn launch_and_let_the_server_take_the_theme(
    ws: Workspace,
    index: usize,
    host: &flume::Receiver<HostCommand>,
) -> Runtime<Workspace> {
    let mut rt = polled_runtime_at(ws, (640., 480.));
    rt.set_system_dark(true);
    rt.frame(1. / 60.);
    assert_eq!(rt.state.chrome.palette.ground, 0x0c1119);
    assert_eq!(
        theme_messages(host),
        [json!({"background":"#0c1119","foreground":"#e6ebf2","palette":["4=#60a5fa"]})],
        "Follow chrome declares the desktop theme's terminal colours"
    );
    assert!(!rt.state.settings.terminal_theme_declared);
    let model = rt.state.hosts[index].connection.model.clone();
    model.lock().unwrap().theme_declared = true;
    rt.update(move |s, tx| s.sync(index, tx));
    for _ in 0..3 {
        rt.frame(1.1);
    }
    rt
}

#[test]
fn a_server_that_takes_a_new_installs_theme_does_not_create_the_settings_file() {
    let on_disk = |path: &std::path::Path| -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    };
    let reset = || json!({});

    let (ws, index, host) = new_install_on_a_desktop();
    let mut rt = launch_and_let_the_server_take_the_theme(ws, index, &host);
    assert!(
        rt.state.settings.terminal_theme_declared,
        "this window remembers the declaration"
    );
    assert!(
        !rt.state.settings_path.exists(),
        "a launch that connected chose nothing, and writes no settings file"
    );
    assert!(theme_messages(&host).is_empty(), "declared once");
    // Neither does a new tab, whose layout carries the theme.
    rt.update(move |s, _| {
        s.new_terminal(index);
    });
    assert!(!rt.state.settings_path.exists());

    // The first thing a person chooses is saved, and the declaration with it.
    rt.update(|s, _| {
        s.settings.interface.tab_numbers = true;
        assert!(s.save());
    });
    let saved = on_disk(&rt.state.settings_path);
    assert_eq!(saved["terminal_theme_declared"], true);
    assert_eq!(saved["terminal_theme"], "follow_chrome");
    assert_eq!(saved["chrome_theme"], "desktop:Omarchy");
    // So Follow server resets what was declared, now and on every later launch.
    rt.update(|s, _| s.apply_theme(TerminalThemeChoice::FollowServer).unwrap());
    assert_eq!(theme_messages(&host), [reset()]);
    assert_eq!(
        relaunch(&rt.state).declared_theme(),
        Some(rexrs::api::terminal::SetTheme::new())
    );
    drop(rt);

    // Choosing a terminal theme is itself such a choice: Follow server straight after the
    // launch is saved with the declaration, and resets at once.
    let (ws, index, host) = new_install_on_a_desktop();
    let mut rt = launch_and_let_the_server_take_the_theme(ws, index, &host);
    assert!(!rt.state.settings_path.exists());
    rt.update(|s, _| s.apply_theme(TerminalThemeChoice::FollowServer).unwrap());
    let saved = on_disk(&rt.state.settings_path);
    assert_eq!(saved["terminal_theme_declared"], true);
    assert_eq!(saved["terminal_theme"], "follow_server");
    assert_eq!(saved["terminal_theme_chosen"], true);
    assert_eq!(theme_messages(&host), [reset()]);
    let again = relaunch(&rt.state);
    assert_eq!(
        again.declared_theme(),
        Some(rexrs::api::terminal::SetTheme::new())
    );
    drop(rt);

    // Once a settings file is there, the first declaration is saved at once, as it was.
    let (ws, index, host) = new_install_on_a_desktop();
    fs::write(&ws.settings_path, "{}").unwrap();
    let rt = launch_and_let_the_server_take_the_theme(ws, index, &host);
    assert_eq!(
        on_disk(&rt.state.settings_path)["terminal_theme_declared"],
        true
    );
}
