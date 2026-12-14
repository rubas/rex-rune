//! Two production host workers on one session of the disposable server that
//! independent-tabs-private.py starts (#237): each keeps its own active tab.
use anyhow::{Context, Result, ensure};
use rex_rune::{
    connection::{HostCommand, HostConnection, HostModel, HumanClose},
    layout::shell_layout,
};
use serde_json::json;
use std::{
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

static CHECKS: AtomicUsize = AtomicUsize::new(0);

fn wait<T>(
    host: &HostConnection,
    what: &str,
    check: impl Fn(&HostModel) -> Option<T>,
) -> Result<T> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        {
            let model = host.model.lock().unwrap();
            if let Some(value) = check(&model) {
                return Ok(value);
            }
            ensure!(
                Instant::now() < deadline,
                "{what}: {}; notice: {:?}",
                model.status,
                model.notice
            );
        }
        let _ = host.wake.recv_timeout(Duration::from_millis(20));
    }
}

fn pass(what: &str) {
    CHECKS.fetch_add(1, Ordering::Relaxed);
    println!("ok: {what}");
}

fn tab(m: &HostModel, session: &str) -> Option<String> {
    m.active_window_id(session).map(str::to_owned)
}

/// The server's own active tab, as this client last read it.
fn server_tab(m: &HostModel, session: &str) -> Option<String> {
    m.views.get(session)?.active_window_id.clone()
}

fn tabs(m: &HostModel, session: &str) -> Vec<String> {
    m.views.get(session).map_or_else(Vec::new, |v| {
        v.windows
            .iter()
            .filter_map(|w| w.window_id.clone())
            .collect()
    })
}

fn blocks_of(m: &HostModel, session: &str, window: &str) -> Vec<String> {
    m.views
        .get(session)
        .and_then(|v| {
            v.windows
                .iter()
                .find(|w| w.window_id.as_deref() == Some(window))
        })
        .map_or_else(Vec::new, |w| {
            w.layers
                .iter()
                .flat_map(|l| &l.blocks)
                .filter_map(|b| b.block_id.clone())
                .collect()
        })
}

/// This client streams its own tab's terminal and no other tab's.
fn streams(m: &HostModel, session: &str, shown: &str) -> bool {
    let live = |block: &String| {
        m.terminals
            .get(block)
            .is_some_and(|t| t.model.lock().unwrap().connected)
    };
    let ours = blocks_of(m, session, shown);
    !ours.is_empty() && ours.iter().all(live)
}

fn navigate(host: &HostConnection, id: u64, session: &str, window: &str) -> Result<()> {
    host.commands.send(HostCommand::Navigate {
        id,
        deadline: Instant::now() + Duration::from_secs(8),
        session: session.into(),
        window: Some(window.into()),
    })?;
    wait(host, "navigation", |m| {
        (m.navigation_result == Some((id, true))).then_some(())
    })
}

fn new_tab(host: &HostConnection, session: &str, focus: bool) -> Result<()> {
    let layout = shell_layout(Some("/bin/sh"), None);
    host.commands.send(HostCommand::Request {
        method: "session.new_window".into(),
        payload: json!({"session_id":session,"layout":layout,"focus":focus}),
    })?;
    Ok(())
}

fn close_tab(host: &HostConnection, session: &str, window: &str) -> Result<()> {
    host.commands.send(HostCommand::Close {
        kind: HumanClose::Tab,
        payload: json!({"session_id":session,"window_id":window}),
        epoch: None,
        undo_for_secs: None,
    })?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    ensure!(args.len() == 2, "private Unix endpoint required");
    let path = Path::new(
        args[1]
            .strip_prefix("unix://")
            .context("private Unix endpoint required")?,
    );
    ensure!(
        path.is_absolute()
            && path.file_name().is_some_and(|n| n == "rex.sock")
            && path
                .parent()
                .and_then(Path::file_name)
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("rex-independent-tabs-")),
        "only the fixture's private socket is accepted"
    );
    let endpoint = args[1].clone();

    let a = HostConnection::spawn(
        endpoint.clone(),
        None,
        Some(rex_rune::connection::NewSession {
            label: Some("tabs".into()),
            shell: Some("/bin/sh".into()),
            ..Default::default()
        }),
        None,
        true,
        None,
    );
    let (sid, t1) = wait(&a, "client A on its first tab", |m| {
        let sid = m.selected.clone()?;
        let t1 = tab(m, &sid)?;
        (m.connected && streams(m, &sid, &t1)).then_some((sid, t1))
    })?;
    let b = HostConnection::spawn(endpoint, Some(sid.clone()), None, None, true, None);
    wait(&b, "client B on the same tab", |m| {
        (m.connected && m.selected.as_deref() == Some(&sid) && tab(m, &sid).as_deref() == Some(&t1))
            .then_some(())
    })?;
    pass("both clients start on the server's active tab");

    // B opens T2 and focuses it, then T3 without focus.
    new_tab(&b, &sid, true)?;
    let t2 = wait(&b, "client B on its new tab", |m| {
        tab(m, &sid).filter(|t| *t != t1)
    })?;
    new_tab(&b, &sid, false)?;
    let t3 = wait(&b, "a third tab", |m| {
        let all = tabs(m, &sid);
        (all.len() == 3).then(|| all[2].clone())
    })?;
    ensure!(
        tab(&b.model.lock().unwrap(), &sid).as_deref() == Some(&t2),
        "B left T2"
    );
    pass("B moves to the tab it opened, and not to one it opened without focus");
    let t2_blocks = wait(&a, "A sees T2 active on the server", |m| {
        (tabs(m, &sid).len() == 3 && server_tab(m, &sid).as_deref() == Some(&t2))
            .then(|| blocks_of(m, &sid, &t2))
    })?;
    {
        let m = a.model.lock().unwrap();
        ensure!(tab(&m, &sid).as_deref() == Some(&t1), "A followed B to T2");
        ensure!(streams(&m, &sid, &t1), "A stopped streaming T1");
        ensure!(
            t2_blocks.iter().all(|b| !m.terminals.contains_key(b)),
            "A streams B's tab"
        );
    }
    pass("A stays on T1, streams T1 and not T2, although the server made T2 active");

    navigate(&b, 1, &sid, &t1)?;
    wait(&a, "A sees T1 active again", |m| {
        (server_tab(m, &sid).as_deref() == Some(&t1)).then_some(())
    })?;
    ensure!(
        tab(&b.model.lock().unwrap(), &sid).as_deref() == Some(&t1),
        "B is not on T1"
    );
    ensure!(
        tab(&a.model.lock().unwrap(), &sid).as_deref() == Some(&t1),
        "A left T1"
    );
    pass("B goes back to T1; A is still on T1");

    navigate(&a, 2, &sid, &t2)?;
    wait(&a, "A streams T2", |m| streams(m, &sid, &t2).then_some(()))?;
    wait(&b, "B sees T2 active", |m| {
        (server_tab(m, &sid).as_deref() == Some(&t2)).then_some(())
    })?;
    ensure!(
        tab(&b.model.lock().unwrap(), &sid).as_deref() == Some(&t1),
        "B followed A"
    );
    pass("A moves to T2; B stays on T1");

    // B closes A's tab: A steps to the tab now in its place, T3.
    close_tab(&b, &sid, &t2)?;
    wait(&a, "A on T3 after its tab closed", |m| {
        (tabs(m, &sid).len() == 2 && tab(m, &sid).as_deref() == Some(&t3) && streams(m, &sid, &t3))
            .then_some(())
    })?;
    ensure!(
        tab(&b.model.lock().unwrap(), &sid).as_deref() == Some(&t1),
        "B moved"
    );
    pass("B closes A's tab; A steps to its neighbour T3 and streams it");

    // The server's tab is T1 (B's) when A reconnects; A comes back on T3.
    navigate(&b, 3, &sid, &t1)?;
    wait(&a, "A sees T1 active", |m| {
        (server_tab(m, &sid).as_deref() == Some(&t1)).then_some(())
    })?;
    let epoch = a.model.lock().unwrap().connection_epoch;
    a.commands.send(HostCommand::Reconnect)?;
    a.commands.send(HostCommand::Reconnect)?;
    wait(&a, "A reconnected", |m| {
        (m.connected && m.connection_epoch > epoch && streams(m, &sid, &t3)).then_some(())
    })?;
    ensure!(
        tab(&a.model.lock().unwrap(), &sid).as_deref() == Some(&t3),
        "A lost T3"
    );
    pass("A reconnects and keeps T3 while the server's active tab is T1");

    // A closes B's tab, T1, and undoes it: A shows the restored tab; B had stepped away.
    close_tab(&a, &sid, &t1)?;
    wait(&b, "B steps off its closed tab", |m| {
        (tabs(m, &sid).len() == 1 && tab(m, &sid).as_deref() == Some(&t3)).then_some(())
    })?;
    wait(&a, "A sees T1 gone", |m| {
        (tabs(m, &sid).len() == 1).then_some(())
    })?;
    let epoch = a.model.lock().unwrap().connection_epoch;
    a.commands.send(HostCommand::UndoClose { epoch })?;
    wait(&a, "A on the restored T1", |m| {
        (tabs(m, &sid).len() == 2 && tab(m, &sid).as_deref() == Some(&t1) && streams(m, &sid, &t1))
            .then_some(())
    })?;
    wait(&b, "B sees T1 back", |m| {
        (tabs(m, &sid).len() == 2).then_some(())
    })?;
    ensure!(
        tab(&b.model.lock().unwrap(), &sid).as_deref() == Some(&t3),
        "B followed the undo"
    );
    pass("A undoes its close and shows the restored T1; B stays on T3");

    drop(a);
    drop(b);
    ensure!(
        rex_rune::connection::wait_for_hosts(Duration::from_secs(3)),
        "workers did not stop"
    );
    println!(
        "independent tabs: {} checks passed",
        CHECKS.load(Ordering::Relaxed)
    );
    Ok(())
}
