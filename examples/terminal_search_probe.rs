//! Read-only: how long Find a terminal takes to search what the terminals of real hosts show.
//! It connects as the app does, without opening a session or sending a command, then reads
//! every terminal of every session once, as a search does (`HostCommand::ReadTexts`), and
//! prints when the first and the last terminal showing NEEDLE came in and when every read was
//! through; then how long matching a search over all that text takes, as each key typed does.
//!
//! Usage: terminal_search_probe NEEDLE ENDPOINT...
use anyhow::Context as _;
use rex_rune::{
    connection::{HostCommand, HostConnection, HostModel, activity::TERMINAL},
    terminal_text::Text,
};
use serde_json::json;
use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};

/// Every terminal pane of every session the host knows the layout of, with its session.
fn panes(m: &HostModel) -> Vec<(String, String)> {
    m.views
        .iter()
        .flat_map(|(session, view)| {
            view.windows
                .iter()
                .flat_map(|w| &w.layers)
                .flat_map(|l| &l.blocks)
                .filter(|b| b.creator_name.as_deref() == Some(TERMINAL))
                .filter_map(move |b| Some((session.clone(), b.block_id.clone()?)))
        })
        .collect()
}

fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 10_000.).round() / 10.
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let needle = args
        .next()
        .context("usage: terminal_search_probe NEEDLE ENDPOINT...")?;
    let endpoints: Vec<String> = args.collect();
    anyhow::ensure!(!endpoints.is_empty(), "one or more Rex endpoints required");
    let hosts: Vec<_> = endpoints
        .iter()
        .map(|e| HostConnection::spawn(e.clone(), None, None, None, false, None))
        .collect();
    // Each host knows every session's layout once its pass of reads is through.
    let deadline = Instant::now() + Duration::from_secs(60);
    for (endpoint, host) in endpoints.iter().zip(&hosts) {
        let mut asked = false;
        loop {
            let m = host.model.lock().expect("host model");
            let known = m
                .sessions
                .iter()
                .all(|s| m.views.contains_key(&s.session_id));
            if m.connected && !m.activity_reading && known {
                break;
            }
            if m.connected && !m.activity_reading && !asked {
                let ids = m.sessions.iter().map(|s| s.session_id.clone()).collect();
                host.commands.send(HostCommand::PrefetchViews(ids))?;
                asked = true;
            }
            anyhow::ensure!(
                Instant::now() < deadline,
                "{endpoint}: not ready in a minute"
            );
            drop(m);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let blocks: Vec<_> = hosts
        .iter()
        .map(|h| panes(&h.model.lock().expect("host model")))
        .collect();
    let start = Instant::now();
    for (host, blocks) in hosts.iter().zip(&blocks) {
        host.commands.send(HostCommand::ReadTexts {
            id: 1,
            blocks: blocks.clone(),
        })?;
    }
    let mut matched = HashSet::new();
    let (mut first, mut last_match) = (None, None);
    let mut done = vec![None; hosts.len()];
    while done.iter().any(Option::is_none) {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(120),
            "reads timed out"
        );
        for (i, host) in hosts.iter().enumerate() {
            let m = host.model.lock().expect("host model");
            for (block, text) in &m.texts.read {
                if !matched.contains(&(i, block.clone())) && text.find(&needle).is_some() {
                    matched.insert((i, block.clone()));
                    first.get_or_insert(start.elapsed());
                    last_match = Some(start.elapsed());
                }
            }
            if done[i].is_none() && m.texts.id == 1 && m.texts.reading.is_empty() {
                done[i] = Some(start.elapsed());
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let texts: Vec<Arc<Text>> = hosts
        .iter()
        .flat_map(|h| {
            let m = h.model.lock().expect("host model");
            m.texts.read.values().cloned().collect::<Vec<_>>()
        })
        .collect();
    // A key typed: the new search over every text read, as the list does once per search.
    let mut runs: Vec<Duration> = (0..21)
        .map(|_| {
            let at = Instant::now();
            let found = texts.iter().filter(|t| t.find(&needle).is_some()).count();
            std::hint::black_box(found);
            at.elapsed()
        })
        .collect();
    runs.sort();
    let failed: usize = hosts
        .iter()
        .map(|h| h.model.lock().expect("host model").texts.failed.len())
        .sum();
    println!(
        "{}",
        json!({
            "hosts": endpoints.len(),
            "panes": blocks.iter().map(Vec::len).sum::<usize>(),
            "read": texts.len(),
            "failed": failed,
            "bytes": texts.iter().map(|t| t.len()).sum::<usize>(),
            "largest": texts.iter().map(|t| t.len()).max(),
            "matching": matched.len(),
            "first_match_ms": first.map(ms),
            "last_match_ms": last_match.map(ms),
            "per_host_done_ms": done.iter().map(|d| d.map(ms)).collect::<Vec<_>>(),
            "all_done_ms": done.iter().flatten().max().copied().map(ms),
            "match_all_median_ms": ms(runs[runs.len() / 2]),
        })
    );
    drop(hosts);
    Ok(())
}
