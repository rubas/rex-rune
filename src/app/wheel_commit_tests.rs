//! A wheel turn that only forwards to the program draws nothing new.
use super::pane_verb_tests::{framed_terminal, rect};
use super::*;
use rex_rune::{connection::Command, terminal::copy_mode::CopyModeOp};

fn fixture(output: &[u8]) -> (Runtime<Workspace>, flume::Receiver<HostCommand>) {
    let (mut ws, _host) = tabbed_workspace("single");
    let (sender, sent) = flume::unbounded();
    framed_terminal(&mut ws, "block:a", &sender, output);
    let mut rt = runtime(ws);
    // The live-only self-check adds commits of its own in debug builds.
    rt.check_live_only(false);
    for _ in 0..8 {
        rt.frame(1. / 60.);
    }
    let _ = sent.try_iter().count();
    (rt, sent)
}

/// One wheel turn over the grid, as the number of commits it caused.
fn wheel(rt: &mut Runtime<Workspace>, dy: f32) -> u64 {
    let [x, y, _, _] = rect(rt, "grid:block:a");
    let cell = rt.state.metrics().cell;
    let before = rt.stats.commits;
    rt.wheel_event(
        rune::WheelEvent::new(0., dy * cell.1)
            .at(x + cell.0, y + cell.1)
            .mods(Mods::default()),
    );
    rt.frame(1. / 60.);
    rt.stats.commits - before
}

fn commands(sent: &flume::Receiver<HostCommand>) -> Vec<Command> {
    sent.try_iter()
        .map(|event| match event {
            HostCommand::Terminal { command, .. } => command,
            _ => panic!("unexpected host command"),
        })
        .collect()
}

#[test]
fn a_wheel_turn_a_tracking_program_reads_commits_nothing() {
    // DEC 1000: the program reports the wheel itself, so the turn is only input.
    let (mut rt, sent) = fixture(b"tracking\x1b[?1000h");
    assert_eq!(wheel(&mut rt, -1.), 0, "forwarding a turn draws nothing");
    let sent = commands(&sent);
    assert!(
        sent.iter()
            .any(|command| matches!(command, Command::Wheel(_))),
        "the turn still reached the program"
    );
}

#[test]
fn a_wheel_turn_a_dead_terminal_scrolls_commits_nothing() {
    // Not live, so the turn scrolls this client's copy of the scrollback and the frame
    // arrives from the data worker afterwards.
    let (mut rt, sent) = fixture(b"scrollback\r\n");
    let key = rt.state.term_key("block:a");
    {
        let term = rt.state.terminals.get(&key).expect("the pane");
        let mut model = term.connection.model.lock().unwrap();
        model.connected = false;
        model.control_connected = false;
    }
    assert_eq!(wheel(&mut rt, -1.), 0, "a local scroll draws nothing here");
    let sent = commands(&sent);
    assert!(
        sent.iter()
            .any(|command| matches!(command, Command::Scroll(_))),
        "the turn still asked the worker to scroll"
    );
}

#[test]
fn a_wheel_turn_below_one_line_commits_nothing() {
    let (mut rt, sent) = fixture(b"sub-line\x1b[?1000h");
    assert_eq!(wheel(&mut rt, -0.25), 0, "a sub-line delta draws nothing");
    assert!(commands(&sent).is_empty(), "and sends nothing");
}

/// One wheel event over `key`'s grid, with the host commands it produced.
fn send_wheel_to(
    rt: &mut Runtime<Workspace>,
    sent: &flume::Receiver<HostCommand>,
    key: &str,
    event: rune::WheelEvent,
) -> Vec<Command> {
    let [x, y, _, _] = rect(rt, key);
    let cell = rt.state.metrics().cell;
    rt.wheel_event(event.at(x + cell.0, y + cell.1));
    rt.frame(1. / 60.);
    commands(sent)
}

fn send_wheel(
    rt: &mut Runtime<Workspace>,
    sent: &flume::Receiver<HostCommand>,
    event: rune::WheelEvent,
) -> Vec<Command> {
    send_wheel_to(rt, sent, "grid:block:a", event)
}

/// Assert the commands are exactly these local scrolls.
#[track_caller]
fn assert_scroll(commands: Vec<Command>, want: &[isize]) {
    let got: Vec<isize> = commands
        .into_iter()
        .map(|command| match command {
            Command::Scroll(lines) => lines,
            _ => panic!("expected only local Scroll commands"),
        })
        .collect();
    assert_eq!(got, want);
}

fn copy_scrolls(commands: Vec<Command>) -> Vec<i32> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            Command::CopyMode(input) => match input.op {
                CopyModeOp::Scroll(lines) => Some(lines),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[test]
fn notched_wheel_scrolls_three_lines_per_notch_scaled_by_multiplier() {
    let (mut rt, sent) = fixture(b"scrollback\r\n");
    let notch = rune::WheelEvent::new(0., -120.)
        .ticks(Some(-1.0))
        .notch(true);
    assert_scroll(send_wheel(&mut rt, &sent, notch), &[3]);
    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 2.0);
    assert_scroll(send_wheel(&mut rt, &sent, notch), &[6]);

    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 0.5);
    assert_scroll(send_wheel(&mut rt, &sent, notch), &[1]);
    assert_scroll(send_wheel(&mut rt, &sent, notch), &[2]);

    // A direction reversal nets the remainder without an extra or missing line.
    let (mut rt, sent) = fixture(b"scrollback\r\n");
    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 0.5);
    assert_scroll(send_wheel(&mut rt, &sent, notch), &[1]);
    let reverse = rune::WheelEvent::new(0., 120.).ticks(Some(1.0)).notch(true);
    assert_scroll(send_wheel(&mut rt, &sent, reverse), &[-1]);

    let (mut rt, sent) = fixture(b"scrollback\r\n");
    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 0.25);
    assert_scroll(send_wheel(&mut rt, &sent, notch), &[]);
    assert_scroll(send_wheel(&mut rt, &sent, notch), &[1]);
    assert_scroll(send_wheel(&mut rt, &sent, notch), &[1]);
    assert_scroll(send_wheel(&mut rt, &sent, notch), &[1]);
}

#[test]
fn precise_touchpad_wheel_scales_with_multiplier_and_interface_zoom() {
    let (mut rt, sent) = fixture(b"scrollback\r\n");
    rt.update(|s, _| s.settings.ui_scale = 1.2);
    let cell = rt.state.metrics().cell;
    let scale = rt.state.ui_scale();
    assert!((scale - 1.2).abs() < 1e-5);
    let touch = rune::WheelEvent::new(0., -cell.1 * scale * 12.0).precise(true);
    assert_scroll(send_wheel(&mut rt, &sent, touch), &[12]);
    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 2.0);
    assert_scroll(send_wheel(&mut rt, &sent, touch), &[24]);
    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 0.5);
    assert_scroll(send_wheel(&mut rt, &sent, touch), &[6]);
}

#[test]
fn shift_and_page_wheel_events_keep_vertical_scrolling_and_the_multiplier() {
    let (mut rt, sent) = fixture(b"scrollback\r\n");
    let cell = rt.state.metrics().cell;
    // A page event keeps the raw page count in ticks but scrolls by its page delta.
    let page = rune::WheelEvent::new(0., -cell.1 * 4.0)
        .ticks(Some(-1.0))
        .notch(true)
        .page(true);
    assert_scroll(send_wheel(&mut rt, &sent, page), &[4]);
    // Rune's Shift-routed notched wheel has only horizontal dx, dy 0 and ticks Some(-1).
    let shift = rune::WheelEvent::new(-120., 0.)
        .ticks(Some(-1.0))
        .notch(true)
        .mods(Mods {
            shift: true,
            ..Mods::default()
        });
    assert_scroll(send_wheel(&mut rt, &sent, shift), &[3]);
    let shift_page = rune::WheelEvent::new(-100., 0.)
        .ticks(Some(-1.0))
        .notch(true)
        .page(true)
        .unrouted_dy(Some(-cell.1 * 5.0))
        .mods(Mods {
            shift: true,
            ..Mods::default()
        });
    assert_scroll(send_wheel(&mut rt, &sent, shift_page), &[5]);
    let shift_tickless = rune::WheelEvent::new(-cell.1 * 2., 0.)
        .unrouted_dy(Some(-cell.1 * 2.))
        .mods(Mods {
            shift: true,
            ..Mods::default()
        });
    assert_scroll(send_wheel(&mut rt, &sent, shift_tickless), &[2]);
}

#[test]
fn mouse_reporting_alternate_and_copy_mode_scale_with_multiplier_and_shift_stays_local() {
    let (mut rt, sent) = fixture(b"tracking\x1b[?1000h");
    let notch = rune::WheelEvent::new(0., -120.)
        .ticks(Some(-1.0))
        .notch(true);
    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 2.0);
    let forwarded = send_wheel(&mut rt, &sent, notch);
    assert_eq!(forwarded.len(), 6);
    for command in &forwarded {
        assert!(
            matches!(command, Command::Wheel(p) if p["delta_y"] == 1),
            "a notch reports each line separately"
        );
    }
    let shift = rune::WheelEvent::new(-120., 0.)
        .ticks(Some(-1.0))
        .notch(true)
        .mods(Mods {
            shift: true,
            ..Mods::default()
        });
    assert_scroll(send_wheel(&mut rt, &sent, shift), &[6]);

    // Alternate-screen arrow scrolling follows the multiplier too.
    let (mut rt, sent) = fixture(b"\x1b[?1049h");
    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 2.0);
    let scrolled = send_wheel(&mut rt, &sent, notch);
    assert_eq!(scrolled.len(), 12);
    for (index, command) in scrolled.iter().enumerate() {
        let Command::Key(payload) = command else {
            panic!("expected alternate-screen arrow input");
        };
        assert_eq!(payload["key"], "arrow_down");
        assert_eq!(
            payload["action"],
            if index % 2 == 0 { "press" } else { "release" }
        );
    }

    let (mut rt, sent) = fixture(b"scrollback\r\n");
    rt.update(|s, tx| s.enter_copy_mode(tx));
    let _ = sent.try_iter().count();
    assert!(rt.state.in_copy_mode());
    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 2.0);
    let ops: Vec<_> = send_wheel(&mut rt, &sent, notch)
        .into_iter()
        .filter_map(|command| match command {
            Command::CopyMode(input) => Some(input.op),
            _ => None,
        })
        .collect();
    assert!(
        ops.iter().any(|op| matches!(op, CopyModeOp::Scroll(6))),
        "{ops:?}"
    );
}

#[test]
fn fractional_remainders_do_not_cross_destinations() {
    let notch = rune::WheelEvent::new(0., -120.)
        .ticks(Some(-1.0))
        .notch(true);
    let shift = rune::WheelEvent::new(-120., 0.)
        .ticks(Some(-1.0))
        .notch(true)
        .mods(Mods {
            shift: true,
            ..Mods::default()
        });

    // Shift+wheel (local history) and a program report keep separate remainders.
    let (mut rt, sent) = fixture(b"tracking\x1b[?1000h");
    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 0.5);
    let program = send_wheel(&mut rt, &sent, notch);
    assert_eq!(program.len(), 1);
    assert!(matches!(program[0], Command::Wheel(_)));
    assert_scroll(send_wheel(&mut rt, &sent, shift), &[1]);
    let program = send_wheel(&mut rt, &sent, notch);
    assert_eq!(program.len(), 1);
    assert!(matches!(program[0], Command::Wheel(_)));

    // Copy mode and normal local scrollback keep separate remainders, and leaving or
    // re-entering copy mode starts it cleanly.
    let (mut rt, sent) = fixture(b"scrollback\r\n");
    rt.update(|s, tx| s.enter_copy_mode(tx));
    let _ = sent.try_iter().count();
    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 0.5);
    assert_eq!(copy_scrolls(send_wheel(&mut rt, &sent, notch)), [1]);
    rt.update(|s, _| s.exit_copy_mode());
    let _ = sent.try_iter().count();
    assert_scroll(send_wheel(&mut rt, &sent, notch), &[1]);

    rt.update(|s, tx| s.enter_copy_mode(tx));
    let _ = sent.try_iter().count();
    assert_eq!(copy_scrolls(send_wheel(&mut rt, &sent, notch)), [1]);
    rt.update(|s, _| s.exit_copy_mode());
    let _ = sent.try_iter().count();
    rt.update(|s, tx| s.enter_copy_mode(tx));
    let _ = sent.try_iter().count();
    assert_eq!(copy_scrolls(send_wheel(&mut rt, &sent, notch)), [1]);
}

#[test]
fn whole_notch_after_fractional_tick_run_recovers_three_lines_per_notch() {
    let (mut rt, sent) = fixture(b"scrollback\r\n");
    let fractional = rune::WheelEvent::new(0., -60.).ticks(Some(-0.5));
    let whole = rune::WheelEvent::new(0., -120.)
        .ticks(Some(-1.0))
        .notch(true);
    assert_scroll(send_wheel(&mut rt, &sent, fractional), &[1]);
    assert_scroll(send_wheel(&mut rt, &sent, whole), &[3]);
    let key = rt.state.term_key("block:a");
    let remainder = rt.state.terminals[&key].scroll;
    assert!(
        (remainder - 0.5).abs() < 1e-4,
        "remainder {remainder} after 4.5 lines"
    );
}

#[test]
fn a_trackpad_begin_clears_wheel_notch_recovery() {
    let (mut rt, sent) = fixture(b"scrollback\r\n");
    let fractional = rune::WheelEvent::new(0., -60.).ticks(Some(-0.5));
    assert_scroll(send_wheel(&mut rt, &sent, fractional), &[1]);
    let began = rune::WheelEvent::new(0., 0.)
        .precise(true)
        .phase(rune::GesturePhase::Began);
    assert_scroll(send_wheel(&mut rt, &sent, began), &[]);
    let cell = rt.state.metrics().cell;
    let precise = rune::WheelEvent::new(0., -120.).precise(true);
    let expected = (0.5 + 120. / cell.1).trunc() as isize;
    assert!(expected > 3, "cell height {}", cell.1);
    assert_scroll(send_wheel(&mut rt, &sent, precise), &[expected]);
}

#[test]
fn value120_fractional_ticks_round_the_recovered_whole_notch() {
    let (mut rt, sent) = fixture(b"scrollback\r\n");
    let value120 = |v: f64| {
        let lines = -(v / 120.0) as f32;
        rune::WheelEvent::new(0., lines * 120.).ticks(Some(lines))
    };
    let whole = rune::WheelEvent::new(0., -120.)
        .ticks(Some(-1.0))
        .notch(true);
    let mut lines = 0;
    for commands in [
        send_wheel(&mut rt, &sent, value120(5.0)),
        send_wheel(&mut rt, &sent, value120(35.0)),
        send_wheel(&mut rt, &sent, whole),
    ] {
        for command in commands {
            let Command::Scroll(count) = command else {
                panic!("expected local scroll");
            };
            lines += count;
        }
    }
    assert_eq!(lines, 4);
}

#[test]
fn fractional_tick_calibrates_a_whole_notch_over_another_pane() {
    let (mut ws, _host) = tabbed_workspace("split");
    let (sender, sent) = flume::unbounded();
    framed_terminal(&mut ws, "block:b", &sender, b"left scrollback\r\n");
    framed_terminal(&mut ws, "block:c", &sender, b"right scrollback\r\n");
    let mut rt = runtime(ws);
    rt.check_live_only(false);
    for _ in 0..8 {
        rt.frame(1. / 60.);
    }
    let _ = sent.try_iter().count();
    let fractional = rune::WheelEvent::new(0., -60.).ticks(Some(-0.5));
    assert_scroll(
        send_wheel_to(&mut rt, &sent, "grid:block:b", fractional),
        &[1],
    );
    for _ in 0..11 {
        rt.frame(1. / 60.);
    }
    let whole = rune::WheelEvent::new(0., -120.)
        .ticks(Some(-1.0))
        .notch(true);
    assert_scroll(send_wheel_to(&mut rt, &sent, "grid:block:c", whole), &[3]);
}

#[test]
fn precise_deltas_outside_recovery_stay_on_the_point_scale() {
    let (mut rt, sent) = fixture(b"scrollback\r\n");
    let fractional = rune::WheelEvent::new(0., -60.).ticks(Some(-0.5));
    assert_scroll(send_wheel(&mut rt, &sent, fractional), &[1]);
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
    let cell = rt.state.metrics().cell;
    let late = rune::WheelEvent::new(0., -120.).precise(true);
    let expected = (0.5 + 120. / cell.1).trunc() as isize;
    assert_scroll(send_wheel(&mut rt, &sent, late), &[expected]);

    let (mut rt, sent) = fixture(b"scrollback\r\n");
    assert_scroll(send_wheel(&mut rt, &sent, fractional), &[1]);
    let cell = rt.state.metrics().cell;
    let non_integer = rune::WheelEvent::new(0., -cell.1 * 4.0).precise(true);
    assert_scroll(send_wheel(&mut rt, &sent, non_integer), &[4]);
}

#[test]
fn program_forwarding_caps_each_wheel_event_at_eight_lines() {
    let notch = rune::WheelEvent::new(0., -120.)
        .ticks(Some(-1.0))
        .notch(true);

    let (mut rt, sent) = fixture(b"tracking\x1b[?1000h");
    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 5.0);
    let forwarded = send_wheel(&mut rt, &sent, notch);
    assert_eq!(forwarded.len(), 8);
    for command in &forwarded {
        assert!(matches!(command, Command::Wheel(p) if p["delta_y"] == 1));
    }

    let (mut rt, sent) = fixture(b"\x1b[?1049h");
    rt.update(|s, _| s.settings.terminal.scroll_multiplier = 5.0);
    let scrolled = send_wheel(&mut rt, &sent, notch);
    assert_eq!(scrolled.len(), 16);
    for (index, command) in scrolled.iter().enumerate() {
        let Command::Key(payload) = command else {
            panic!("expected alternate-screen arrow input");
        };
        assert_eq!(payload["key"], "arrow_down");
        assert_eq!(
            payload["action"],
            if index % 2 == 0 { "press" } else { "release" }
        );
    }
}
