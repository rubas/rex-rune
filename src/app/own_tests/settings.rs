//! Our tests beside those of `settings_tests.rs`.
use super::*;

/// Tab position's three choices, at the standard and the smallest window.
#[test]
#[ignore = "run individually with REX_TEST_SNAP_DIR"]
fn tab_position_settings_draw() {
    let mut camera = Camera::new().expect("REX_TEST_SNAP_DIR");
    let fonts = crate::app::fonts::load("IBM Plex Mono", &[]);
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    for (size, suffix) in [((1024., 700.), "standard"), ((640., 480.), "minimum")] {
        let mut ws = workspace();
        ws.perform(Intent::Settings, &mut rune::Tx::default());
        ws.open_section(SettingsSection::Interface);
        let mut rt = Runtime::with_text(
            ws,
            view,
            size,
            Env::new(true, 2.),
            rune::text::TextSystem::new(fonts.files, fonts.families),
        );
        settle(&mut rt);
        rt.update(|_, tx| tx.scroll_center("tab-position"));
        settle(&mut rt);
        let cut: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| e.path.contains("tab-position") && e.text_cut)
            .filter_map(|e| e.text)
            .collect();
        assert!(cut.is_empty(), "{suffix}: {cut:?}");
        let control = rect(&rt, "tab-position");
        let density = rect(&rt, "pane-density");
        assert!(
            close(control[0] + control[2], density[0] + density[2]),
            "{suffix}: one right edge, {control:?} {density:?}"
        );
        camera.snap(&mut rt, &format!("tab-position-{suffix}"));
        std::fs::remove_file(&rt.state.settings_path).ok();
    }
}
