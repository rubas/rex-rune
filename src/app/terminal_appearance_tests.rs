//! Light and dark terminal themes that follow the system apart from the chrome (#514).
use super::*;
use crate::app::{
    appearance::{ChromeSlot, TerminalSlot},
    panel::SettingsSection,
    platform::appearance::{Answer, Desktop, answer},
    scratch::Folder,
    settings_nav::Page,
    theme::palette,
};
use rex_rune::settings::ChromeTheme;
use serde_json::{Value, json, to_value};
use std::fs;

const DAY: &str = "#f2efe8";
const NIGHT: &str = "#101418";
const TERMINAL: Page = Page::Section(SettingsSection::Terminal);

fn named(id: &str) -> TerminalThemeChoice {
    TerminalThemeChoice::Named(id.into())
}

/// A window whose own Ghostty folder holds a light theme, Day, and a dark one, Night. The
/// folder lives as long as what is returned with it.
fn day_and_night(hosts: usize) -> (Workspace, Folder) {
    let themes = Folder::new("terminal-slots");
    fs::write(
        themes.join("Day"),
        format!("background = {DAY}\nforeground = #233047\n"),
    )
    .unwrap();
    fs::write(
        themes.join("Night"),
        format!("background = {NIGHT}\nforeground = #d8dee9\n"),
    )
    .unwrap();
    let mut ws = workspace_hosts(hosts);
    ws.theme_dirs = themes_in(&themes);
    (ws, themes)
}

/// Ghostty themes read from `folder` alone, never from the computer the test runs on.
fn themes_in(folder: &Folder) -> ThemeDirs {
    ThemeDirs {
        user: Some(folder.to_path_buf()),
        system: vec![],
        desktop: vec![],
    }
}

/// Every theme a host was told to declare since the last look: the arguments, or none where
/// it was told to declare nothing.
fn told(rx: &flume::Receiver<HostCommand>) -> Vec<Option<Value>> {
    rx.try_iter()
        .filter_map(|command| match command {
            HostCommand::Theme(args) => Some(args.map(|args| to_value(args).unwrap())),
            _ => None,
        })
        .collect()
}

/// The backgrounds of the themes a host was told to declare since the last look.
fn backgrounds(rx: &flume::Receiver<HostCommand>) -> Vec<String> {
    told(rx)
        .into_iter()
        .map(|args| match args {
            Some(args) => args["background"].as_str().unwrap_or("none").to_owned(),
            None => "nothing".to_owned(),
        })
        .collect()
}

fn system(rt: &mut Runtime<Workspace>, dark: bool) {
    rt.set_system_dark(dark);
    rt.frame(1. / 60.);
}

fn frames(rt: &mut Runtime<Workspace>) {
    for _ in 0..90 {
        rt.frame(1. / 60.);
    }
}

/// Press the control keyed `key` on the Settings page, bringing it into view first.
fn press_row(rt: &mut Runtime<Workspace>, key: &str) {
    rt.update(|_, tx| tx.scroll_into_view(key));
    frames(rt);
    click(rt, key);
}

/// What the popup button keyed `key` shows as its value.
fn shown(rt: &Runtime<Workspace>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
        .label
        .unwrap_or_default()
}

fn open_themes(rt: &mut Runtime<Workspace>, slot: TerminalSlot) {
    rt.update(|s, tx| s.perform(Intent::ChooseThemeSlot(slot), tx));
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Themes(found)) if *found == slot
    ));
}

fn choose(rt: &mut Runtime<Workspace>, label: &str) {
    let row = rt
        .state
        .entries()
        .iter()
        .position(|e| e.label == label)
        .unwrap_or_else(|| panic!("no theme row {label}"));
    rt.update(|s, tx| s.perform(s.entries()[row].action.clone(), tx));
}

fn checked(rt: &Runtime<Workspace>) -> String {
    rt.state
        .entries()
        .into_iter()
        .find(|e| e.current)
        .expect("a checked theme")
        .label
}

/// Settings open on Terminal, in a window that has drawn its first frame under a dark system.
fn terminal_settings(mut ws: Workspace) -> Runtime<Workspace> {
    ws.perform(Intent::Settings, &mut rune::Tx::default());
    ws.open_section(SettingsSection::Terminal);
    let mut rt = polled_runtime_at(ws, (1024., 700.));
    // The fixture's first layout schedules a window-size save on the real clock.
    rt.update(|s, _| s.resized = None);
    system(&mut rt, true);
    frames(&mut rt);
    rt
}

#[test]
fn the_system_switches_between_a_light_and_a_dark_terminal_theme_and_leaves_the_chrome() {
    let (mut ws, _themes) = day_and_night(2);
    let hosts = [capture_host(&mut ws, 0), capture_host(&mut ws, 1)];
    ws.apply_theme(named("Night")).unwrap();
    for host in &hosts {
        assert_eq!(backgrounds(host), [NIGHT]);
    }
    let mut rt = terminal_settings(ws);
    assert!(hosts.iter().all(|host| told(host).is_empty()));
    assert!(has(&rt, "terminal-theme"));
    assert!(!has(&rt, TerminalSlot::LIGHT_KEY) && !has(&rt, TerminalSlot::DARK_KEY));

    // The pair is one of the Theme's choices. Choosing it changes no colours: a slot nobody
    // chose declares the theme there was.
    assert_eq!(shown(&rt, "terminal-theme"), "Night");
    press_row(&mut rt, "terminal-theme");
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Themes(TerminalSlot::Manual))
    ));
    assert_eq!(checked(&rt), "Night");
    let pair = rt
        .state
        .entries()
        .into_iter()
        .find(|e| e.label == "Match system appearance")
        .expect("the pair is offered for the one Theme");
    assert_eq!((&*pair.group, &*pair.detail), ("System", ""));
    choose(&mut rt, "Match system appearance");
    frames(&mut rt);
    assert!(
        matches!(
            rt.state.panel.as_ref().map(|p| &p.kind),
            Some(PanelKind::Settings)
        ),
        "choosing goes back to Settings"
    );
    assert!(rt.state.settings.match_system_terminal_theme);
    assert_eq!(rt.state.current_terminal_slot(), TerminalSlot::Dark);
    assert!(hosts.iter().all(|host| told(host).is_empty()));
    assert_eq!(shown(&rt, "terminal-theme"), "Match system appearance");
    assert_eq!(shown(&rt, TerminalSlot::LIGHT_KEY), "Night");
    assert_eq!(shown(&rt, TerminalSlot::DARK_KEY), "Night");
    assert!(
        !rt.state.settings.match_system_appearance,
        "the chrome's own switch is another setting"
    );

    // A theme for the appearance that is not in effect is saved and not declared.
    press_row(&mut rt, TerminalSlot::LIGHT_KEY);
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Themes(TerminalSlot::Light))
    ));
    assert_eq!(
        rt.state.panel.as_ref().unwrap().title,
        "Light terminal theme"
    );
    assert_eq!(checked(&rt), "Night", "until chosen, the manual theme");
    assert!(
        rt.state
            .entries()
            .iter()
            .all(|e| e.label != "Match system appearance"),
        "a slot holds a theme, never another pair"
    );
    choose(&mut rt, "Day");
    frames(&mut rt);
    assert!(
        matches!(
            rt.state.panel.as_ref().map(|p| &p.kind),
            Some(PanelKind::Settings)
        ),
        "choosing goes back to Settings"
    );
    assert_eq!(rt.state.settings.light_terminal_theme, Some(named("Day")));
    assert_eq!(rt.state.settings.dark_terminal_theme, None);
    assert_eq!(rt.state.settings.terminal_theme, named("Night"));
    assert_eq!(shown(&rt, TerminalSlot::LIGHT_KEY), "Day");
    assert_eq!(shown(&rt, TerminalSlot::DARK_KEY), "Night");
    assert_eq!(
        rt.state.term_theme.as_ref().unwrap().background,
        Some(0x101418)
    );
    assert!(hosts.iter().all(|host| told(host).is_empty()));

    // The system goes light: every host is told once, and the chrome does not move.
    let ground = palette().ground;
    system(&mut rt, false);
    assert_eq!(rt.state.current_terminal_slot(), TerminalSlot::Light);
    for host in &hosts {
        assert_eq!(backgrounds(host), [DAY]);
    }
    assert_eq!(
        rt.state.term_theme.as_ref().unwrap().background,
        Some(0xf2efe8)
    );
    assert_eq!(palette().ground, ground);
    assert!(palette().dark, "the manual chrome theme stays");
    assert_eq!(rt.state.current_chrome_slot(), ChromeSlot::Manual);
    system(&mut rt, false);
    frames(&mut rt);
    assert!(
        hosts.iter().all(|host| told(host).is_empty()),
        "told once per change"
    );

    // And dark again.
    system(&mut rt, true);
    for host in &hosts {
        assert_eq!(backgrounds(host), [NIGHT]);
    }

    // A theme for the appearance in effect is declared at once.
    open_themes(&mut rt, TerminalSlot::Dark);
    assert_eq!(checked(&rt), "Night");
    choose(&mut rt, "Midnight");
    assert_eq!(
        rt.state.settings.dark_terminal_theme,
        Some(named("rex/midnight"))
    );
    for host in &hosts {
        assert_eq!(
            told(host),
            [Some(json!({"background":"#001528","scheme":"dark"}))]
        );
    }
    assert_eq!(
        rt.state.settings.terminal_theme,
        named("Night"),
        "the manual theme is left alone by the slots"
    );

    // What was saved is what a second launch reads.
    let saved = Settings::load(&rt.state.settings_path).unwrap();
    assert!(saved.match_system_terminal_theme && saved.terminal_theme_chosen);
    assert_eq!(saved.light_terminal_theme, Some(named("Day")));
    assert_eq!(saved.dark_terminal_theme, Some(named("rex/midnight")));
    assert_eq!(saved.terminal_theme, named("Night"));

    // Any other Theme is one theme again, with both slots kept for the next time.
    frames(&mut rt);
    press_row(&mut rt, "terminal-theme");
    assert_eq!(
        checked(&rt),
        "Match system appearance",
        "the pair is the Theme, not the theme it stands in for"
    );
    choose(&mut rt, "Night");
    frames(&mut rt);
    assert!(!rt.state.settings.match_system_terminal_theme);
    assert_eq!(rt.state.current_terminal_slot(), TerminalSlot::Manual);
    for host in &hosts {
        assert_eq!(backgrounds(host), [NIGHT]);
    }
    assert_eq!(shown(&rt, "terminal-theme"), "Night");
    assert!(!has(&rt, TerminalSlot::LIGHT_KEY) && !has(&rt, TerminalSlot::DARK_KEY));
    system(&mut rt, false);
    assert!(
        hosts.iter().all(|host| told(host).is_empty()),
        "a manual theme does not follow the system"
    );
    let raw: Value = serde_json::from_slice(&fs::read(&rt.state.settings_path).unwrap()).unwrap();
    assert!(raw.get("match_system_terminal_theme").is_none());
    assert_eq!(raw["light_terminal_theme"], "named:Day");
    assert_eq!(raw["dark_terminal_theme"], "named:rex/midnight");
    assert_eq!(raw["terminal_theme"], "named:Night");
}

/// A second launch on what `ws` saved, reading themes from `themes`, with its one host's
/// commands captured before any frame is drawn.
fn launch_again(ws: &Workspace, themes: &Folder) -> (Workspace, flume::Receiver<HostCommand>) {
    let mut again = relaunch(ws);
    again.theme_dirs = themes_in(themes);
    let rx = capture_host(&mut again, 0);
    (again, rx)
}

#[test]
fn nothing_is_declared_at_launch_until_the_system_says_which_it_is() {
    let (mut ws, themes) = day_and_night(1);
    ws.settings.match_system_terminal_theme = true;
    ws.settings.light_terminal_theme = Some(named("Day"));
    ws.settings.dark_terminal_theme = Some(named("Night"));
    ws.settings.terminal_theme = TerminalThemeChoice::RexDefault;
    ws.settings.terminal_theme_declared = true;
    ws.save();

    // Before the first native frame the system has not said which it is.
    let (again, rx) = launch_again(&ws, &themes);
    assert_eq!(
        again.term_theme, None,
        "no provisional theme: neither slot's, nor the manual one"
    );
    assert_eq!(
        again.declared_theme(),
        None,
        "and not Rex's own colours either, which a host that connects now would reset to"
    );
    // The headless window's first frames report a dark system.
    let mut rt = polled_runtime_at(again, (640., 480.));
    assert_eq!(backgrounds(&rx), [NIGHT], "the dark slot, told once");
    assert_eq!(
        rt.state
            .declared_theme()
            .map(|args| to_value(args).unwrap()),
        Some(json!({"background": NIGHT, "foreground": "#d8dee9"})),
        "what a host that connects later is given"
    );
    system(&mut rt, false);
    assert_eq!(backgrounds(&rx), [DAY]);
    drop(rt);

    // A slot that follows the server has no theme to resolve, and still owes the reset of
    // a client that once declared a theme.
    ws.settings.dark_terminal_theme = Some(TerminalThemeChoice::FollowServer);
    ws.save();
    let (again, rx) = launch_again(&ws, &themes);
    assert_eq!(again.declared_theme(), None);
    let mut rt = polled_runtime_at(again, (640., 480.));
    assert_eq!(told(&rx), [Some(json!({}))], "Rex's own colours, once");
    assert_eq!(rt.state.term_theme, None);
    system(&mut rt, false);
    assert_eq!(backgrounds(&rx), [DAY]);
    system(&mut rt, true);
    assert_eq!(told(&rx), [Some(json!({}))]);
    drop(rt);

    // A client that never declared a theme sends nothing for Follow server.
    ws.settings.terminal_theme_declared = false;
    ws.save();
    let (again, rx) = launch_again(&ws, &themes);
    let mut rt = polled_runtime_at(again, (640., 480.));
    assert!(told(&rx).is_empty());
    system(&mut rt, false);
    assert_eq!(backgrounds(&rx), [DAY]);
    system(&mut rt, true);
    assert_eq!(told(&rx), [None], "Follow server stops declaring");
}

#[test]
fn a_desktop_with_no_preference_declares_the_light_terminal_theme() {
    let (mut ws, _themes) = day_and_night(1);
    ws.settings.match_system_terminal_theme = true;
    ws.settings.light_terminal_theme = Some(named("Day"));
    ws.settings.dark_terminal_theme = Some(named("Night"));
    ws.chrome.desktop = Desktop::Neither;
    let rx = capture_host(&mut ws, 0);
    let mut rt = polled_runtime_at(ws, (640., 480.));
    // Rune answers dark where a Linux desktop states no preference.
    system(&mut rt, true);
    assert_eq!(rt.state.current_terminal_slot(), TerminalSlot::Light);
    assert_eq!(backgrounds(&rx), [DAY]);
}

/// A second launch on what `ws` saved, on a desktop that is asked which it is and has not
/// answered: Rune's first frames draw its dark stand-in meanwhile.
fn launch_on_a_slow_desktop(
    ws: &Workspace,
    themes: &Folder,
) -> (Runtime<Workspace>, flume::Receiver<HostCommand>) {
    let (mut again, rx) = launch_again(ws, themes);
    again.chrome.desktop_answers = true;
    let mut rt = polled_runtime_at(again, (640., 480.));
    rt.update(|s, _| s.resized = None);
    system(&mut rt, true);
    frames(&mut rt);
    (rt, rx)
}

/// The desktop answers and the window is polled before Rune has redrawn, as an idle window
/// is: what Rune says about light or dark is still the dark it drew with. The answer lasts
/// as long as what is returned.
fn answers(rt: &mut Runtime<Workspace>, desktop: Desktop) -> Answer {
    let answered = answer(desktop);
    rt.frame(1. / 60.);
    answered
}

#[test]
fn a_slow_desktop_is_declared_nothing_until_it_answers() {
    let (mut ws, themes) = day_and_night(1);
    ws.settings.match_system_terminal_theme = true;
    ws.settings.light_terminal_theme = Some(named("Day"));
    ws.settings.dark_terminal_theme = Some(named("Night"));
    ws.settings.terminal_theme_declared = true;
    ws.save();

    // A light desktop whose portal is slow: no dark theme first, and no reset either.
    {
        let (mut rt, rx) = launch_on_a_slow_desktop(&ws, &themes);
        assert!(told(&rx).is_empty(), "Rune's dark is not the desktop's");
        assert_eq!(rt.state.term_theme, None);
        assert_eq!(
            rt.state.declared_theme(),
            None,
            "a host that connects meanwhile is declared nothing"
        );
        // The answer is heard on a poll that comes before Rune repaints, so Rune still says
        // dark. The desktop said light, and light is what is declared.
        let _light = answers(&mut rt, Desktop::Light);
        assert_eq!(
            backgrounds(&rx),
            [DAY],
            "the light theme, told once, and never the dark one Rune still reports"
        );
        assert_eq!(rt.state.current_terminal_slot(), TerminalSlot::Light);
        frames(&mut rt);
        assert!(told(&rx).is_empty(), "Rune's stale dark changes nothing");
        // Rune repaints light: nothing new.
        system(&mut rt, false);
        frames(&mut rt);
        assert!(told(&rx).is_empty());
        // From then on the desktop is followed as it always was.
        let _dark = answers(&mut rt, Desktop::Dark);
        assert_eq!(backgrounds(&rx), [NIGHT]);
        system(&mut rt, true);
        assert!(told(&rx).is_empty());
    }

    // A dark desktop answers what Rune drew already, and is still declared its theme.
    {
        let (mut rt, rx) = launch_on_a_slow_desktop(&ws, &themes);
        assert!(told(&rx).is_empty());
        let _dark = answers(&mut rt, Desktop::Dark);
        assert_eq!(backgrounds(&rx), [NIGHT]);
    }

    // A desktop with no preference is drawn light, while Rune goes on answering dark.
    {
        let (mut rt, rx) = launch_on_a_slow_desktop(&ws, &themes);
        assert!(told(&rx).is_empty());
        let _neither = answers(&mut rt, Desktop::Neither);
        assert_eq!(rt.state.current_terminal_slot(), TerminalSlot::Light);
        assert_eq!(backgrounds(&rx), [DAY]);
        frames(&mut rt);
        assert!(told(&rx).is_empty());
    }

    // The Follow server reset waits for the answer too: a light desktop whose dark slot
    // follows the server is never reset to the server's colours on the way to its theme.
    ws.settings.dark_terminal_theme = Some(TerminalThemeChoice::FollowServer);
    ws.save();
    {
        let (mut rt, rx) = launch_on_a_slow_desktop(&ws, &themes);
        assert!(told(&rx).is_empty());
        let _light = answers(&mut rt, Desktop::Light);
        assert_eq!(backgrounds(&rx), [DAY]);
    }
    {
        let (mut rt, rx) = launch_on_a_slow_desktop(&ws, &themes);
        let _dark = answers(&mut rt, Desktop::Dark);
        assert_eq!(told(&rx), [Some(json!({}))], "Rex's own colours, once");
    }
}

#[test]
fn a_chrome_that_follows_a_slow_desktop_declares_its_pair_when_the_desktop_answers() {
    let (mut ws, themes) = day_and_night(1);
    ws.settings.match_system_appearance = true;
    ws.settings.light_chrome_theme = ChromeTheme::from_id("catppuccin_latte");
    ws.settings.dark_chrome_theme = ChromeTheme::from_id("s2-dark");
    ws.settings.terminal_theme = TerminalThemeChoice::FollowChrome;
    ws.settings.terminal_theme_chosen = true;
    ws.save();

    {
        let (mut rt, rx) = launch_on_a_slow_desktop(&ws, &themes);
        assert!(told(&rx).is_empty(), "not the dark chrome's pair first");
        assert_eq!(rt.state.declared_theme(), None);
        // Heard before Rune repaints, while it still says dark.
        let _light = answers(&mut rt, Desktop::Light);
        assert_eq!(rt.state.current_chrome_slot(), ChromeSlot::Light);
        assert!(!palette().dark, "the chrome goes light with the answer");
        let latte = rt.state.chrome_choice(ChromeSlot::Light).1.terminal.clone();
        assert_eq!(told(&rx), [Some(to_value(latte.args()).unwrap())]);
        system(&mut rt, false);
        frames(&mut rt);
        assert!(told(&rx).is_empty());
    }

    let (mut rt, rx) = launch_on_a_slow_desktop(&ws, &themes);
    let _dark = answers(&mut rt, Desktop::Dark);
    assert_eq!(backgrounds(&rx), ["#0c1119"], "S2Code Dark's pair");
}

#[test]
fn a_theme_chosen_before_the_system_has_said_is_declared_when_it_does() {
    let (mut ws, _themes) = day_and_night(1);
    ws.settings.match_system_appearance = true;
    ws.settings.light_chrome_theme = ChromeTheme::from_id("catppuccin_latte");
    ws.settings.dark_chrome_theme = ChromeTheme::from_id("s2-dark");
    let rx = capture_host(&mut ws, 0);
    ws.apply_theme(named("Night")).unwrap();
    assert_eq!(backgrounds(&rx), [NIGHT], "a named theme waits for nothing");

    // Follow chrome under a chrome that follows the system is a guess until the system has
    // said: no theme is held as declared, so the first frame declares the one it is.
    ws.apply_theme(TerminalThemeChoice::FollowChrome).unwrap();
    assert_eq!(ws.term_theme, None);
    assert_eq!(ws.declared_theme(), None);
    assert_eq!(told(&rx), [None]);
    // The headless window's first frames report a dark system.
    let mut rt = polled_runtime_at(ws, (640., 480.));
    rt.update(|s, _| s.resized = None);
    assert_eq!(
        backgrounds(&rx),
        ["#0c1119"],
        "S2Code Dark's pair, told once"
    );
    system(&mut rt, false);
    let latte = rt.state.chrome_choice(ChromeSlot::Light).1.terminal.clone();
    assert_eq!(told(&rx), [Some(to_value(latte.args()).unwrap())]);
}

#[test]
fn the_chromes_switch_leaves_a_named_terminal_theme_as_it_was_declared() {
    let (mut ws, themes) = day_and_night(1);
    ws.settings.match_system_terminal_theme = true;
    ws.settings.light_terminal_theme = Some(named("Day"));
    ws.settings.dark_terminal_theme = Some(named("Night"));
    ws.settings.terminal_theme_declared = true;
    let rx = capture_host(&mut ws, 0);
    let mut rt = polled_runtime_at(ws, (640., 480.));
    rt.update(|s, _| s.resized = None);
    system(&mut rt, true);
    assert_eq!(backgrounds(&rx), [NIGHT]);

    // Its file is gone since. The chrome's own switch moves no terminal slot, so the file
    // is not read again and the terminals keep the theme they were declared.
    fs::remove_file(themes.join("Night")).unwrap();
    for follows in [true, false] {
        rt.update(|s, tx| s.toggle_system_appearance(tx));
        frames(&mut rt);
        assert_eq!(rt.state.settings.match_system_appearance, follows);
        assert!(told(&rx).is_empty(), "nothing is declared again");
        assert_eq!(
            rt.state.term_theme.as_ref().unwrap().background,
            Some(0x101418)
        );
        assert!(
            rt.state.notices.iter().all(|n| !n.text.contains("Night")),
            "{:?}",
            rt.state.notices.iter().map(|n| &n.text).collect::<Vec<_>>()
        );
    }

    // A slot that follows the chrome still takes the chrome the switch brings.
    rt.update(|s, _| s.settings.dark_chrome_theme = ChromeTheme::from_id("s2-dark"));
    open_themes(&mut rt, TerminalSlot::Dark);
    choose(&mut rt, "Follow chrome");
    assert_eq!(backgrounds(&rx), ["#001528"], "the manual chrome, Midnight");
    rt.update(|s, tx| s.toggle_system_appearance(tx));
    assert_eq!(backgrounds(&rx), ["#0c1119"], "S2Code Dark, told once");
}

#[test]
fn a_slot_can_follow_the_chrome_while_the_other_names_a_theme() {
    let (mut ws, _themes) = day_and_night(1);
    ws.settings.match_system_appearance = true;
    ws.settings.light_chrome_theme = ChromeTheme::from_id("catppuccin_latte");
    ws.settings.dark_chrome_theme = ChromeTheme::from_id("s2-dark");
    ws.settings.match_system_terminal_theme = true;
    ws.settings.light_terminal_theme = Some(TerminalThemeChoice::FollowChrome);
    ws.settings.dark_terminal_theme = Some(named("Night"));
    ws.settings.terminal_theme_chosen = true;
    let rx = capture_host(&mut ws, 0);
    // The headless window's first frames report a dark system.
    let mut rt = polled_runtime_at(ws, (640., 480.));
    rt.update(|s, _| s.resized = None);
    assert_eq!(backgrounds(&rx), [NIGHT]);

    system(&mut rt, false);
    assert!(!palette().dark);
    let latte = rt.state.chrome_choice(ChromeSlot::Light).1.terminal.clone();
    assert_eq!(
        told(&rx),
        [Some(to_value(latte.args()).unwrap())],
        "the light chrome's pair, told once and not once by each switch"
    );

    system(&mut rt, true);
    assert_eq!(palette().ground, 0x0c1119, "S2Code Dark");
    assert_eq!(
        backgrounds(&rx),
        [NIGHT],
        "the dark slot names its own theme, whatever the dark chrome pairs with"
    );

    // A palette chosen for the dark chrome leaves the named terminal theme alone.
    rt.update(|s, tx| s.set_chrome(ChromeTheme::Midnight, tx));
    assert_eq!(rt.state.current_chrome_slot(), ChromeSlot::Dark);
    assert_eq!(palette().ground, 0x001528);
    assert!(told(&rx).is_empty());

    // In light, the slot follows a new light palette at once.
    system(&mut rt, false);
    assert_eq!(told(&rx).len(), 1);
    rt.update(|s, tx| s.set_chrome(ChromeTheme::from_id("merino-light"), tx));
    let merino = rt.state.chrome_choice(ChromeSlot::Light).1.terminal.clone();
    assert_ne!(merino, latte);
    assert_eq!(told(&rx), [Some(to_value(merino.args()).unwrap())]);

    // The picker names the chrome each slot would follow, not only the one drawn now.
    let follow_chrome = |rt: &Runtime<Workspace>| {
        rt.state
            .entries()
            .into_iter()
            .find(|e| e.label == "Follow chrome")
            .unwrap()
    };
    open_themes(&mut rt, TerminalSlot::Light);
    assert_eq!(checked(&rt), "Follow chrome");
    assert_eq!(follow_chrome(&rt).detail, "Merino Light");
    open_themes(&mut rt, TerminalSlot::Dark);
    assert_eq!(checked(&rt), "Night");
    assert_eq!(follow_chrome(&rt).detail, "Midnight");
}

#[test]
fn an_unchosen_terminal_theme_still_takes_a_chosen_palettes_pair_in_both_slots() {
    let (mut ws, _themes) = day_and_night(1);
    // As a hand-edited file has it: the pair on, and no theme ever chosen.
    ws.settings.match_system_terminal_theme = true;
    let rx = capture_host(&mut ws, 0);
    let mut rt = polled_runtime_at(ws, (640., 480.));
    rt.update(|s, _| s.resized = None);
    system(&mut rt, true);
    assert!(told(&rx).is_empty(), "Follow server, never declared");

    rt.update(|s, tx| s.set_chrome(ChromeTheme::from_id("s2-dark"), tx));
    assert_eq!(
        rt.state.settings.terminal_theme,
        TerminalThemeChoice::FollowChrome
    );
    assert_eq!(rt.state.settings.light_terminal_theme, None);
    assert_eq!(backgrounds(&rx), ["#0c1119"]);
    system(&mut rt, false);
    assert!(
        told(&rx).is_empty(),
        "both slots are the manual theme, so the system changes nothing"
    );
}

#[test]
fn a_followed_theme_file_recolours_only_the_slot_that_follows_the_chrome() {
    const DESKTOP_DARK: &str = "background = #0c1119\nforeground = #e6ebf2\npalette = 4=#60a5fa\n";
    const DESKTOP_LIGHT: &str = "background = #f7f3ea\nforeground = #233047\npalette = 4=#3456a3\n";
    let (mut ws, _themes) = day_and_night(1);
    let file = ws.settings_path.with_file_name("ghostty.conf");
    fs::write(&file, DESKTOP_DARK).unwrap();
    ws.theme_dirs.desktop = vec![("Omarchy", file.clone())];
    ws.settings.terminal_theme_chosen = true;
    ws.set_chrome(
        ChromeTheme::from_id("desktop:Omarchy"),
        &mut rune::Tx::default(),
    );
    ws.settings.match_system_terminal_theme = true;
    ws.settings.light_terminal_theme = Some(TerminalThemeChoice::FollowChrome);
    ws.settings.dark_terminal_theme = Some(named("Night"));
    let rx = capture_host(&mut ws, 0);
    let mut rt = polled_runtime_at(ws, (640., 480.));
    rt.update(|s, _| s.resized = None);

    // Dark: the named theme, and the desktop's file changing under the chrome sends nothing.
    system(&mut rt, true);
    assert_eq!(backgrounds(&rx), [NIGHT]);
    assert!(rt.state.follows_theme_file());
    fs::write(&file, DESKTOP_LIGHT).unwrap();
    rt.frame(1.1);
    assert_eq!(
        rt.state.chrome.palette.ground, 0xf7f3ea,
        "the chrome follows"
    );
    assert!(told(&rx).is_empty());
    assert_eq!(
        rt.state.term_theme.as_ref().unwrap().background,
        Some(0x101418)
    );

    // Light: the slot follows the chrome, so it takes the file as it is now, and each
    // later change of it as it is read.
    system(&mut rt, false);
    assert_eq!(backgrounds(&rx), ["#f7f3ea"]);
    fs::write(&file, DESKTOP_DARK).unwrap();
    rt.frame(1.1);
    assert_eq!(rt.state.chrome.palette.ground, 0x0c1119);
    assert_eq!(backgrounds(&rx), ["#0c1119"]);
    rt.frame(1.1);
    assert!(told(&rx).is_empty(), "an unchanged file declares nothing");

    // A file caught half written keeps the colours it had, on the hosts too.
    fs::write(&file, "background = #").unwrap();
    rt.frame(1.1);
    assert!(told(&rx).is_empty());

    // Dark again: the named theme, whatever the file holds.
    system(&mut rt, true);
    assert_eq!(backgrounds(&rx), [NIGHT]);
}

#[test]
fn a_slots_theme_that_cannot_be_read_is_reported_and_stays_chosen() {
    let (mut ws, themes) = day_and_night(1);
    ws.settings.match_system_terminal_theme = true;
    ws.settings.light_terminal_theme = Some(named("Day"));
    ws.settings.dark_terminal_theme = Some(named("Night"));
    ws.settings.terminal_theme_declared = true;
    let rx = capture_host(&mut ws, 0);
    let mut rt = polled_runtime_at(ws, (640., 480.));
    rt.update(|s, _| s.resized = None);
    system(&mut rt, true);
    assert_eq!(backgrounds(&rx), [NIGHT]);

    fs::remove_file(themes.join("Day")).unwrap();
    system(&mut rt, false);
    assert_eq!(rt.state.term_theme, None);
    assert_eq!(
        told(&rx),
        [Some(json!({}))],
        "as at launch: the server's colours, not the other appearance's theme"
    );
    assert!(
        rt.state
            .notices
            .iter()
            .any(|n| n.text.contains("Day") && n.text.contains("following the server's colours")),
        "{:?}",
        rt.state.notices.iter().map(|n| &n.text).collect::<Vec<_>>()
    );
    assert_eq!(rt.state.settings.light_terminal_theme, Some(named("Day")));

    // Its file is back the next time the system comes round to it.
    system(&mut rt, true);
    assert_eq!(backgrounds(&rx), [NIGHT]);
    fs::write(themes.join("Day"), format!("background = {DAY}\n")).unwrap();
    system(&mut rt, false);
    assert_eq!(backgrounds(&rx), [DAY]);

    // Choosing a theme that is not there changes nothing, in either slot.
    let before = rt.state.settings.dark_terminal_theme.clone();
    open_themes(&mut rt, TerminalSlot::Dark);
    rt.update(|s, _| assert!(s.apply_theme(named("Gone")).is_err()));
    assert_eq!(rt.state.settings.dark_terminal_theme, before);
    assert!(told(&rx).is_empty());
}

#[test]
fn the_light_and_dark_rows_are_found_before_they_are_drawn_and_land_on_theme() {
    let (ws, _themes) = day_and_night(1);
    let mut rt = terminal_settings(ws);
    let find = |rt: &mut Runtime<Workspace>, label: &str| {
        rt.update(|s, tx| {
            s.settings_nav.search = rune::TextEdit::new(label);
            s.settings_search_changed();
            let hit = s
                .settings_nav
                .hits()
                .iter()
                .position(|hit| hit.row && hit.page == TERMINAL && hit.label == label)
                .unwrap_or_else(|| panic!("{label} is not found on Terminal"));
            s.open_settings_hit(hit, tx);
        });
        rt.frame(1. / 60.);
        assert!(has(rt, "settings-found"), "{label} lands on a row");
    };
    // The marked row is the one holding the control a hit names or stands in for.
    let marked = |rt: &Runtime<Workspace>| {
        let elements = rt.elements();
        let mark = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("settings-found"))
            .unwrap()
            .rect;
        let middle = mark[1] + mark[3] / 2.;
        elements
            .iter()
            .filter(|e| !e.exiting && matches!(e.role, "switch" | "combobox"))
            .find(|e| e.rect[1] <= middle && middle <= e.rect[1] + e.rect[3])
            .and_then(|e| e.key.clone())
            .unwrap_or_default()
    };

    for label in ["Light theme", "Dark theme"] {
        find(&mut rt, label);
        assert_eq!(
            marked(&rt),
            "terminal-theme",
            "{label} is not drawn yet: Theme, which turns it on, is marked"
        );
    }
    find(&mut rt, "Theme");
    assert_eq!(marked(&rt), "terminal-theme");

    rt.update(|s, tx| s.match_terminal_theme_to_system(tx));
    frames(&mut rt);
    find(&mut rt, "Light theme");
    assert_eq!(marked(&rt), TerminalSlot::LIGHT_KEY);
    find(&mut rt, "Dark theme");
    assert_eq!(marked(&rt), TerminalSlot::DARK_KEY);
    find(&mut rt, "Theme");
    assert_eq!(marked(&rt), "terminal-theme");

    // The Interface page's rows of the same names are still the first found, and the words
    // of its switch also find the terminal's Theme, where the pair is chosen.
    for label in ["Match system appearance", "Light theme", "Dark theme"] {
        rt.update(|s, _| {
            s.settings_nav.search = rune::TextEdit::new(label);
            s.settings_search_changed();
            let hits = s.settings_nav.hits();
            assert_eq!(hits[0].label, label);
            assert_eq!(hits[0].page, Page::Section(SettingsSection::Interface));
            let on_terminal = if label == "Match system appearance" {
                "Theme"
            } else {
                label
            };
            assert!(
                hits.iter()
                    .any(|hit| hit.page == TERMINAL && hit.label == on_terminal),
                "{label} finds {on_terminal} on Terminal too"
            );
        });
    }
}

#[test]
fn change_terminal_theme_in_commands_opens_the_slot_in_effect() {
    let (mut ws, _themes) = day_and_night(1);
    ws.settings.match_system_terminal_theme = true;
    ws.settings.dark_terminal_theme = Some(named("Night"));
    let rx = capture_host(&mut ws, 0);
    let mut rt = polled_runtime_at(ws, (640., 480.));
    rt.update(|s, _| s.resized = None);
    assert_eq!(backgrounds(&rx), [NIGHT]);
    system(&mut rt, false);
    assert_eq!(
        told(&rx),
        [None],
        "the light slot is still the manual theme, Follow server"
    );

    rt.update(|s, tx| s.perform(Intent::ChooseTheme, tx));
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Themes(TerminalSlot::Light))
    ));
    assert_eq!(checked(&rt), "Follow server");
    choose(&mut rt, "Day");
    assert_eq!(rt.state.settings.light_terminal_theme, Some(named("Day")));
    assert_eq!(
        rt.state.settings.terminal_theme,
        TerminalThemeChoice::FollowServer
    );
    assert_eq!(backgrounds(&rx), [DAY]);

    // Without the pair it is the one theme, as it always was.
    open_themes(&mut rt, TerminalSlot::Manual);
    choose(&mut rt, "Follow server");
    assert!(!rt.state.settings.match_system_terminal_theme);
    assert_eq!(told(&rx), [None]);
    rt.update(|s, tx| s.perform(Intent::ChooseTheme, tx));
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Themes(TerminalSlot::Manual))
    ));
    assert_eq!(rt.state.panel.as_ref().unwrap().title, "Terminal theme");
    choose(&mut rt, "Night");
    assert_eq!(rt.state.settings.terminal_theme, named("Night"));
    assert_eq!(rt.state.settings.light_terminal_theme, Some(named("Day")));
    assert_eq!(backgrounds(&rx), [NIGHT]);
}

#[test]
fn a_slot_chosen_in_one_window_survives_another_windows_saves() {
    let (mut seed, themes) = day_and_night(1);
    seed.settings.terminal_theme = named("Night");
    seed.settings.save(&seed.settings_path).unwrap();
    let mut chooser = relaunch_owning(&mut seed);
    chooser.theme_dirs = themes_in(&themes);
    drop(seed);
    let mut idle = relaunch(&chooser);

    let mut tx = rune::Tx::default();
    chooser.perform(Intent::ThemeMatchSystem, &mut tx);
    chooser.perform(Intent::ChooseThemeSlot(TerminalSlot::Light), &mut tx);
    chooser.apply_theme(named("Day")).unwrap();
    for _ in 0..2 {
        idle.viewport = [900., 600.];
        idle.resized = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        assert_eq!(idle.save_window_size(), None);
        idle.save();
    }

    let saved = Settings::load(&chooser.settings_path).unwrap();
    assert!(saved.match_system_terminal_theme);
    assert_eq!(saved.light_terminal_theme, Some(named("Day")));
    assert_eq!(saved.dark_terminal_theme, None);
    assert_eq!(saved.terminal_theme, named("Night"));
    assert_eq!(saved.window_size, Some([900., 600.]));
}

/// Real-font captures of the pair in Settings and of the Theme picker that offers it. Run
/// alone with `REX_TEST_SNAP_DIR` naming a fresh folder.
#[test]
fn terminal_theme_pair_draws_at_normal_and_minimum_size() {
    if std::env::var_os("REX_TEST_SNAP_DIR").is_none() {
        return;
    }
    for (name, size) in [("normal", (1024., 700.)), ("minimum", (640., 480.))] {
        let (mut ws, _themes) = day_and_night(1);
        ws.settings.terminal_theme = named("Night");
        ws.settings.match_system_terminal_theme = true;
        ws.settings.light_terminal_theme = Some(named("Day"));
        ws.perform(Intent::Settings, &mut rune::Tx::default());
        ws.open_section(SettingsSection::Terminal);
        let mut rt = crate::app::fonts::test_runtime(ws, view, size, Env::new(true, 2.));
        let mut camera = super::pane_verb_tests::Camera::new().unwrap();
        frames(&mut rt);
        rt.update(|_, tx| tx.scroll_into_view(TerminalSlot::DARK_KEY));
        frames(&mut rt);
        camera.snap(&mut rt, &format!("terminal-pair-{name}"));
        click(&mut rt, "terminal-theme");
        frames(&mut rt);
        assert!(matches!(
            rt.state.panel.as_ref().unwrap().kind,
            PanelKind::Themes(TerminalSlot::Manual)
        ));
        camera.snap(&mut rt, &format!("terminal-pair-picker-{name}"));
        choose(&mut rt, "Night");
        frames(&mut rt);
        camera.snap(&mut rt, &format!("terminal-one-theme-{name}"));
    }
}
