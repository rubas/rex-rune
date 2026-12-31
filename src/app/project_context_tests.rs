use super::super::pane_verb_tests::{Camera, studio};
use super::*;
use rex_rune::settings::interface::ToolbarBehavior;

fn sample() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx) = drawn_terminals();
    ws.settings.interface.toolbar = ToolbarBehavior::OnHover;
    ws.activity_times.clear();
    ws.settings.hosts[0].icon = Some("laptop".into());
    ws.chrome.palette = crate::app::theme::palette_of(
        &rex_rune::chrome_theme::ChromeTheme::from_id("catppuccin_latte"),
    );
    let view = ws.hosts[0].model.views.get_mut("s").unwrap();
    view.label = Some("Search".into());
    view.windows[0].layers[0].layout =
        Some(serde_json::from_value(json!({"block_id":"s-0-0"})).unwrap());
    let (sender, _rx) = flume::unbounded();
    super::super::pane_verb_tests::framed_terminal(
        &mut ws,
        "s-0-0",
        &sender,
        b"$ git status --short --branch\r\n## search/recents\r\n M src/search.rs\r\n$ ",
    );
    let block = "s-0-0";
    record(
        &mut ws,
        0,
        block,
        (ProgramState::Working, "Reviewing changes to search"),
        Instant::now(),
        740,
    );
    report(
        &mut ws,
        0,
        block,
        process("codex", "/home/me/Work/team/studio"),
    );
    report(&mut ws, 0, block, title("Improve project search"));
    report(&mut ws, 0, block, fact("repo", "studio", 7));
    report(
        &mut ws,
        0,
        block,
        fact("github", "team/studio search/recents #193", 7),
    );
    (ws, rx)
}

#[test]
fn project_context_draw() {
    let Some(mut camera) = Camera::new() else {
        return;
    };
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    let (mut ws, _rx) = sample();
    let size = (1024., 700.);
    ws.viewport = [size.0, size.1];
    let mut rt = studio(ws, size, Env::new(false, 2.), true);
    settle(&mut rt);
    camera.snap(&mut rt, "context");
    rt.update(|s, _| s.settings.pane_density = rex_rune::settings::PaneDensity::Compact);
    settle(&mut rt);
    camera.snap(&mut rt, "compact");
    rt.update(|s, _| s.settings.pane_density = rex_rune::settings::PaneDensity::Comfortable);
    rt.update(|s, _| s.settings.interface.toolbar = ToolbarBehavior::Always);
    settle(&mut rt);
    camera.snap(&mut rt, "always");
    rt.update(|s, _| {
        use rex_rune::settings::{ProjectArt, ProjectMark};
        s.settings.interface.toolbar = ToolbarBehavior::OnHover;
        s.settings.project_marks.push(ProjectMark {
            project: "studio".into(),
            art: ProjectArt::Icon {
                name: "layers".into(),
                hue: 6,
            },
        });
    });
    rt.set_viewport((640., 480.), 2.);
    settle(&mut rt);
    camera.snap(&mut rt, "narrow-custom");
}

#[test]
fn explicit_clicks_open_the_focused_checkout_and_project_chooser() {
    let (ws, _rx) = sample();
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    assert_eq!(element_text(&rt, "project-runtime"), ["12m"]);
    let key = format!("terminal-project:0:{}", window_id("s", 0));
    assert_eq!(element_text(&rt, &key), ["S"]);
    assert!(element_text(&rt, "project-context-name").contains(&"S".into()));
    assert!(rt.state.opened_links.is_empty());
    click(&mut rt, "project-branch");
    click(&mut rt, "project-github");
    assert_eq!(
        rt.state.opened_links,
        [
            "https://github.com/team/studio/tree/search/recents",
            "https://github.com/team/studio/pull/193"
        ]
    );
    click(&mut rt, "project-context-name");
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Projects(_))
    ));
}

#[test]
fn project_icon_can_be_cancelled_saved_and_reset() {
    use rex_rune::settings::{ProjectArt, ProjectMark};
    let (ws, _rx) = sample();
    let key = format!("terminal-project:0:{}", window_id("s", 0));
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    click(&mut rt, &key);
    settle(&mut rt);
    rt.use_clipboard(&rune::clipboard::memory());
    click(&mut rt, "logo-paste");
    settle(&mut rt);
    let missing = "Copy a PNG image first.".to_owned();
    assert!(element_text(&rt, "dialog").contains(&missing));
    click(&mut rt, "shape:layers");
    settle(&mut rt);
    assert!(!element_text(&rt, "dialog").contains(&missing));
    press(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(rt.state.panel.is_none());
    assert!(rt.state.settings.project_marks.is_empty());
    click(&mut rt, &key);
    settle(&mut rt);
    click(&mut rt, "shape:layers");
    click(&mut rt, "hue:Violet");
    click(&mut rt, "icon-save");
    settle(&mut rt);
    let saved = |rt: &Runtime<Workspace>| {
        let settings = Settings::load(&rt.state.settings_path).unwrap();
        settings.project_marks
    };
    let mark = ProjectMark {
        project: "studio".into(),
        art: ProjectArt::Icon {
            name: "layers".into(),
            hue: 6,
        },
    };
    assert_eq!(saved(&rt), [mark]);
    click(&mut rt, &key);
    settle(&mut rt);
    click(&mut rt, "icon-reset");
    click(&mut rt, "icon-save");
    assert!(saved(&rt).is_empty());
}

#[test]
fn the_x_closes_the_tab_on_screen_through_the_close_setting() {
    use super::super::pane_verb_tests::rect;
    use rex_rune::{connection::HumanClose, settings::interface::CloseConfirm};
    let window = window_id("s", 0);
    let key = format!("project-close:0:{window}");
    let closed = |rx: &flume::Receiver<HostCommand>| {
        rx.try_iter()
            .filter_map(|command| match command {
                HostCommand::Close {
                    kind: HumanClose::Tab,
                    payload,
                    ..
                } => Some(payload),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let tab = json!({"session_id": "s", "window_id": window});

    let (ws, rx) = sample();
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    click(&mut rt, &key);
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Confirm { method, .. }) if method == "session.close_window"
    ));
    assert!(closed(&rx[0]).is_empty());
    click(&mut rt, "confirm-close");
    assert_eq!(closed(&rx[0]), std::slice::from_ref(&tab));

    let (mut ws, rx) = sample();
    ws.settings.interface.close_confirm = CloseConfirm::Never;
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    click(&mut rt, &key);
    assert!(rt.state.panel.is_none());
    assert_eq!(closed(&rx[0]), [tab]);

    // A notice stays clear of it.
    rt.update(|s, _| {
        s.settings.pane_density = rex_rune::settings::PaneDensity::Compact;
        s.settings.notice_position = rex_rune::settings::NoticePosition::TopRight;
        s.inform("Reading sessions again");
    });
    settle(&mut rt);
    let [_, y, _, h] = rect(&rt, &key);
    assert!(rect(&rt, "toasts")[1] >= y + h);

    // It keeps its place while the host is away, and closes nothing.
    rt.update(|s, _| s.hosts[0].model.connected = false);
    settle(&mut rt);
    click(&mut rt, &key);
    assert!(rt.state.panel.is_none() && closed(&rx[0]).is_empty());
}

#[test]
fn old_hooks_and_stale_foreground_reports_have_no_links() {
    let (mut ws, _rx) = sample();
    let block = "s-0-0";
    report(
        &mut ws,
        0,
        block,
        process_as(8, "codex", "/home/me/Work/team/cart"),
    );
    report(&mut ws, 0, block, fact("repo", "cart", 8));
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    assert!(element_text(&rt, "project-context-name").contains(&"cart".into()));
    assert!(!has(&rt, "project-github") && !has(&rt, "project-branch"));
    rt.update(|s, _| {
        report(s, 0, block, fact("github", "team/cart main =", 8));
        s.hosts[0].model.connected = false;
    });
    settle(&mut rt);
    assert!(
        !has(&rt, "project-github") && !has(&rt, "project-branch") && !has(&rt, "project-runtime")
    );
}

#[test]
fn narrow_project_bar_keeps_the_grid_still_on_toolbar_reveal() {
    use super::super::pane_verb_tests::rect;
    let (mut ws, _rx) = sample();
    report(
        &mut ws,
        0,
        "s-0-0",
        fact(
            "github",
            &format!(
                "team/{} task/{} #193",
                "project".repeat(9),
                "long".repeat(20)
            ),
            7,
        ),
    );
    let mut rt = runtime_at(ws, (640., 480.));
    settle(&mut rt);
    let grid = rect(&rt, "grid:s-0-0");
    assert_eq!(element_text(&rt, "project-runtime"), ["12m"]);
    for key in [
        "project-context-name",
        "project-branch",
        "project-github",
        "project-runtime",
        &format!("project-close:0:{}", window_id("s", 0)),
    ] {
        let [x, _, w, _] = rect(&rt, key);
        assert!(x >= 0. && w > 0. && x + w <= 640., "{key} {x} {w}");
    }
    rt.update(|s, _| s.toolbar_reveal.hover = true);
    settle(&mut rt);
    assert!(has(&rt, "toolbar"));
    assert_eq!(grid, rect(&rt, "grid:s-0-0"));
}

#[test]
fn long_branches_take_only_spare_space_in_the_permanent_toolbar() {
    use super::super::pane_verb_tests::rect;
    let (mut ws, _rx) = sample();
    ws.settings.interface.toolbar = ToolbarBehavior::Always;
    ws.hosts[0].model.views.get_mut("s").unwrap().label = Some("Search on the homepage".into());
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    let identity = rect(&rt, "identity");
    rt.update(|s, _| {
        report(
            s,
            0,
            "s-0-0",
            fact(
                "github",
                &format!(
                    "team/{} task/{} #193",
                    "project".repeat(9),
                    "long".repeat(20)
                ),
                7,
            ),
        );
    });
    settle(&mut rt);
    assert!(has(&rt, "project-branch"));
    assert_eq!(identity, rect(&rt, "identity"));
}
