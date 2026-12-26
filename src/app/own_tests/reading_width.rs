//! Max width (`terminal.max_columns`), its switch per pane (`pane.full_width`) and Brighter bold
//! (`terminal.font.bright_bold`).
use super::pane_verb_tests::{framed_terminal, rect};
use super::*;
use crate::app::{actions, find, panel::SettingsSection, term::Term};
use rex_rune::{
    connection::{Command, HostCommand},
    settings::{PaneDensity, PaneHeader},
};

fn settle(rt: &mut Runtime<Workspace>) {
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
}

fn tap(rt: &mut Runtime<Workspace>, key: &str) {
    rt.update(|_, tx| tx.scroll_center(key));
    settle(rt);
    click(rt, key);
    settle(rt);
}

fn commands(sent: &flume::Receiver<HostCommand>) -> Vec<Command> {
    sent.try_iter()
        .filter_map(|command| match command {
            HostCommand::Terminal { command, .. } => Some(command),
            _ => None,
        })
        .collect()
}

fn sized(sent: &flume::Receiver<HostCommand>) -> Vec<u16> {
    commands(sent)
        .into_iter()
        .filter_map(|command| match command {
            Command::Resize(cols, ..) => Some(cols),
            _ => None,
        })
        .collect()
}

/// A lone pane this client sizes, in a window of `size` and drawn as on a compact desk.
fn pane(size: (f32, f32), output: &[u8]) -> (Runtime<Workspace>, flume::Receiver<HostCommand>) {
    let (mut ws, host) = tabbed_workspace("single");
    ws.settings.pane_density = PaneDensity::Compact;
    ws.settings.pane_header = PaneHeader::Hidden;
    ws.settings.pane_padding = 14.;
    let (sender, sent) = flume::unbounded();
    framed_terminal(&mut ws, "block:a", &sender, output);
    let key = ws.term_key("block:a");
    ws.terminals[&key].connection.model.lock().unwrap().owner = true;
    {
        // The same cell on every machine: without its font, another and often wider one stands in.
        use crate::app::fonts::TEST_FAMILIES;
        let _fonts = rune::text::with_fonts(rune_theme_opencode::FONTS, TEST_FAMILIES);
        ws.settings.font_size *= 8. / ws.metrics().cell.0;
    }
    let mut rt = runtime_at(ws, size);
    settle(&mut rt);
    host.drain();
    (rt, sent)
}

fn term(rt: &Runtime<Workspace>) -> &Term {
    &rt.state.terminals[&rt.state.term_key("block:a")]
}

#[test]
fn max_width_centres_a_wide_pane_and_leaves_a_narrow_one_its_room() {
    let (mut rt, sent) = pane((1440., 900.), b"hello");
    assert!(sized(&sent).last().is_some_and(|cols| *cols > 100));
    let room = rect(&rt, "grid:block:a");

    rt.update(|s, _| s.step_max_columns(1));
    settle(&mut rt);
    assert_eq!(sized(&sent), [100], "sized once, not again after layout");
    assert_eq!(
        rect(&rt, "grid:block:a"),
        room,
        "the margins stay the pane's"
    );
    let cell = rt.state.metrics().cell;
    let [x, _, w, _] = rect(&rt, "column:block:a");
    assert_eq!((w / cell.0).floor(), 100.);
    let (before, after) = (x - room[0], room[0] + room[2] - x - w);
    assert!(
        before > 100. && (before - after).abs() <= 1.,
        "{before} {after}"
    );

    // A narrow pane takes all of its room, and a wide one the cap again.
    rt.set_viewport((500., 900.), 2.);
    settle(&mut rt);
    assert!(sized(&sent).last().is_some_and(|cols| *cols < 100));
    let room = rect(&rt, "grid:block:a");
    assert_eq!(rect(&rt, "column:block:a")[0], room[0]);
    rt.set_viewport((1440., 900.), 2.);
    settle(&mut rt);
    assert_eq!(sized(&sent).last(), Some(&100));
}

#[test]
fn a_wider_grid_of_another_client_is_never_clipped() {
    let (mut rt, _sent) = pane((1440., 900.), b"hello");
    rt.update(|s, _| s.step_max_columns(1));
    let frame = term(&rt).frame.clone().unwrap();
    for (cols, drawn) in [(40, 100.), (100, 100.), (130, 130.), (400, 200.)] {
        rt.update(|s, _| {
            let mut frame = frame.as_ref().clone();
            frame.cols = cols;
            let key = s.term_key("block:a");
            s.terminals.get_mut(&key).unwrap().frame = Some(std::sync::Arc::new(frame));
        });
        let (left, width) = term(&rt).column(2000., 10.);
        assert_eq!((left, width), ((200. - drawn) * 5., drawn * 10.));
    }
}

#[test]
fn the_margins_select_scroll_and_open_no_link() {
    let (mut rt, sent) = pane(
        (1440., 900.),
        b"\x1b]8;;https://example.org\x1b\\link\x1b]8;;\x1b\\\r\nsecond",
    );
    rt.update(|s, _| s.step_max_columns(1));
    settle(&mut rt);
    let cell = rt.state.metrics().cell;
    let [left, top, ..] = rect(&rt, "column:block:a");
    let at = |cell_x: f32, y: f32| (left + cell_x * cell.0, top + (y + 0.5) * cell.1);

    let link = |x: f32| term(&rt).link_at(x, 0.5 * cell.1, cell, Default::default());
    assert!(link(0.5 * cell.0).is_some());
    assert!(link(-0.5 * cell.0).is_none());
    assert!(link(1000. * cell.0).is_none());

    // From the left margin over four cells: the selection starts at the first column.
    sent.drain();
    let (from, to) = (at(-5., 1.), at(3.8, 1.));
    rt.pointer_down(from.0, from.1);
    rt.pointer_move(to.0 - 2., to.1);
    rt.pointer_move(to.0, to.1);
    rt.pointer_up(to.0, to.1);
    settle(&mut rt);
    let cells: Vec<_> = commands(&sent)
        .into_iter()
        .filter_map(|command| match command {
            Command::Selection(input) => Some(input.at),
            _ => None,
        })
        .collect();
    assert_eq!(
        (cells.first(), cells.last()),
        (Some(&(0, 1)), Some(&(3, 1)))
    );

    rt.wheel_event(rune::WheelEvent::new(0., -cell.1).at(from.0, from.1));
    settle(&mut rt);
    assert!(
        commands(&sent)
            .iter()
            .any(|command| matches!(command, Command::Scroll(1)))
    );
}

#[test]
fn a_mouse_program_gets_the_cell_under_the_pointer() {
    let (mut rt, sent) = pane((1440., 900.), b"\x1b[?1000h\x1b[?1006h");
    rt.update(|s, _| s.step_max_columns(1));
    settle(&mut rt);
    sent.drain();
    let cell = rt.state.metrics().cell;
    let [left, top, ..] = rect(&rt, "column:block:a");
    for (x, col) in [(20.5, 20), (-5., 0)] {
        let (x, y) = (left + x * cell.0, top + 2.5 * cell.1);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        rt.wheel_event(rune::WheelEvent::new(0., -cell.1).at(x, y));
        settle(&mut rt);
        let at: Vec<_> = commands(&sent)
            .into_iter()
            .filter_map(|command| match command {
                Command::Mouse(p) | Command::Wheel(p) => Some((p["x"].clone(), p["y"].clone())),
                _ => None,
            })
            .collect();
        assert_eq!(at, vec![(col.into(), 2.into()); 3]);
    }
}

#[test]
fn full_width_switches_one_pane_and_back() {
    let (mut rt, sent) = pane((1440., 900.), b"hello");
    let run = |rt: &mut Runtime<Workspace>| {
        rt.update(|s, tx| {
            assert!(actions::run(
                s,
                "pane.full_width",
                &serde_json::Value::Null,
                tx
            ));
        });
        settle(rt);
    };
    let label = |rt: &Runtime<Workspace>| {
        let rows = rt.state.commands();
        let row = rows.iter().find(|row| row.id == "pane.full_width").unwrap();
        (row.entry.label.clone(), row.entry.enabled)
    };
    sent.drain();
    run(&mut rt);
    assert_eq!(
        sized(&sent),
        [0; 0],
        "nothing to switch while Max width is off"
    );
    assert!(!label(&rt).1);

    rt.update(|s, _| s.step_max_columns(1));
    settle(&mut rt);
    assert_eq!(label(&rt), ("Full width".into(), true));
    sent.drain();
    run(&mut rt);
    assert!(sized(&sent).last().is_some_and(|cols| *cols > 100));
    assert_eq!(rect(&rt, "column:block:a")[0], rect(&rt, "grid:block:a")[0]);
    assert_eq!(label(&rt), ("Reading width".into(), true));
    assert_eq!(
        rt.state
            .single_pane_grid(rt.state.active)
            .map(|grid| grid.0),
        Some(100),
        "the next tab's pane opens at Max width"
    );

    // Off and on again keeps the pane's switch.
    rt.update(|s, _| s.settings.terminal.max_columns = Some(40));
    rt.update(|s, _| s.step_max_columns(-1));
    assert_eq!(rt.state.settings.terminal.max_columns(), None);
    rt.update(|s, _| s.step_max_columns(1));
    settle(&mut rt);
    assert_eq!(label(&rt), ("Reading width".into(), true));
    assert!(sized(&sent).is_empty(), "its size never changed");
    run(&mut rt);
    assert_eq!(sized(&sent), [100]);
}

#[test]
fn off_leaves_the_grid_all_of_its_room() {
    let (mut ws, _host) = tabbed_workspace("split");
    ws.settings.pane_density = PaneDensity::Comfortable;
    ws.settings.pane_padding = 0.;
    framed_terminal(&mut ws, "block:b", &flume::unbounded().0, b"hello");
    let mut rt = runtime_at(ws, (1440., 900.));
    settle(&mut rt);
    assert_eq!(rect(&rt, "column:block:b"), rect(&rt, "grid:block:b"));
}

#[test]
fn find_sits_over_the_centred_grid() {
    let (mut rt, _sent) = pane((1440., 900.), b"hello");
    rt.update(|s, _| {
        s.step_max_columns(1);
        s.open_search();
    });
    settle(&mut rt);
    let [left, _, width, _] = rect(&rt, "column:block:a");
    let [x, _, w, _] = rect(&rt, "search:block:a");
    assert!((x + w + find::INSET - (left + width)).abs() < 1., "{x} {w}");
}

#[test]
fn settings_controls_save_max_width_and_bright_bold_and_search_finds_both() {
    let (mut ws, _host) = tabbed_workspace("one");
    ws.perform(Intent::Settings, &mut rune::Tx::default());
    ws.open_section(SettingsSection::Terminal);
    let mut rt = runtime(ws);
    settle(&mut rt);

    tap(&mut rt, "max-columns-larger");
    assert_eq!(rt.state.settings.terminal.max_columns(), Some(100));
    tap(&mut rt, "max-columns-larger");
    assert_eq!(rt.state.settings.terminal.max_columns(), Some(104));
    assert_eq!(
        Settings::load(&rt.state.settings_path)
            .unwrap()
            .terminal
            .max_columns(),
        Some(104)
    );

    let row = rt
        .state
        .commands()
        .into_iter()
        .find(|row| row.id == "pane.full_width")
        .expect("pane.full_width command");
    assert!(row.entry.enabled);
    assert_eq!(row.entry.label, "Full width");

    tap(&mut rt, "open-advanced-font");
    tap(&mut rt, "bright-bold");
    assert!(rt.state.settings.terminal.font.bright_bold);
    assert!(
        Settings::load(&rt.state.settings_path)
            .unwrap()
            .terminal
            .font
            .bright_bold
    );

    for (query, label) in [
        ("max width", "Max width"),
        ("brighter bold", "Brighter bold"),
    ] {
        rt.update(|s, _| {
            s.settings_nav.search.text = query.into();
            s.settings_search_changed();
        });
        assert!(
            rt.state
                .settings_nav
                .hits()
                .iter()
                .any(|hit| hit.label == label),
            "search {query:?} did not find {label:?}"
        );
    }
}
