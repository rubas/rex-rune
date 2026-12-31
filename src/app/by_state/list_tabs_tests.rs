//! The tabs of a window too short for the list's headings, over the morning with many agents.
use super::watching::busy_morning;
use super::*;
use crate::app::list_tabs::TALL;
use crate::app::tests::pane_verb_tests::{Camera, rect, studio};
use rex_rune::settings::interface::ToolbarBehavior;

const LAPTOP: (f32, f32) = (1488., 932.);

/// Two pinned tabs, one that asks and one whose result was read, over the busy morning.
fn morning() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx) = busy_morning();
    ws.settings.needs_you_folded = true;
    ws.settings.ready_folded = true;
    ws.settings.sidebar_width = 360.;
    ws.sidebar.set_width(360.);
    ws.terminal_list.tab = ListTab::default();
    for i in [10, 5] {
        let target = ws.tab_target(0, "busy", &busy(i)).unwrap();
        ws.toggle_pin_in_rail(&target);
    }
    (ws, rx)
}

fn busy(i: usize) -> String {
    format!("window:busy-{i}")
}

fn at(ws: Workspace, size: (f32, f32)) -> Runtime<Workspace> {
    let mut rt = runtime_at(ws, size);
    settle(&mut rt);
    rt
}

/// The rows drawn, from the top.
fn drawn(rt: &Runtime<Workspace>) -> Vec<usize> {
    let mut rows: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let i = e.key?.strip_prefix("terminal:0:busy:window:busy-")?.parse();
            Some((e.rect[1], i.ok()?))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, i)| i).collect()
}

fn listed(rows: Vec<Row>) -> Vec<usize> {
    let of = |r: &Row| r.window.strip_prefix("window:busy-")?.parse().ok();
    rows.iter().filter_map(of).collect()
}

fn names(rt: &Runtime<Workspace>) -> Vec<String> {
    ListTab::EACH
        .map(|tab| {
            let mut all = rt.elements().into_iter();
            let tab = all.find(|e| !e.exiting && e.key.as_deref() == Some(tab.key()));
            tab.and_then(|e| e.label).unwrap()
        })
        .into()
}

fn open(rt: &mut Runtime<Workspace>, tab: ListTab) {
    click(rt, tab.key());
    settle(rt);
}

fn resize(rt: &mut Runtime<Workspace>, height: f32) {
    rt.update(|s, _| s.window_resized([1488., height], false, false));
    settle(rt);
}

#[test]
fn a_tall_window_keeps_its_headings_and_a_short_one_has_tabs() {
    let (ws, _rx) = morning();
    let mut rt = at(ws, (1488., TALL));
    assert_eq!(rt.state.list_tab(), None);
    assert!(!has(&rt, "terminal-tabs"));
    let headings = ["pinned", "needs-you", "ready", "running"]
        .map(|section| format!("terminal-section-header:{section}"));
    assert!(headings.iter().all(|key| has(&rt, key)));
    let every = drawn(&rt);
    let top = rect(&rt, "sidebar-body")[1] - rect(&rt, "sidebar")[1];
    assert_eq!(top, 10., "nothing stands above the list");

    // It follows the height of the window, and All lists what the tall window does.
    resize(&mut rt, TALL - 1.);
    assert!(has(&rt, "terminal-tabs"));
    assert!(!headings.iter().any(|key| has(&rt, key)));
    open(&mut rt, ListTab::All);
    assert!(headings.iter().all(|key| has(&rt, key)));
    assert_eq!(drawn(&rt), every);
    resize(&mut rt, TALL);
    assert!(!has(&rt, "terminal-tabs"));
    assert_eq!(drawn(&rt), every);

    // A zoomed window has less room for the same list.
    rt.update(|s, _| s.settings.ui_scale = 1.5);
    settle(&mut rt);
    assert!(has(&rt, "terminal-tabs"));
}

#[test]
fn each_tab_lists_its_own_and_needs_you_has_the_pinned_ones_too() {
    let (ws, _rx) = morning();
    let mut rt = at(ws, LAPTOP);
    // The oldest question first, among them the pinned one, and a task's own tabs stay folded.
    assert_eq!(drawn(&rt), [2, 7, 5, 0, 6, 1]);
    assert_eq!(names(&rt), ["Needs you 6", "Pinned 2", "Ready 9", "All 22"]);
    open(&mut rt, ListTab::Pinned);
    assert_eq!(drawn(&rt), [5, 10], "what needs him first");
    open(&mut rt, ListTab::Ready);
    let read = [11, 12, 13, 14, 15, 16, 17];
    assert_eq!(drawn(&rt), [&[8, 9], &read[..]].concat(), "new ones first");
    assert!(!has(&rt, "terminal-section-header:ready"));

    // One tab is selected, also for a screen reader.
    let tree = rt.accessibility_tree();
    let names = names(&rt);
    let tabs: Vec<_> = (tree.nodes.iter())
        .map(|(_, n)| n)
        .filter(|n| {
            n.label()
                .is_some_and(|l| names.iter().any(|name| name == l))
        })
        .map(|n| n.is_selected() == Some(true))
        .collect();
    assert_eq!(tabs, [false, false, true, false]);
}

#[test]
fn the_number_keys_and_a_close_go_by_the_rows_of_the_tab() {
    let (ws, _rx) = morning();
    let mut rt = at(ws, LAPTOP);
    for tab in ListTab::EACH {
        rt.update(move |s, tx| s.show_list_tab(tab, tx));
        let s = &rt.state;
        let shown = listed(s.numbered_rows(Instant::now()));
        settle(&mut rt);
        assert_eq!(drawn(&rt)[..shown.len()], shown, "{tab:?}");
    }
    rt.update(|s, tx| s.show_list_tab(ListTab::NeedsYou, tx));
    let row = |s: &Workspace, i: usize| Row {
        host: s.hosts[0].id,
        session: "busy".into(),
        window: busy(i),
    };
    let after = |s: &Workspace, i: usize| listed(s.row_after(&row(s, i)).into_iter().collect());
    let s = &rt.state;
    assert_eq!(after(s, 5), [0], "the row below");
    assert_eq!(after(s, 1), [6], "the last one goes up");
    assert_eq!(after(s, 18), [2], "a running one isn't listed here");

    // The only one of a tab passes the screen on to the rest of the list.
    rt.update(|s, tx| {
        s.show_list_tab(ListTab::Pinned, tx);
        s.settings.pinned_tabs.truncate(1);
    });
    let s = &rt.state;
    assert_eq!(listed(s.shown_rows(Instant::now())), [10]);
    assert_eq!(after(s, 10), [2]);
}

#[test]
fn closing_a_task_that_the_tab_leaves_out_goes_to_the_one_it_shows() {
    let (mut ws, _rx) = morning();
    let mut tx = rune::Tx::default();
    ws.show_list_tab(ListTab::Ready, &mut tx);
    close_window(&mut ws.hosts[0].model, "busy", &busy(9));
    ws.aim_screen(Some(Row {
        host: ws.hosts[0].id,
        session: "busy".into(),
        window: busy(5),
    }));
    let model = &mut ws.hosts[0].model;
    close_window(model, "busy", &busy(5));
    model.views.get_mut("busy").unwrap().active_window_id = None;
    ws.follow_screen(&mut tx);
    let visit = &ws.navigation.pending.as_ref().unwrap().visit;
    assert_eq!(visit.window, Some(busy(8)), "not the other pin");
}

#[test]
fn closing_the_only_task_of_a_tab_goes_to_its_neighbour_in_the_whole_list() {
    let (mut ws, _rx) = morning();
    let mut tx = rune::Tx::default();
    ws.show_list_tab(ListTab::Ready, &mut tx);
    let model = &mut ws.hosts[0].model;
    for i in [9, 11, 12, 13, 14, 15, 16, 17] {
        close_window(model, "busy", &busy(i));
    }
    model.views.get_mut("busy").unwrap().active_window_id = None;
    let row = Row {
        host: ws.hosts[0].id,
        session: "busy".into(),
        window: busy(8),
    };
    assert_eq!(listed(ws.shown_rows(Instant::now())), [8]);
    ws.aim_screen(Some(row));
    let model = &mut ws.hosts[0].model;
    close_window(model, "busy", &busy(8));
    model.views.get_mut("busy").unwrap().active_window_id = None;
    ws.follow_screen(&mut tx);
    let visit = &ws.navigation.pending.as_ref().unwrap().visit;
    assert_eq!(
        visit.window,
        Some(busy(1)),
        "the last that waits, not the first pin"
    );
}

#[test]
fn a_task_under_the_pointer_stays_in_its_tab_while_it_starts_to_work() {
    let (ws, _rx) = morning();
    let mut rt = at(ws, LAPTOP);
    let before = drawn(&rt);
    let [x, y, w, h] = rect(&rt, "terminal:0:busy:window:busy-5");
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.frame(1. / 60.);
    rt.update(|s, _| {
        let records = s.hosts[0].model.activity.get_mut("busy-5-0").unwrap();
        records.remove("rubas.mark");
        records.get_mut("").unwrap().state = ProgramState::Working;
        s.track_activity(0);
    });
    rt.frame(1. / 60.);
    assert_eq!(drawn(&rt), before);
    // Find a terminal still knows it as pinned.
    let pinned = rt.state.sidebar_sections(Instant::now()).remove(0);
    assert!(pinned.0 == Group::Pinned && pinned.1.len() == 2);
    rt.pointer_move(900., 500.);
    settle(&mut rt);
    assert_eq!(drawn(&rt), [2, 7, 0, 6, 1]);
}

#[test]
fn an_empty_tab_says_so_once_every_machine_has_told_its_tabs() {
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    ws.terminal_list.tab = ListTab::default();
    for host in &mut ws.hosts {
        host.model.views.clear();
    }
    ws.hosts[1].model.activity_reading = true;
    let mut rt = at(ws, LAPTOP);
    assert!(!has(&rt, "terminal-tab-empty"));
    rt.update(|s, _| s.hosts[1].model.activity_reading = false);
    for tab in [ListTab::Pinned, ListTab::Ready, ListTab::NeedsYou] {
        open(&mut rt, tab);
        assert!(has(&rt, "terminal-tab-empty"), "{tab:?}");
    }
    open(&mut rt, ListTab::All);
    assert!(!has(&rt, "terminal-tab-empty"));
}

#[test]
fn a_pin_of_a_machine_that_is_offline_can_go_from_its_tab() {
    let (mut ws, _rx) = morning();
    let model = &mut ws.hosts[0].model;
    model.connected = false;
    model.views.clear();
    model.sessions.clear();
    let mut rt = at(ws, LAPTOP);
    assert!(!has(&rt, "unpin-missing:0"), "nothing there waits");
    assert_eq!(names(&rt)[1], "Pinned 2");
    open(&mut rt, ListTab::Pinned);
    click(&mut rt, "unpin-missing:0");
    settle(&mut rt);
    assert_eq!(names(&rt)[1], "Pinned 1");
}

#[test]
fn the_tabs_fit_in_every_sidebar() {
    for width in [200., 236., 280., 360.] {
        let (mut ws, _rx) = morning();
        ws.sidebar.set_width(width);
        let rt = at(ws, LAPTOP);
        let mut end = 5.;
        for tab in ListTab::EACH {
            let [x, _, w, _] = rect(&rt, tab.key());
            assert!(x >= end - 0.1, "{width}: {tab:?} starts at {x}, over {end}");
            let mut all = rt.elements().into_iter();
            let texts = all
                .by_ref()
                .filter(|e| e.path.contains(tab.key()) && e.text.is_some());
            for text in texts {
                let [tx, _, tw, _] = text.rect;
                assert!(
                    tx >= x - 0.1 && tx + tw <= x + w + 0.1,
                    "{width}: {:?} is cut",
                    text.text
                );
            }
            end = x + w;
        }
        assert!(end <= width - 5. + 0.1, "{width}: the tabs end at {end}");
    }
}

/// The laptop and a tall window. Run individually with REX_TEST_SNAP_DIR.
#[test]
fn list_tabs_draw() {
    let Some(mut camera) = Camera::new() else {
        return;
    };
    let draw = |size: (f32, f32), width: f32| {
        let (mut ws, rx) = morning();
        ws.settings.interface.toolbar = ToolbarBehavior::OnHover;
        // Most of the agents ask something, as they do before he starts to answer.
        for i in 11..18 {
            let records = ws.hosts[0].model.activity.get_mut(&format!("busy-{i}-0"));
            let mut asked = records.as_ref().unwrap()[""].clone();
            asked.state = ProgramState::Blocked;
            asked.msg = Some("Which one do you want?".into());
            asked.kind = Some(BlockedKind::Question);
            records.unwrap().insert("rubas.mark".into(), asked);
        }
        ws.track_activity(0);
        ws.viewport = [size.0, size.1];
        ws.sidebar.set_width(width);
        let mut rt = studio(ws, size, Env::new(true, 2.), true);
        settle(&mut rt);
        (rt, rx)
    };
    let (mut rt, _rx) = draw(LAPTOP, 360.);
    camera.snap(&mut rt, "laptop");
    for (tab, name) in [
        (ListTab::Pinned, "laptop-pinned"),
        (ListTab::Ready, "laptop-ready"),
        (ListTab::All, "laptop-all"),
    ] {
        open(&mut rt, tab);
        rt.pointer_move(900., 500.);
        settle(&mut rt);
        camera.snap(&mut rt, name);
    }
    let (mut rt, _rx) = draw((2560., 1440.), 360.);
    camera.snap(&mut rt, "tall");
    for width in [200., 236., 300.] {
        let (mut rt, _rx) = draw((900., 700.), width);
        camera.snap(&mut rt, &format!("narrow-{width}"));
    }
    let (mut rt, _rx) = draw(LAPTOP, 360.);
    rt.update(|s, _| {
        s.settings.pinned_tabs.clear();
        s.terminal_list.tab = ListTab::Pinned;
        s.relist();
    });
    settle(&mut rt);
    camera.snap(&mut rt, "laptop-empty");
}
