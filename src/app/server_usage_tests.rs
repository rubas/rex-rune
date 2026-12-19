use super::*;
use crate::app::tests::pane_verb_tests::{Camera, rect, studio};

fn hover(rt: &mut Runtime<Workspace>, index: usize) {
    let id = rt.state.hosts[index].id;
    let [x, y, w, h] = rect(rt, &format!("open-projects:{}", id.0));
    rt.pointer_move(x + w * 0.5, y + h * 0.5);
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
}

#[test]
fn server_usage_draw() {
    let Some(mut camera) = Camera::new() else {
        return;
    };
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    for (size, light) in [((1024., 900.), true), ((640., 480.), false)] {
        let (mut ws, _rx) = drawn_terminals();
        ws.hosts[1].model.server_usage = Some((
            Instant::now(),
            rex_rune::connection::server_usage::Usage {
                cpus: 16,
                load: 5.25,
                used: 19 << 30,
                total: 32 << 30,
            },
        ));
        if light {
            ws.chrome.palette = crate::app::theme::palette_of(
                &rex_rune::chrome_theme::ChromeTheme::from_id("catppuccin_latte"),
            );
        }
        ws.viewport = [size.0, size.1];
        let mut rt = studio(ws, size, Env::new(!light, 2.), true);
        settle(&mut rt);
        hover(&mut rt, 1);
        camera.snap(&mut rt, if light { "usage" } else { "usage-small" });
    }
}

#[test]
fn resting_on_one_host_never_queries_another_or_disrupts_the_project_button() {
    use rex_rune::connection::{
        keymap::Snapshot,
        server_usage::{ACTION, Usage},
    };
    use rexrs::api::client::{InspectResponseAction, KeymapResponse};
    let (mut ws, rx) = drawn_terminals();
    let reply = KeymapResponse {
        actions: vec![InspectResponseAction::new(ACTION).kind("lua")],
        ..Default::default()
    };
    ws.hosts[1].model.keymap = Some(std::sync::Arc::new(Snapshot {
        generation: ws.keymap_generation,
        resolved: rex_rune::keymap::Resolved::from_server(
            &reply,
            &ws.settings.shortcut_file.overrides,
        ),
        reply,
    }));
    let mut rt = runtime_at(ws, (640., 480.));
    let requests = |index: usize| {
        rx[index]
            .try_iter()
            .filter(|cmd| matches!(cmd, HostCommand::ReadServerUsage { .. }))
            .count()
    };
    settle(&mut rt);
    assert_eq!(requests(1), 0);
    hover(&mut rt, 0);
    assert_eq!(requests(0), 0);
    assert_eq!(
        element_text(&rt, "server-usage"),
        ["laptop", "Sessions", "3"]
    );
    hover(&mut rt, 1);
    assert_eq!(requests(1), 1);
    assert_eq!(
        element_text(&rt, "server-usage"),
        ["build-server", "Sessions", "3"]
    );
    rt.update(|s, _| {
        s.hosts[1].model.server_usage = Some((
            Instant::now(),
            Usage {
                cpus: 8,
                load: 1.25,
                used: 1 << 30,
                total: 2 << 30,
            },
        ))
    });
    settle(&mut rt);
    let labels = element_text(&rt, "server-usage");
    assert!(labels.contains(&"1.25 / 8 CPUs".to_string()), "{labels:?}");
    assert!(labels.contains(&"1.0 / 2.0 GiB".to_string()), "{labels:?}");
    rt.pointer_move(320., 100.);
    settle(&mut rt);
    assert!(keys(&rt, "server-usage").is_empty());
    hover(&mut rt, 1);
    assert_eq!(requests(1), 0);
    let key = format!("open-projects:{}", rt.state.hosts[1].id.0);
    click(&mut rt, &key);
    settle(&mut rt);
    assert!(keys(&rt, "server-usage").is_empty());
}
