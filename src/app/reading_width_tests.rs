//! Centered max reading width (`terminal.max_columns`), per-pane full-width toggle
//! (`pane.full_width`) and brighter bold text (`terminal.font.bright_bold`).
use super::pane_verb_tests::{framed_terminal, rect};
use super::*;
use crate::app::{
    actions,
    panel::{PaneAction, SettingsSection},
    panes,
};
use rex_rune::{
    color,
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

fn last_resize_cols(sent: &flume::Receiver<HostCommand>, target_block: &str) -> Option<u16> {
    sent.try_iter()
        .filter_map(|cmd| match cmd {
            HostCommand::Terminal {
                block,
                command: Command::Resize(cols, _, _, _),
                ..
            } if block == target_block => Some(cols),
            _ => None,
        })
        .last()
}

#[test]
fn centered_column_padding_caps_wide_panes_and_leaves_narrow_ones_alone() {
    assert_eq!(panes::centered_column_padding(1200., 8., None), (0., 0.));
    assert_eq!(panes::centered_column_padding(500., 8., Some(84)), (0., 0.));
    let (l, r) = panes::centered_column_padding(1200., 8., Some(84));
    assert!(l > 0. && r > 0.);
    assert!((l - r).abs() <= 1.);
    let remaining = 1200. - l - r;
    assert_eq!((remaining / 8.).floor() as u16, 84);
}

#[test]
fn max_columns_caps_and_centres_wide_pane_and_full_width_action_toggles_it() {
    let (mut ws, _host) = tabbed_workspace("one");
    ws.settings.pane_density = PaneDensity::Compact;
    ws.settings.pane_header = PaneHeader::Hidden;
    ws.settings.pane_padding = 14.;
    ws.settings.font_size = 9.;
    ws.settings.terminal.max_columns = Some(84);
    let (sender, sent) = flume::unbounded();
    framed_terminal(&mut ws, "block:a", &sender, b"hello\r\n");
    ws.terminals
        .get_mut(&ws.term_key("block:a"))
        .unwrap()
        .connection
        .model
        .lock()
        .unwrap()
        .owner = true;

    let mut rt = runtime_at(ws, (1440., 900.));
    settle(&mut rt);

    let grid_capped = rect(&rt, "grid:block:a");
    let pane_rect = rect(&rt, "pane:block:a");
    let left_gap = grid_capped[0] - pane_rect[0];
    let right_gap = (pane_rect[0] + pane_rect[2]) - (grid_capped[0] + grid_capped[2]);
    assert!(
        left_gap > 100.,
        "grid should be centred inside wide pane: {left_gap}"
    );
    assert!(
        (left_gap - right_gap).abs() <= 2.,
        "left {left_gap} vs right {right_gap}"
    );
    assert_eq!(last_resize_cols(&sent, "block:a"), Some(84));

    // Toggle full width via pane.full_width action: expands beyond 84 columns.
    rt.update(|s, tx| {
        assert!(actions::run(
            s,
            "pane.full_width",
            &serde_json::Value::Null,
            tx
        ));
    });
    settle(&mut rt);

    let grid_full = rect(&rt, "grid:block:a");
    assert!(
        grid_full[2] > grid_capped[2] + 100.,
        "full-width toggle should widen grid: {} vs {}",
        grid_full[2],
        grid_capped[2]
    );
    assert!(last_resize_cols(&sent, "block:a").unwrap_or(0) > 100);

    // Toggle back to reading width: returns to 84 columns.
    rt.update(|s, tx| {
        assert!(actions::run(
            s,
            "pane.full_width",
            &serde_json::Value::Null,
            tx
        ));
    });
    settle(&mut rt);
    assert_eq!(last_resize_cols(&sent, "block:a"), Some(84));
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn settings_controls_save_max_width_and_bright_bold_and_search_finds_both() {
    let (mut ws, _host) = tabbed_workspace("one");
    ws.perform(Intent::Settings, &mut rune::Tx::default());
    ws.open_section(SettingsSection::Terminal);
    let mut rt = runtime(ws);
    settle(&mut rt);

    tap(&mut rt, "max-columns-larger");
    assert_eq!(rt.state.settings.terminal.max_columns(), Some(84));
    tap(&mut rt, "max-columns-larger");
    assert_eq!(rt.state.settings.terminal.max_columns(), Some(88));
    assert_eq!(
        Settings::load(&rt.state.settings_path)
            .unwrap()
            .terminal
            .max_columns(),
        Some(88)
    );

    // Commands row reflects enabled state and label.
    let row = rt
        .state
        .commands()
        .into_iter()
        .find(|row| row.id == "pane.full_width")
        .expect("pane.full_width command");
    assert!(row.entry.enabled);
    assert_eq!(row.entry.label, "Use full width");

    // Open Advanced font settings and toggle Brighter bold.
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

    // Both settings are searchable.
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

    // Verify bright_bold increases contrast against dark and light terminal grounds.
    let dark_bg = 0x2d3539;
    let dark_fg = 0xd8d4c6;
    let lifted_dark = color::blend(dark_fg, color::on(dark_bg), 0.45);
    assert!(color::contrast(lifted_dark, dark_bg) > color::contrast(dark_fg, dark_bg));

    let light_bg = 0xfdf6e3;
    let light_fg = 0x586e75;
    let lifted_light = color::blend(light_fg, color::on(light_bg), 0.45);
    assert!(color::contrast(lifted_light, light_bg) > color::contrast(light_fg, light_bg));

    let _ = PaneAction::ToggleFullWidth;
    std::fs::remove_file(&rt.state.settings_path).ok();
}
