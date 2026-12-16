//! Read-only: what one connection knows about every terminal of every session, one JSON line
//! per tab, to compare with `rex window ls --json`, `rex block call` and `rex capture`. It
//! sends no command: like the app on connecting, it attaches the session the server offers and
//! reads the others without opening them. It prints once the pass of reads is through, then
//! again, from what live events have changed since, for each line on standard input, until the
//! input ends; an empty line ends each print. A pane the pass could not read stays unnamed; the
//! probe waits for the rest at most a minute.
use rex_rune::connection::{
    HostConnection, HostModel,
    activity::{BlockedKind, TERMINAL},
};
use rexrs::api::session;
use serde_json::json;
use std::io::BufRead;
use std::time::{Duration, Instant};

fn panes(model: &HostModel) -> impl Iterator<Item = &str> {
    model
        .views
        .values()
        .flat_map(|v| &v.windows)
        .flat_map(|w| &w.layers)
        .flat_map(|l| &l.blocks)
        .filter(|b| b.creator_name.as_deref() == Some(TERMINAL))
        .filter_map(|b| b.block_id.as_deref())
}

/// The pane a tab shows in front: its focused pane, else its first.
fn front(window: &session::Window) -> Option<&str> {
    let blocks = || {
        window
            .layers
            .iter()
            .flat_map(|l| &l.blocks)
            .filter_map(|b| b.block_id.as_deref())
    };
    window
        .focused_block_id
        .as_deref()
        .filter(|f| blocks().any(|b| b == *f))
        .or_else(|| blocks().next())
}

fn print(endpoint: &str, m: &HostModel) {
    for s in &m.sessions {
        let Some(view) = m.views.get(&s.session_id) else {
            continue;
        };
        for window in &view.windows {
            let pane = front(window);
            let status: Vec<_> = pane
                .and_then(|b| m.activity.get(b))
                .into_iter()
                .flatten()
                .map(|(id, r)| {
                    json!({"id":id,"state":format!("{:?}", r.state),
                        "kind":r.kind.map(|k: BlockedKind| format!("{k:?}")),
                        "for_s":r.age.map(|a| a.elapsed(Instant::now()).as_secs()),
                        "reported":r.age.map(|a| a.reported),"app":r.app})
                })
                .collect();
            println!(
                "{}",
                json!({
                    "endpoint": endpoint,
                    "session": s.session_id,
                    "session_label": s.label,
                    "opened": m.selected.as_deref() == Some(s.session_id.as_str()),
                    "window": window.window_id,
                    "tab_label": window.label,
                    "pane": pane,
                    "title": pane.and_then(|b| m.title(b)),
                    "folder": pane.and_then(|b| m.directory_of(b)),
                    "cwd": pane.and_then(|b| m.places.get(b)).and_then(|p| p.cwd.clone()),
                    "program": pane.and_then(|b| m.programs.get(b)),
                    "status": status,
                })
            );
        }
    }
}

fn main() -> anyhow::Result<()> {
    let endpoints: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(!endpoints.is_empty(), "one or more Rex endpoints required");
    let hosts: Vec<_> = endpoints
        .iter()
        .map(|e| HostConnection::spawn(e.clone(), None, None, None, false, None))
        .collect();
    let deadline = Instant::now() + Duration::from_secs(60);
    for (endpoint, host) in endpoints.iter().zip(&hosts) {
        let start = Instant::now();
        loop {
            let m = host.model.lock().expect("host model");
            let named = |b: &str| m.foreground.contains_key(b) || m.programs.contains_key(b);
            if m.connected && !m.activity_reading && !m.names_reading && panes(&m).all(named) {
                break;
            }
            if Instant::now() >= deadline {
                let unnamed: Vec<_> = panes(&m).filter(|b| !named(b)).collect();
                eprintln!("{endpoint}: still unnamed after a minute: {unnamed:?}");
                break;
            }
            drop(m);
            std::thread::sleep(Duration::from_millis(50));
        }
        let m = host.model.lock().expect("host model");
        eprintln!(
            "{endpoint}: {} sessions, {} panes read in {:.1} s",
            m.sessions.len(),
            panes(&m).count(),
            start.elapsed().as_secs_f64()
        );
        print(endpoint, &m);
    }
    println!();
    for line in std::io::stdin().lock().lines() {
        line?;
        for (endpoint, host) in endpoints.iter().zip(&hosts) {
            print(endpoint, &host.model.lock().expect("host model"));
        }
        println!();
    }
    drop(hosts);
    Ok(())
}
