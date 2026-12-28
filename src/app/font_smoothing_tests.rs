//! Font smoothing (#513): `interface.font_smoothing`, its row in Settings → Interface →
//! Appearance, the switch on an open window through Rune, the saved choice given to a window
//! as it is built, and Rune's own `--font-smoothing` flag at launch.
use super::font_settings_tests::{Place, choose, on_settings, settle, tap};
use super::opacity_tests::render_cpu;
use super::pane_verb_tests::{framed_terminal, rect};
use super::*;
use crate::app::{font_smoothing, panel::SettingsSection};
use rex_rune::{connection::Command, settings::interface::FontSmoothing};

const INTERFACE: Place = Place::Section(SettingsSection::Interface);
const ROW: &str = "font-smoothing";
const FLAG_SENTENCE: &str = "This launch's --font-smoothing applies until you choose here.";

/// Settings open on Interface over `ws`, at rest.
fn settings_over(mut ws: Workspace, size: (f32, f32)) -> Runtime<Workspace> {
    ws.perform(Intent::Settings, &mut rune::Tx::default());
    match INTERFACE {
        Place::Section(section) => ws.open_section(section),
        Place::AdvancedFont => unreachable!(),
    }
    let mut rt = polled_runtime_at(ws, size);
    settle(&mut rt);
    rt
}

/// A tab of two panes showing text, one of them sized by this client, under Settings.
fn panes_under_settings() -> (
    Runtime<Workspace>,
    flume::Receiver<HostCommand>,
    flume::Receiver<HostCommand>,
) {
    let (mut ws, host) = tabbed_workspace("split");
    let (sender, sent) = flume::unbounded();
    framed_terminal(&mut ws, "block:b", &sender, b"$ Hamburgefonstiv");
    framed_terminal(&mut ws, "block:c", &sender, b"$ Hamburgefonstiv");
    let owned = ws.term_key("block:b");
    ws.terminals[&owned].connection.model.lock().unwrap().owner = true;
    let rt = settings_over(ws, (1440., 1000.));
    sent.try_iter().count();
    host.try_iter().count();
    (rt, sent, host)
}

/// The saved `interface.font_smoothing`, as the file has it; None when it has none.
fn saved(rt: &Runtime<Workspace>) -> Option<String> {
    let file = std::fs::read(&rt.state.settings_path).ok()?;
    serde_json::from_slice::<serde_json::Value>(&file).unwrap()["interface"]
        .get("font_smoothing")
        .map(|value| value.as_str().expect("a name").to_owned())
}

/// Whether the page says `words` somewhere.
fn says(rt: &Runtime<Workspace>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

/// The choices the row's list offers, top to bottom, and the one it checks; closed again.
fn listed(rt: &mut Runtime<Workspace>) -> (Vec<String>, Option<usize>) {
    tap(rt, ROW);
    let mut rows: Vec<(f32, String)> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "menuitem")
        .map(|e| (e.rect[1], e.label.unwrap_or_default()))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let checked = rt.state.panel.as_ref().map(|panel| panel.selected);
    press(rt, Key::Escape);
    settle(rt);
    (rows.into_iter().map(|(_, label)| label).collect(), checked)
}

#[test]
fn the_row_is_searchable_fits_the_smallest_window_and_lists_default_first() {
    let mut rt = settings_over(workspace_hosts(2), (640., 480.));
    for query in ["smoothing", "hinted", "whole pixels"] {
        rt.update(|s, _| {
            s.settings_nav.search.text = query.into();
            s.settings_search_changed();
        });
        let hits = rt.state.settings_nav.hits();
        let hit = hits
            .iter()
            .position(|h| h.label == font_smoothing::LABEL)
            .unwrap_or_else(|| panic!("{query} finds the row"));
        assert!(hits[hit].row, "{query}");
        assert_eq!(hits[hit].place, "Interface", "{query}");
        assert_eq!(
            hits.iter()
                .filter(|h| h.label == font_smoothing::LABEL)
                .count(),
            1,
            "{query}"
        );
        rt.update(|s, tx| s.open_settings_hit(hit, tx));
        settle(&mut rt);
    }
    rt.update(|_, tx| tx.scroll_center(ROW));
    settle(&mut rt);
    let [x, y, w, h] = rect(&rt, ROW);
    assert!(x > 0. && x + w <= 640. && y > 0. && y + h <= 480.);
    assert_eq!(
        listed(&mut rt),
        (vec!["Default".to_owned(), "Hinted".to_owned()], Some(0))
    );
    assert!(on_settings(&rt) && saved(&rt).is_none());
    assert!(!says(&rt, FLAG_SENTENCE));
}

#[test]
fn choosing_hinted_draws_the_open_window_hinted_at_once_and_saves_it() {
    let (mut rt, sent, host) = panes_under_settings();
    // Known already, or its timer writes the file in the middle of a slow run.
    rt.update(|s, _| s.settings.window_size = Some(s.viewport.map(f32::round)));
    let platform = rune::FontSmoothing::default();
    assert_ne!(platform, rune::FontSmoothing::Hinted);
    assert_eq!(rt.font_smoothing(), platform);
    let (cell, rects) = (rt.state.metrics().cell, pane_rects(&rt));

    choose(&mut rt, ROW, "Hinted");
    assert_eq!(rt.font_smoothing(), rune::FontSmoothing::Hinted);
    assert_eq!(
        rt.state.settings.interface.font_smoothing,
        FontSmoothing::Hinted
    );
    assert_eq!(saved(&rt).as_deref(), Some("hinted"));
    assert_eq!(listed(&mut rt).1, Some(1));
    // Only how glyphs are drawn changed: the grid is what it was, so no terminal is told a
    // size, owned or not, nothing is typed and nothing is asked of Rex.
    assert_eq!((rt.state.metrics().cell, pane_rects(&rt)), (cell, rects));
    assert!(sizes_told(&sent).is_empty());
    assert!(sent.try_iter().next().is_none() && host.try_iter().next().is_none());
    assert!(on_settings(&rt) && rt.state.notices.is_empty());

    // The next launch reads it and builds its window with it.
    let again = relaunch(&rt.state);
    let choice = again.settings.interface.font_smoothing;
    assert_eq!(choice, FontSmoothing::Hinted);
    assert!(!again.launch_font_smoothing);
    assert_eq!(built(again, choice), rune::FontSmoothing::Hinted);

    // Choosing what is already set changes nothing; Default leaves the file.
    // A slow run also saves the window meanwhile, which sorts the keys of a new file.
    let file = |rt: &Runtime<Workspace>| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(&rt.state.settings_path).unwrap()).unwrap()
    };
    let written = file(&rt);
    choose(&mut rt, ROW, "Hinted");
    assert_eq!(rt.font_smoothing(), rune::FontSmoothing::Hinted);
    assert_eq!(file(&rt), written);
    choose(&mut rt, ROW, "Default");
    assert_eq!(rt.font_smoothing(), platform);
    assert_eq!(saved(&rt), None);
    assert_eq!(listed(&mut rt).1, Some(0));
    let again = relaunch(&rt.state);
    let choice = again.settings.interface.font_smoothing;
    assert_eq!(choice, FontSmoothing::Default);
    assert_eq!(built(again, choice), platform);
    assert_eq!((rt.state.metrics().cell, pane_rects(&rt)), (cell, rects));
    assert!(sent.try_iter().next().is_none() && host.try_iter().next().is_none());
}

/// Where the two panes' terminals are, as the workspace has them.
fn pane_rects(rt: &Runtime<Workspace>) -> [[f32; 4]; 2] {
    ["block:b", "block:c"].map(|block| rt.state.terminals[&rt.state.term_key(block)].rect)
}

/// The terminals told a size since the last call.
fn sizes_told(sent: &flume::Receiver<HostCommand>) -> Vec<String> {
    sent.try_iter()
        .filter_map(|command| match command {
            HostCommand::Terminal {
                block,
                command: Command::Resize(..),
                ..
            } => Some(block),
            _ => None,
        })
        .collect()
}

/// The mode a window over `ws` draws in when it is built with `choice` saved, through the
/// builder step `app::run` takes.
fn built(ws: Workspace, choice: FontSmoothing) -> rune::FontSmoothing {
    let size = (1024., 700.);
    let app = rune::App::new(AppSpec {
        fonts: rune_theme_opencode::FONTS,
        families: crate::app::fonts::TEST_FAMILIES,
        ..AppSpec::new("Rex", size, placeholder, view)
    })
    .with_state(ws);
    font_smoothing::at_launch(app, choice)
        .headless_runtime(size, Env::new(true, 1.))
        .font_smoothing()
}

#[test]
fn a_window_is_built_with_the_saved_choice_and_rune_keeps_its_default_otherwise() {
    assert_eq!(
        built(workspace(), FontSmoothing::Hinted),
        rune::FontSmoothing::Hinted
    );
    assert_eq!(
        built(workspace(), FontSmoothing::Default),
        rune::FontSmoothing::default()
    );
    assert_eq!(
        font_smoothing::mode(FontSmoothing::Hinted),
        rune::FontSmoothing::Hinted
    );
    assert_eq!(
        font_smoothing::mode(FontSmoothing::Default),
        rune::FontSmoothing::default()
    );
    // A file with a value this version doesn't know launches as the default does.
    let ws = workspace();
    std::fs::write(
        &ws.settings_path,
        br#"{"interface": {"font_smoothing": "subpixel_someday"}}"#,
    )
    .unwrap();
    let again = relaunch(&ws);
    let choice = again.settings.interface.font_smoothing;
    assert_eq!(choice, FontSmoothing::Default);
    assert_eq!(built(again, choice), rune::FontSmoothing::default());
}

#[test]
fn text_already_on_screen_is_drawn_again_in_the_chosen_mode() {
    let (mut ws, _host) = tabbed_workspace("split");
    let (sender, _sent) = flume::unbounded();
    framed_terminal(&mut ws, "block:b", &sender, b"$ Hamburgefonstiv");
    framed_terminal(&mut ws, "block:c", &sender, b"$ Hamburgefonstiv");
    let mut rt = runtime(ws);
    settle(&mut rt);
    let grid = rect(&rt, "grid:block:b");
    let toolbar = rect(&rt, "toolbar");
    // The pixels of one rectangle of the window, as the CPU painter draws the frame.
    let pixels = |rt: &Runtime<Workspace>, [x, y, w, h]: [f32; 4]| -> Vec<u8> {
        let (bgra, width, _) = render_cpu(rt);
        let (x, y, w, h) = (x as u32, y as u32, w as u32, h as u32);
        (y..y + h)
            .flat_map(|row| {
                let from = ((row * width + x) * 4) as usize;
                bgra[from..from + (w * 4) as usize].to_vec()
            })
            .collect()
    };
    let before = (pixels(&rt, grid), pixels(&rt, toolbar));

    rt.update(|s, tx| s.choose_font_smoothing(FontSmoothing::Hinted, tx));
    settle(&mut rt);
    assert_eq!(rt.font_smoothing(), rune::FontSmoothing::Hinted);
    assert_eq!(
        rect(&rt, "grid:block:b"),
        grid,
        "the grid stays where it was"
    );
    let hinted = (pixels(&rt, grid), pixels(&rt, toolbar));
    assert_ne!(hinted.0, before.0, "the terminal's rows are drawn hinted");
    assert_ne!(hinted.1, before.1, "and so is the chrome");

    // Back again: exactly what was drawn before, with nothing left of the other mode.
    rt.update(|s, tx| s.choose_font_smoothing(FontSmoothing::Default, tx));
    settle(&mut rt);
    assert_eq!(rt.font_smoothing(), rune::FontSmoothing::default());
    assert!((pixels(&rt, grid), pixels(&rt, toolbar)) == before);
}

#[test]
fn runes_flag_is_named_by_the_row_and_ends_at_the_first_choice() {
    let args = |words: &[&str]| -> Vec<String> { words.iter().map(|w| (*w).to_owned()).collect() };
    assert!(font_smoothing::flagged(&args(&[
        "--font-smoothing",
        "hinted"
    ])));
    assert!(font_smoothing::flagged(&args(&[
        "--snap",
        "out.png",
        "--font-smoothing",
        "off"
    ])));
    assert!(!font_smoothing::flagged(&[]));
    assert!(!font_smoothing::flagged(&args(&[
        "--snap",
        "font-smoothing.png"
    ])));
    // As a launch passes Rune's flags on: everything after `--`.
    let launch = Options::try_from_arguments(
        [
            "rex-rune",
            "--session",
            "work",
            "--",
            "--font-smoothing",
            "off",
        ],
        false,
    )
    .unwrap();
    assert_eq!(launch.rune, ["--font-smoothing", "off"]);
    assert!(font_smoothing::flagged(&launch.rune));
    let plain = Options::try_from_arguments(["rex-rune", "--session", "work"], false).unwrap();
    assert!(!font_smoothing::flagged(&plain.rune));

    // A window Rune drew with its flag (Off here) over a saved Hinted and over the default.
    for saved_choice in [FontSmoothing::Hinted, FontSmoothing::Default] {
        let mut ws = workspace_hosts(2);
        ws.settings.interface.font_smoothing = saved_choice;
        ws.launch_font_smoothing = true;
        let mut rt = settings_over(ws, (1440., 1000.));
        rt.set_font_smoothing(rune::FontSmoothing::Off);
        settle(&mut rt);
        assert!(says(&rt, FLAG_SENTENCE));
        let checked = FontSmoothing::ALL.iter().position(|c| *c == saved_choice);
        assert_eq!(listed(&mut rt).1, checked, "the list checks what is saved");
        // Leaving the list without choosing keeps the flag's mode.
        assert_eq!(rt.font_smoothing(), rune::FontSmoothing::Off);
        assert!(rt.state.launch_font_smoothing);

        // Choosing what is saved is still a choice: the window draws it from then on, and
        // nothing needs writing.
        choose(&mut rt, ROW, saved_choice.name());
        assert_eq!(rt.font_smoothing(), font_smoothing::mode(saved_choice));
        assert!(!rt.state.launch_font_smoothing);
        assert!(!says(&rt, FLAG_SENTENCE));
        assert!(!rt.state.settings_path.exists());
        assert_eq!(rt.state.settings.interface.font_smoothing, saved_choice);
    }

    // Choosing the other one saves it, as without the flag.
    let mut ws = workspace_hosts(2);
    ws.launch_font_smoothing = true;
    let mut rt = settings_over(ws, (1440., 1000.));
    rt.set_font_smoothing(rune::FontSmoothing::Off);
    choose(&mut rt, ROW, "Hinted");
    assert_eq!(rt.font_smoothing(), rune::FontSmoothing::Hinted);
    assert_eq!(saved(&rt).as_deref(), Some("hinted"));
    assert!(!rt.state.launch_font_smoothing && !says(&rt, FLAG_SENTENCE));
}

/// Settings → Interface → Appearance with the row over a pane of text, at Default and at
/// Hinted, at 1× and at a 1.5× display scale, then the list open at 640×480. Run alone with
/// `--ignored` and `REX_TEST_SNAP_DIR`.
#[test]
#[ignore = "run individually with REX_TEST_SNAP_DIR"]
fn font_smoothing_draw() {
    let mut camera = super::pane_verb_tests::Camera::new().expect("REX_TEST_SNAP_DIR");
    let fonts = crate::app::fonts::load("IBM Plex Mono", &[]);
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    let window = |size: (f32, f32), scale: f32| {
        let (mut ws, _host) = tabbed_workspace("single");
        let (sender, _sent) = flume::unbounded();
        framed_terminal(&mut ws, "block:a", &sender, b"$ Hamburgefonstiv 0123456789");
        ws.viewport = [size.0, size.1];
        ws.perform(Intent::Settings, &mut rune::Tx::default());
        ws.open_section(SettingsSection::Interface);
        let mut rt = Runtime::with_text(
            ws,
            view,
            size,
            Env::new(true, scale),
            rune::text::TextSystem::new(fonts.files, fonts.families),
        );
        settle(&mut rt);
        rt.update(|_, tx| tx.scroll_center(ROW));
        settle(&mut rt);
        rt
    };
    for (scale, name) in [(1., "1x"), (1.5, "1.5x")] {
        let mut rt = window((1024., 700.), scale);
        camera.snap(&mut rt, &format!("font-smoothing-default-{name}"));
        choose(&mut rt, ROW, "Hinted");
        assert_eq!(rt.font_smoothing(), rune::FontSmoothing::Hinted);
        camera.snap(&mut rt, &format!("font-smoothing-hinted-{name}"));
    }
    let mut rt = window((640., 480.), 1.);
    tap(&mut rt, ROW);
    camera.snap(&mut rt, "font-smoothing-list-640");
}
