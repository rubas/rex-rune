//! What using a window saves, and where (#491): `state.json` for where the person is and how
//! the window looks, `workspace.json` for what they chose. Captured host commands, no Rex
//! server.
use super::*;
use crate::app::workspace::HostState;
use rex_rune::platform::local::default_socket_endpoint;
use rex_rune::settings::workspaces::{SavedLayout, SavedSlot, SavedWorkspace};
use rune::Tx;

fn settings_bytes(ws: &Workspace) -> Vec<u8> {
    std::fs::read(&ws.settings_path).unwrap()
}

fn saved_state(ws: &Workspace) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(&ws.state_path).unwrap()).unwrap()
}

fn settle_window(ws: &mut Workspace, size: [f32; 2]) {
    ws.window_resized(size, false, false);
    ws.resized = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    assert_eq!(ws.save_window_size(), None);
}

/// The host worker's answer: `session` is now on screen on host `index`.
fn worker_selects(ws: &mut Workspace, index: usize, session: &str, tx: &mut Tx) {
    let HostState {
        connection, model, ..
    } = &ws.hosts[index];
    let mut model = model.clone();
    model.selected = Some(session.into());
    *connection.model.lock().unwrap() = model;
    ws.sync(index, tx);
}

#[test]
fn using_a_window_never_changes_a_versioned_settings_file() {
    let (mut ws, _rx) = workspaces_tests::two_hosts((1024., 700.));
    workspaces_tests::add_session(&mut ws, 0, "other");
    let endpoints = [0, 1].map(|i| ws.settings.hosts[i].endpoint.clone());
    ws.settings.workspaces = vec![SavedWorkspace {
        id: "saved".into(),
        name: "Saved".into(),
        layout: Some(SavedLayout::Slot(SavedSlot {
            endpoint: endpoints[1].clone(),
            session: "s1".into(),
            window: Some("w".into()),
            label: "s1-label".into(),
        })),
    }];
    assert!(ws.save());
    // As a dotfiles repository has it: this person's formatting, not the client's.
    let mut versioned = settings_bytes(&ws);
    versioned.extend_from_slice(b"\n\n");
    std::fs::write(&ws.settings_path, &versioned).unwrap();

    let mut rt = runtime(ws);
    let unchanged = |rt: &Runtime<Workspace>, what: &str| {
        assert!(
            settings_bytes(&rt.state) == versioned,
            "{what} changed workspace.json"
        );
    };

    rt.update(|s, tx| {
        s.select(0, "other".into(), tx);
        worker_selects(s, 0, "other", tx);
    });
    unchanged(&rt, "switching session");
    assert_eq!(saved_state(&rt.state)["sessions"][&endpoints[0]], "other");

    rt.update(|s, tx| s.activate_host(1, tx));
    unchanged(&rt, "switching host");
    assert_eq!(saved_state(&rt.state)["last_host"], endpoints[1]);

    rt.update(|s, _| s.collapse_other_hosts());
    unchanged(&rt, "folding the other hosts");
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
    click(&mut rt, "host-disclosure:1");
    unchanged(&rt, "folding a host");
    assert_eq!(
        saved_state(&rt.state)["collapsed_hosts"],
        serde_json::json!({&endpoints[0]: true, &endpoints[1]: true})
    );

    rt.update(|s, tx| s.create_session(1, None, tx));
    unchanged(&rt, "creating a session");
    rt.update(|s, _| s.settings.hosts[1].collapsed = true);

    rt.update(|s, tx| s.enter_workspace("saved", tx));
    assert!(rt.state.slots.in_workspace());
    unchanged(&rt, "opening a workspace");
    rt.update(|s, tx| s.leave_workspace(tx));
    assert!(!rt.state.slots.in_workspace());
    unchanged(&rt, "leaving a workspace");
    assert_eq!(
        saved_state(&rt.state)["last_workspace"],
        serde_json::Value::Null
    );
    rt.update(|s, tx| s.enter_workspace("saved", tx));

    rt.update(|s, _| s.sidebar.set_width(300.));
    rt.update(|s, _| s.toggle_sidebar());
    unchanged(&rt, "closing the sidebar");
    rt.update(|s, _| settle_window(s, [1100., 750.]));
    unchanged(&rt, "resizing the window");

    // And the next launch has it all.
    let again = relaunch(&rt.state);
    assert_eq!(again.settings.hosts[again.active].endpoint, endpoints[0]);
    let plain = Settings::load(&rt.state.settings_path).unwrap();
    assert_eq!(plain.last_host.as_ref(), Some(&endpoints[1]));
    assert_eq!(plain.sessions[&endpoints[0]], "other");
    assert!(plain.hosts.iter().all(|host| host.collapsed));
    assert_eq!(plain.last_workspace.as_deref(), Some("saved"));
    assert_eq!(plain.window_size, Some([1100., 750.]));
    assert!(!again.sidebar.is_open());
    assert_eq!(again.sidebar.width(), 300.);
    unchanged(&rt, "launching again");

    // A preference is what the file is for.
    rt.update(|s, _| s.change_font(1.));
    assert_ne!(settings_bytes(&rt.state), versioned);
}

#[test]
fn a_launch_that_reopens_a_workspace_writes_neither_file() {
    let (mut ws, _rx) = workspaces_tests::two_hosts((1024., 700.));
    ws.new_workspace(&mut Tx::default());
    let id = ws.slots.workspace_id().unwrap().to_owned();
    // Files as another tool might leave them, so any write shows.
    for path in [&ws.settings_path, &ws.state_path] {
        let mut bytes = std::fs::read(path).unwrap();
        bytes.push(b'\n');
        std::fs::write(path, bytes).unwrap();
    }
    let before = (settings_bytes(&ws), std::fs::read(&ws.state_path).unwrap());
    let settings = Settings::load(&ws.settings_path).unwrap();
    let (again, _) = offline_launch(&["rex-rune"], settings, ws.settings_path.clone(), None);
    assert_eq!(again.slots.workspace_id(), Some(id.as_str()));
    assert_eq!(settings_bytes(&ws), before.0);
    assert_eq!(std::fs::read(&ws.state_path).unwrap(), before.1);
}

#[test]
fn a_failed_state_save_is_said_and_loses_nothing() {
    let mut ws = workspace();
    ws.settings.sidebar_open = true;
    std::fs::create_dir(&ws.state_path).unwrap();
    assert!(!ws.save_state());
    assert!(
        ws.notices
            .iter()
            .any(|n| n.text.starts_with("Preferences not saved:"))
    );
    assert!(!ws.settings_path.exists());
}

#[test]
fn a_first_launch_that_only_saved_window_state_is_not_repeated_once_connected() {
    let scratch = crate::app::scratch::Folder::new("first-run-state");
    let path = scratch.join("workspace.json");
    let launch = || {
        let mut settings = Settings::load(&path).unwrap();
        assert!(settings.fresh_install, "no settings file was written");
        settings.hosts[0].endpoint = default_socket_endpoint();
        offline_launch(&["rex-rune"], settings, path.clone(), None).0
    };
    let mut first = launch();
    assert!(first.first_run());
    settle_window(&mut first, [1100., 750.]);
    assert!(first.state_path.exists() && !path.exists());
    assert!(first.first_run(), "a resized window has chosen nothing");
    // Still nothing to connect to: the setup view is what the second launch needs too.
    let mut second = launch();
    assert!(second.first_run());
    assert_eq!(second.settings.window_size, Some([1100., 750.]));

    let mut tx = Tx::default();
    second.hosts[0].model.connected = true;
    second.hosts[0].model.sessions = vec![session("work")];
    worker_selects(&mut second, 0, "work", &mut tx);
    assert!(!path.exists());
    assert!(
        !launch().first_run(),
        "a launch after a session was shown is no first launch"
    );
}
