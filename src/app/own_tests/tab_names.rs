//! A tab with an agent goes by its agent, whichever of its panes has the focus.
use super::*;

/// "other"'s first tab, two panes side by side, with `front` in front.
const LEFT: &str = "other-0-0";
const RIGHT: &str = "other-0-1";

fn focus(ws: &mut Workspace, front: &str) {
    let view = ws.hosts[1].model.views.get_mut("other").unwrap();
    view.windows[0].focused_block_id = Some(front.into());
}

fn tab(ws: &Workspace) -> Terminal {
    find(&ws.terminals(1, Instant::now()), "other", 0).clone()
}

/// What tells the person which tab this is.
fn identity(ws: &Workspace) -> [Option<String>; 5] {
    let t = tab(ws);
    let window = &ws.hosts[1].model.views["other"].windows[0];
    [
        Some(t.name),
        t.facts.repo,
        t.program.name,
        t.folder,
        Some(crate::app::activity::tab_name(
            &ws.hosts[1].model,
            window,
            false,
        )),
    ]
}

fn agent(ws: &mut Workspace, block: &str, pid: u64, name: &str, repo: &str) {
    let folder = format!("/home/me/{repo}");
    report(ws, 1, block, process_as(pid, "codex", &folder));
    report(ws, 1, block, title(name));
    report(ws, 1, block, fact("model", "astra", pid));
    report(ws, 1, block, fact("repo", repo, pid));
}

fn shell(ws: &mut Workspace, block: &str) {
    report(ws, 1, block, process_as(9, "zsh", "/home/me/notes"));
    report(ws, 1, block, title("me@laptop:~/notes"));
}

fn is(name: &str, repo: &str) -> [Option<String>; 5] {
    let folder = format!("~/{repo}");
    [name, repo, "codex", &folder, name].map(|s| Some(s.to_owned()))
}

#[test]
fn a_tab_keeps_its_agents_name_project_and_icon_wherever_the_focus_is() {
    // The agent on either side of a shell, with the reports in either order.
    for (its, other) in [(LEFT, RIGHT), (RIGHT, LEFT)] {
        for shell_first in [true, false] {
            let (mut ws, _rx) = fixture();
            if shell_first {
                shell(&mut ws, other);
            }
            agent(&mut ws, its, 7, "Fix the parser", "app");
            if !shell_first {
                shell(&mut ws, other);
            }
            for front in [its, other, its] {
                focus(&mut ws, front);
                assert_eq!(identity(&ws), is("Fix the parser", "app"), "{front}");
                // The tab strip colours its first icon as the pane in front.
                let model = &ws.hosts[1].model;
                let window = &model.views["other"].windows[0];
                let first = crate::app::activity::tab_programs(model, window).swap_remove(0);
                let program = if front == its { "codex" } else { "zsh" };
                assert_eq!(first.name.as_deref(), Some(program), "{front}");
            }
        }
    }
}

#[test]
fn a_tab_goes_by_its_focused_pane_before_and_after_its_agent() {
    let (mut ws, _rx) = fixture();
    shell(&mut ws, RIGHT);
    report(&mut ws, 1, LEFT, process_as(7, "vim", "/home/me/app"));
    report(&mut ws, 1, LEFT, title("notes - VIM"));
    focus(&mut ws, RIGHT);
    assert_eq!(tab(&ws).folder.as_deref(), Some("~/notes"));
    focus(&mut ws, LEFT);
    assert_eq!(tab(&ws).name, "notes - VIM");

    agent(&mut ws, LEFT, 7, "Fix the parser", "app");
    focus(&mut ws, RIGHT);
    assert_eq!(identity(&ws), is("Fix the parser", "app"));
    // The agent ended: its facts stay behind, but its process left the foreground.
    report(&mut ws, 1, LEFT, process_as(8, "zsh", "/home/me/app"));
    let t = tab(&ws);
    assert_eq!(t.facts.repo, None);
    assert_eq!(t.folder.as_deref(), Some("~/notes"));
    assert_eq!(t.program.name.as_deref(), Some("zsh"));
}

#[test]
fn between_two_agents_the_focused_one_names_the_tab() {
    let (mut ws, _rx) = fixture();
    agent(&mut ws, LEFT, 7, "Fix the parser", "app");
    agent(&mut ws, RIGHT, 7, "Write the guide", "docs");
    focus(&mut ws, LEFT);
    assert_eq!(identity(&ws), is("Fix the parser", "app"));
    focus(&mut ws, RIGHT);
    assert_eq!(identity(&ws), is("Write the guide", "docs"));
}

/// Answer Stack shows one pane of a tab, so its card, and the strip that leads to it, name the
/// agent in that pane. A name that someone gave the tab stays.
#[test]
fn answer_stack_names_the_agent_whose_pane_it_shows() {
    let (mut ws, _rx) = fixture();
    agent(&mut ws, LEFT, 7, "Fix the parser", "app");
    agent(&mut ws, RIGHT, 7, "Write the guide", "docs");
    focus(&mut ws, LEFT);
    let asks = || status(ProgramState::Blocked, Some(BlockedKind::Question));
    report(&mut ws, 1, RIGHT, asks());
    report(&mut ws, 0, "third-0-0", asks());
    assert_eq!(tab(&ws).name, "Fix the parser");
    let mut rt = runtime_at(ws, (1440., 1040.));
    rt.update(|s, tx| s.open_answer_stack(tx));
    let other = "third-label";
    let cards = |rt: &mut Runtime<Workspace>| {
        let mut cards = [0, 1].map(|_| {
            rt.update(|s, tx| s.answer_stack_step(1, tx));
            rt.frame(1. / 60.);
            let shown = rt.elements();
            ["answer-stack-card", "overlay-peek-1"].map(|key| {
                let mut card = shown.iter().filter(|e| e.key.as_deref() == Some(key));
                card.next().unwrap().label.clone().unwrap()
            })
        });
        cards.sort_by_key(|[card, _]| card != other);
        cards
    };
    let expected = |name: &str| {
        [
            [other.to_owned(), format!("Jump to {name}")],
            [name.to_owned(), format!("Jump to {other}")],
        ]
    };
    assert_eq!(cards(&mut rt), expected("Write the guide"));
    rt.update(|s, _| {
        let view = s.hosts[1].model.views.get_mut("other").unwrap();
        view.windows[0].label = Some("Docs day".into());
    });
    assert_eq!(cards(&mut rt), expected("Docs day"));
}

/// The card of a question that "Write the guide" asks, in the right one of two agents' panes.
fn asked(
    position: TabPosition,
    activity: bool,
    front: &str,
    label: Option<&str>,
) -> Runtime<Workspace> {
    let (mut ws, _rx) = fixture();
    agent(&mut ws, LEFT, 7, "Fix the parser", "app");
    agent(&mut ws, RIGHT, 7, "Write the guide", "docs");
    focus(&mut ws, front);
    let question = BlockEvent::StatusChanged {
        id: "mark".into(),
        record: StatusRecord {
            state: ProgramState::Blocked,
            kind: Some(BlockedKind::Question),
            msg: Some("Which chapter first?".into()),
            stamp: Some("1".into()),
            live: true,
            ..Default::default()
        },
    };
    report(&mut ws, 1, RIGHT, question);
    let host = &mut ws.hosts[1].model;
    host.activity_reading = false;
    host.views.get_mut("other").unwrap().windows[0].label = label.map(str::to_owned);
    ws.settings.set_tab_position(position);
    ws.settings.interface.sidebar_activity = activity;
    ws.sidebar.set_open(true);
    let mut rt = polled_runtime_at(ws, (1440., 1040.));
    rt.update(|s, tx| {
        let host = s.hosts[1].id;
        s.open_question_in(host, RIGHT, tx);
    });
    for _ in 0..9 {
        rt.frame(1. / 60.);
    }
    assert!(has(&rt, "question-tip"), "no row stands beside the card");
    rt
}

/// Who asks, as the question card says it.
fn asker(rt: &Runtime<Workspace>) -> String {
    element_text(rt, "question-from").concat()
}

/// The question card leaves the name to the row beside it, unless that names the other agent.
#[test]
fn the_question_card_names_the_agent_that_asks_unless_its_row_does() {
    let (sessions, by_state) = (TabPosition::Top, TabPosition::ByState);
    assert_eq!(
        asker(&asked(sessions, false, RIGHT, None)),
        "Write the guide"
    );
    // The tab's row goes by the agent in front.
    assert_eq!(
        asker(&asked(by_state, false, LEFT, None)),
        "Write the guide"
    );
    assert_eq!(asker(&asked(by_state, false, RIGHT, None)), "");
    assert_eq!(asker(&asked(by_state, false, LEFT, Some("Docs day"))), "");
    // Activity has a row for each pane.
    assert_eq!(asker(&asked(by_state, true, LEFT, None)), "");
}

#[test]
fn a_reply_keeps_the_name_of_the_agent_whose_pane_closed() {
    let mut rt = asked(TabPosition::ByState, false, LEFT, None);
    press(&mut rt, Key::Text("a".into()));
    rt.update(|s, tx| {
        let model = &mut s.hosts[1].model;
        let tab = &mut model.views.get_mut("other").unwrap().windows[0];
        for layer in &mut tab.layers {
            layer
                .blocks
                .retain(|b| b.block_id.as_deref() != Some(RIGHT));
        }
        model.activity.remove(RIGHT);
        for host in 0..2 {
            *s.hosts[host].connection.model.lock().unwrap() = s.hosts[host].model.clone();
            s.sync(host, tx);
        }
    });
    // Without a reply the card would leave now.
    std::thread::sleep(Duration::from_millis(300));
    for _ in 0..9 {
        rt.frame(1. / 60.);
    }
    assert!(has(&rt, "question-status"), "the card says what happened");
    assert!(!has(&rt, "question-tip"), "the row no longer asks");
    assert_eq!(asker(&rt), "Write the guide");
}

#[test]
fn a_helper_beside_its_agent_never_names_the_tab() {
    for (its, helper) in [(LEFT, RIGHT), (RIGHT, LEFT)] {
        let (mut ws, _rx) = fixture();
        agent(&mut ws, helper, 7, "Review the parser", "app");
        report(&mut ws, 1, helper, fact("opener", its, 7));
        agent(&mut ws, its, 7, "Fix the parser", "app");
        for front in [its, helper] {
            focus(&mut ws, front);
            assert_eq!(identity(&ws), is("Fix the parser", "app"), "{front}");
        }
    }
}

#[test]
fn a_child_tab_stays_with_its_parent_while_a_shell_beside_it_has_the_focus() {
    let (mut ws, _rx) = fixture();
    agent(&mut ws, LEFT, 7, "Fix the parser", "app");
    report(&mut ws, 1, LEFT, fact("opener", "s-0-0", 7));
    shell(&mut ws, RIGHT);
    for front in [LEFT, RIGHT] {
        focus(&mut ws, front);
        assert_eq!(tab(&ws).facts.opener.as_deref(), Some("s-0-0"), "{front}");
    }
}
