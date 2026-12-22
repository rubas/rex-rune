//! Our tests beside those of `host_filter_tests.rs`.
use super::*;

#[test]
fn the_list_by_state_lists_every_host_whatever_the_filter() {
    let mut ws = sidebar_workspace(3);
    connect(&mut ws, 0, &["s0"]);
    connect(&mut ws, 1, &["s1"]);
    connect(&mut ws, 2, &["s2"]);
    ws.hosts[0].model.selected = Some("s0".into());
    ws.settings.sidebar_host_filter = selected(&[&endpoint(&ws, 0)]);
    ws.set_tab_position(rex_rune::settings::TabPosition::ByState);
    assert!(ws.by_state());
    // The filter saved for the list by host hides nothing here.
    assert!((0..3).all(|index| ws.host_visible_in_sidebar(index)));
    assert!((0..3).all(|index| ws.hosts[index].prefetch.len() == 1));
    assert_eq!(ws.session_stop_count(), 3);
    assert!(
        !ws.commands()
            .into_iter()
            .find(|c| c.id == "host.filter")
            .unwrap()
            .entry
            .enabled
    );
    let rt = runtime(ws);
    assert!(!has(&rt, "sidebar-host-filter"));
    assert!(!has(&rt, "sidebar-hidden-hosts"));
}
