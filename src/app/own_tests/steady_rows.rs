//! Rows of the sidebar keep their place whatever their programs write.
use super::*;
use crate::app::snooze::When;
use rex_rune::settings::interface::SidebarMode;
use std::collections::{BTreeMap, BTreeSet};

/// Every row and section of the list, from the top.
fn places(rt: &Runtime<Workspace>, rows: &str) -> Vec<(String, [f32; 4])> {
    let mut places: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let key = e.key?;
            [rows, "terminal-section:", "focus-section:"]
                .iter()
                .any(|p| key.starts_with(p))
                .then_some((key, e.rect))
        })
        .collect();
    places.sort_by(|(_, a), (_, b)| a[1].total_cmp(&b[1]));
    places
}

/// Pins, a helper, a snoozed tab and terminals in every state, listed as `mode` lists them.
fn mixed(mode: Option<SidebarMode>) -> (Runtime<Workspace>, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx) = drawn_terminals();
    report(&mut ws, 1, "s-1-0", fact("opener", "other-1-0", 7));
    ws.terminal_list
        .helpers_open
        .insert((ws.hosts[1].id, window_id("other", 1)));
    let pin = ws.tab_target(0, "s", &window_id("s", 0)).unwrap();
    ws.toggle_pin_in_rail(&pin);
    ws.settings.pinned_expanded = true;
    let asleep = ws.tab_target(1, "third", &window_id("third", 0)).unwrap();
    ws.snooze_tab(&asleep, When::Hours(4));
    if let Some(mode) = mode {
        ws.set_sidebar_mode(mode);
    }
    let mut rt = runtime_at(ws, (1024., 1400.));
    settle(&mut rt);
    (rt, rx)
}

/// Titles, messages, states, ages, marks and the pointer change at random. While the order
/// stays the same, no row or section moves or changes its size.
#[test]
fn no_row_moves_while_the_order_stays_the_same() {
    const MESSAGES: [&str; 5] = [
        "",
        "Tests pass.",
        "Built 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08 today",
        "The migration is ready, and the archive has room for it.",
        "The import read every file twice, so each entry has a copy. Remove the copies or keep \
         the newest of each pair? Both take about an hour and can be undone until tomorrow.",
    ];
    const TITLES: [&str; 3] = [
        "Logs",
        "Rebuild the search index",
        "Compare the old and the new search index for every language we support",
    ];
    const STATES: [ProgramState; 5] = [
        ProgramState::Working,
        ProgramState::Blocked,
        ProgramState::Error,
        ProgramState::Done,
        ProgramState::Idle,
    ];
    for (mode, rows, detail) in [
        (None, "terminal:", "terminal-topic:"),
        (Some(SidebarMode::Focus), "focus-row:", "focus-subtitle:"),
    ] {
        let (mut rt, _rx) = mixed(mode);
        let base = Instant::now();
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let mut said = BTreeMap::new();
        let mut lines = BTreeSet::new();
        let mut steady = 0;
        let mut before = places(&rt, rows);
        for step in 0..160 {
            let h = rng.below(2);
            let session = ["s", "other", "third"][rng.below(3)];
            let i = rng.below(2);
            let block = panes(session, i).pop().unwrap();
            let what = rng.below(8);
            match what {
                0 | 1 => {
                    let name = title(TITLES[rng.below(TITLES.len())]);
                    rt.update(|s, _| report(s, h, &block, name));
                }
                2..=5 => {
                    // Most changes are a new message in the same state.
                    let (state, ago) = said.get(&(h, block.clone())).copied().unwrap_or((0, 60));
                    let state = if what == 5 {
                        rng.below(STATES.len())
                    } else {
                        state
                    };
                    let ago = if what == 4 { rng.next() % 9000 } else { ago };
                    said.insert((h, block.clone()), (state, ago));
                    let message = MESSAGES[rng.below(MESSAGES.len())];
                    rt.update(|s, _| {
                        record(s, h, &block, (STATES[state], message), base, ago);
                        s.track_activity(h);
                    });
                }
                6 => rt.update(|s, _| {
                    let tab = s.tab_target(h, session, &window_id(session, i)).unwrap();
                    let muted = s.tab_muted(h, &tab.window);
                    s.set_tab_muted(&tab, !muted);
                }),
                _ => {
                    let [x, y, w, h] = before[rng.below(before.len())].1;
                    rt.pointer_move(x + w / 2., y + h / 2.);
                }
            }
            settle(&mut rt);
            let after = places(&rt, rows);
            if after.iter().map(|p| &p.0).eq(before.iter().map(|p| &p.0)) {
                assert_eq!(after, before, "step {step}, change {what} of {block}");
                steady += 1;
            }
            before = after;
            lines.extend(rt.elements().into_iter().filter_map(|e| {
                let text = e.key.is_some_and(|k| k.starts_with(detail));
                text.then_some(e.rect[3] as u32)
            }));
        }
        assert!(steady > 80, "the order changed too often: {steady}");
        assert_eq!(lines, [15, 30].into(), "one and two lines of detail");
        std::fs::remove_file(&rt.state.settings_path).ok();
    }
}
