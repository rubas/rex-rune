//! What our settings keep, load and merge between windows.
use super::*;

#[test]
fn a_host_keeps_the_icon_its_settings_name_and_saves_none_it_lacks() {
    let host: Host = serde_json::from_value(
        json!({"label": "a", "endpoint": "unix:///a.sock", "icon": "server"}),
    )
    .unwrap();
    assert_eq!(host.icon.as_deref(), Some("server"));
    assert_eq!(serde_json::to_value(&host).unwrap()["icon"], "server");
    let plain: Host =
        serde_json::from_value(json!({"label": "b", "endpoint": "unix:///b.sock"})).unwrap();
    assert_eq!(plain.icon, None);
    assert!(serde_json::to_value(&plain).unwrap().get("icon").is_none());
}

#[test]
fn a_host_keeps_its_session_directory_and_saves_none_it_lacks() {
    let host: Host = serde_json::from_value(json!({
        "label": "a",
        "endpoint": "unix:///a.sock",
        "shell": "zsh",
        "session_directory": "/home/me/Work"
    }))
    .unwrap();
    assert_eq!(host.session_directory.as_deref(), Some("/home/me/Work"));
    assert_eq!(
        serde_json::to_value(&host).unwrap()["session_directory"],
        "/home/me/Work"
    );
    let plain: Host =
        serde_json::from_value(json!({"label": "b", "endpoint": "unix:///b.sock"})).unwrap();
    assert_eq!(plain.session_directory, None);
    assert!(
        serde_json::to_value(&plain)
            .unwrap()
            .get("session_directory")
            .is_none()
    );
}

#[test]
fn by_state_keeps_the_tabs_in_the_sidebar_for_clients_that_predate_it() {
    for (position, vertical, by_state) in [
        (TabPosition::Top, false, None),
        (TabPosition::Sidebar, true, None),
        (TabPosition::ByState, true, Some(true)),
    ] {
        let mut settings = Settings::default();
        settings.set_tab_position(TabPosition::ByState);
        settings.set_tab_position(position);
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["vertical_tabs"], vertical);
        assert_eq!(
            saved.get("tabs_by_state").and_then(Value::as_bool),
            by_state
        );
        let back: Settings = serde_json::from_value(saved).unwrap();
        assert_eq!(back.tab_position(), position);
    }
    // By state means nothing once the tabs are back in the toolbar.
    let top: Settings =
        serde_json::from_str(r#"{"vertical_tabs":false,"tabs_by_state":true}"#).unwrap();
    assert_eq!(top.tab_position(), TabPosition::Top);
}

#[test]
fn a_window_saving_its_tab_position_writes_all_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    Settings::default().save(&path).unwrap();
    let mut by_state = Settings::load(&path).unwrap();
    let mut sidebar = Settings::load(&path).unwrap();
    by_state.set_tab_position(TabPosition::ByState);
    by_state.save_merged(&path).unwrap();
    sidebar.set_tab_position(TabPosition::Sidebar);
    sidebar.save_merged(&path).unwrap();
    assert_eq!(
        Settings::load(&path).unwrap().tab_position(),
        TabPosition::Sidebar,
        "the last window's choice, not a mix of both"
    );
    // A window that left the position alone keeps the other's.
    let mut other = Settings::load(&path).unwrap();
    by_state.save_merged(&path).unwrap();
    other.font_size = 19.;
    other.save_merged(&path).unwrap();
    assert_eq!(
        Settings::load(&path).unwrap().tab_position(),
        TabPosition::Sidebar
    );
}

#[test]
fn project_marks_merge_resets_and_additions_in_both_orders() {
    let mark = |project: &str| ProjectMark {
        project: project.into(),
        art: ProjectArt::Icon {
            name: "layers".into(),
            hue: 6,
        },
    };
    for swap in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let initial = Settings {
            project_marks: vec![mark("editor")],
            ..two_hosts()
        };
        initial.save(&path).unwrap();
        let mut a = Settings::load(&path).unwrap();
        let mut b = Settings::load(&path).unwrap();
        a.project_marks.clear();
        b.project_marks.push(mark("tools"));
        if swap {
            std::mem::swap(&mut a, &mut b)
        }
        a.save_merged(&path).unwrap();
        b.save_merged(&path).unwrap();
        assert_eq!(
            Settings::load(&path).unwrap().project_marks,
            [mark("tools")]
        );
    }
}

#[test]
fn project_pins_merge_between_windows_without_losing_the_other_owner() {
    for swap in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let initial = Settings {
            project_host: Some("studio".into()),
            pinned_projects: vec!["team/editor".into()],
            ..two_hosts()
        };
        initial.save(&path).unwrap();
        let mut a = Settings::load(&path).unwrap();
        let mut b = Settings::load(&path).unwrap();
        a.pinned_projects.clear();
        b.pinned_projects.push("tools/editor".into());
        if swap {
            std::mem::swap(&mut a, &mut b)
        }
        a.save_merged(&path).unwrap();
        b.save_merged(&path).unwrap();
        let saved = Settings::load(&path).unwrap();
        assert_eq!(saved.pinned_projects, ["tools/editor"]);
        assert_eq!(saved.project_host.as_deref(), Some("studio"));
    }
}

#[test]
fn snoozes_merge_by_tab_and_expiry_only_removes_the_timer_it_saw() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let tab = |window: &str, until| SnoozedTab {
        tab: MarkedTab {
            endpoint: E1.into(),
            session: "work".into(),
            window: window.into(),
        },
        until,
    };
    two_hosts().save(&path).unwrap();
    assert!(on_disk(&path).get("snoozed_tabs").is_none());
    let load = || Settings::load(&path).unwrap();
    let (mut a, mut b) = (load(), load());
    a.snoozed_tabs
        .push(tab("x", Some(std::time::SystemTime::now())));
    a.save_merged(&path).unwrap();
    let mut old = load();
    b.snoozed_tabs.push(tab("y", None));
    b.save_merged(&path).unwrap();
    assert_eq!(load().snoozed_tabs.len(), 2);
    b.snoozed_tabs.push(tab("x", None));
    b.save_merged(&path).unwrap();
    old.snoozed_tabs.clear();
    old.save_merged(&path).unwrap();
    let mut saved = load().snoozed_tabs;
    saved.sort_by(|p, q| p.tab.window.cmp(&q.tab.window));
    assert_eq!(saved, [tab("x", None), tab("y", None)]);
}

#[test]
fn highlighted_tabs_merge_as_a_set_and_load_without_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let tab = |window: &str| MarkedTab {
        endpoint: E1.into(),
        session: "work".into(),
        window: window.into(),
    };
    two_hosts().save(&path).unwrap();
    assert!(on_disk(&path).get("highlighted_tabs").is_none());
    let mut a = Settings::load(&path).unwrap();
    let mut b = Settings::load(&path).unwrap();
    a.highlighted_tabs.push(tab("x"));
    a.save_merged(&path).unwrap();
    b.highlighted_tabs.push(tab("y"));
    b.save_merged(&path).unwrap();
    let mut both = Settings::load(&path).unwrap().highlighted_tabs;
    both.sort_by(|p, q| p.window.cmp(&q.window));
    assert_eq!(both, [tab("x"), tab("y")], "a set: order is not kept");
    a.highlighted_tabs.clear();
    a.save_merged(&path).unwrap();
    assert_eq!(Settings::load(&path).unwrap().highlighted_tabs, [tab("y")]);
}
