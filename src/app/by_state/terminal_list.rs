//! By state. Compact tasks keep their title and project. A subthread belongs to its parent.
use super::{
    activity_list::{Presentation, elapsed},
    list_tabs::ListTab,
    matching,
    navigation::Visit,
    notify::NoteTarget,
    overlay::look,
    panel::{Entry, Intent, PanelKind},
    project_icons, projects,
    sidebar::Ends,
    still::Still,
    tabs::{TabAction, target_ring},
    terminal_rows::{self, Helpers, arrange},
    terminals::{Listed, Section, State, Terminal},
    theme::*,
    widgets::glyph,
    workspace::{HostId, Workspace},
};
use rex_rune::connection::activity::TerminalProgress;
use rune::{Cursor, El, PointerButton, TextStyle, Tx, col, el, row, text};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

pub const SECTION_GAP: f32 = 6.;
pub const ROW: f32 = 27.;
const PAD: f32 = 5.;
const TITLE: f32 = 20.;
const DETAIL: f32 = 2. * 15.;
/// A row in an open section, with its title and two lines of context.
pub const OPEN_ROW: f32 = 2. * PAD + TITLE + DETAIL;
pub(super) const EDGE: f32 = 12.;
pub(super) const RADIUS: f32 = 6.;
const JUMPS: usize = 9;
/// Find a terminal starts with this many of the terminals last on screen. The numbers after
/// them go to the first rows of the sections.
const RECENT: usize = 5;
const RECENT_GROUP: &str = "Recent";
const MARK: f32 = 18.;
const MARK_GAP: f32 = 5.;
const TITLE_INSET: f32 = MARK + MARK_GAP;
const HELPER_INSET: f32 = TITLE_INSET + 20.;
/// What a child's question adds to its row. The line tucks up to the name as in the other rows.
const ASKED: f32 = 16.;
const TUCK: f32 = 4.;
pub(super) const INSET: f32 = 5.;

/// What the window keeps for the list.
pub struct List {
    /// The session last in front on each host that isn't its background session, by endpoint:
    /// where Move back takes a background tab.
    pub last_sessions: HashMap<String, String>,
    /// When the next terminal that stopped running leaves the list's Running section.
    pub running_hold_ends: Option<Instant>,
    /// The tab that the list shows in a short window.
    pub tab: ListTab,
    /// Both sidebars share the person's choice to show or fold Snoozed.
    pub snoozed_open: bool,
    /// The person's terminal while the sidebar lists terminals by state.
    pub screen_terminal: Option<ScreenTerminal>,
    /// The rows stay where they are while the person aims at one.
    pub still: Option<Still>,
    /// The terminal on screen, when coming to the front is what marked its result as read. It
    /// keeps its section until another terminal is on screen.
    pub read_here: Option<Row>,
    /// The shortcut modifier temporarily replaces machine icons with jump keys.
    pub show_terminal_keys: bool,
    /// The row under the pointer can swap its machine icon for a tab action.
    pub hovered_terminal: Option<(HostId, String)>,
    /// The agents whose helpers the person listed under them in the list by state.
    pub helpers_open: HashSet<(HostId, String)>,
    /// Tabs this client moved to another session, with the session they left, until another
    /// session's layout lists them: the source's layout arrives before the destination's, and a
    /// mark must not take that gap for a close.
    pub moving_tabs: HashMap<(HostId, String), String>,
}

impl Default for List {
    fn default() -> Self {
        Self {
            last_sessions: HashMap::new(),
            running_hold_ends: None,
            tab: ListTab::default(),
            snoozed_open: true,
            screen_terminal: None,
            still: None,
            read_here: None,
            show_terminal_keys: false,
            hovered_terminal: None,
            helpers_open: HashSet::new(),
            moving_tabs: HashMap::new(),
        }
    }
}

/// Title, detail, button and its action over an empty canvas.
///
/// The list by state never shows a session, so neither does this: with terminals on some
/// machine it asks for one, and with none it offers one here. An empty session stays on its
/// host as it is.
pub(super) fn nothing_selected(s: &Workspace) -> (&'static str, String, &'static str, Intent) {
    let none = s.terminals_by_state(Instant::now()).is_empty();
    if s.hosts.iter().any(|h| projects::available(&h.model)) {
        let (title, detail) = if none {
            ("No open agents", "Choose a project to start a task.")
        } else {
            (
                "Choose an agent",
                "Select an agent in the sidebar or open a project.",
            )
        };
        let open = Intent::ClientAction(projects::ACTION, Value::Null);
        return (title, detail.to_owned(), "Open project", open);
    }
    let (title, detail) = if none {
        (
            "No terminals open",
            format!("Start one on {}.", s.settings.hosts[s.active].label),
        )
    } else {
        (
            "Choose a terminal",
            match s.shortcut_detail("session.switch", &Value::Null) {
                keys if keys.is_empty() => "Select a terminal in the sidebar.".into(),
                keys => format!("Select a terminal in the sidebar or press {keys}."),
            },
        )
    };
    (title, detail, "New terminal", Intent::NewSession)
}

/// The heading of a section of Activity.
pub(super) fn header(label: &'static str, count: Option<usize>) -> El {
    row()
        .h(28.)
        .pt(1.)
        .px(10.)
        .gap(8.)
        .center_y()
        .child(
            text(label)
                .font(label_caps())
                .text_case(rune::TextCase::Uppercase)
                .color(rgb(muted_on_rail()))
                .truncate()
                .grow(1.)
                .shrink(),
        )
        .children(count.map(|n| {
            text(n.to_string())
                .font(medium(10.5))
                .color(rgb(muted_on_rail()))
        }))
}

/// A row's height follows from its place in the list, never from what its program writes, so
/// that no other row moves under the pointer when that text comes, wraps or goes. A folded
/// section shows titles only, except the wake time in Snoozed.
fn row_height(section: Group, open: bool) -> f32 {
    if open || section == Group::Activity(Section::Snoozed) {
        OPEN_ROW
    } else {
        OPEN_ROW - DETAIL
    }
}

struct TaskLayout<'a> {
    topic: Option<&'a str>,
    height: f32,
    delegate: bool,
    /// A child that waits for the person, with its question under its name.
    asks: bool,
    /// Its group doesn't tell its state, so the row says itself that it needs the person.
    mixed: bool,
    /// Pinned, and nothing in it goes on ([`Workspace::stopped`]).
    stopped: bool,
    now: Instant,
    selected: bool,
}

impl<'a> TaskLayout<'a> {
    fn new(
        t: &'a Terminal,
        open: bool,
        delegate: bool,
        section: Group,
        stopped: bool,
        now: Instant,
        selected: bool,
    ) -> Self {
        let asks = delegate && t.waiting();
        let topic = if asks {
            // The word holds the line until the question comes.
            let word = t.word.as_ref().map(|(word, _)| word.as_ref());
            t.description().or(word)
        } else if !open || delegate || t.wake.is_some() {
            None
        } else {
            t.description().or_else(|| {
                [t.facts.repo.as_deref(), t.folder.as_deref()]
                    .into_iter()
                    .flatten()
                    .map(str::trim)
                    .find(|v| !v.is_empty() && *v != t.name)
            })
        };
        Self {
            topic,
            height: if delegate {
                ROW + if asks { ASKED } else { 0. }
            } else {
                row_height(section, open)
            },
            delegate,
            asks,
            mixed: section != Group::Activity(t.section),
            stopped,
            now,
            selected,
        }
    }
}

fn mark(s: &Workspace, host: usize, t: &Terminal, id: &str) -> El {
    let folder = t.folder.as_deref();
    let fallback;
    let key = if let Some(repo) = t.facts.repo.as_deref() {
        repo
    } else if folder == Some("~/Work")
        && let Some((group, _)) = t.name.split_once(": ")
        && !group.trim().is_empty()
        && !group.contains(['/', '\\'])
        && project_icons::override_for(s, "work").is_none()
    {
        // Tasks launched without a project share ~/Work. Keep the colon so a
        // group and a repository of the same name can have different artwork.
        &t.name[..=group.len()]
    } else {
        fallback = project_icons::project_key(folder, &s.session_label(host, &t.session), &t.name);
        &fallback
    };
    project_icons::editable_mark(s, key, MARK).key(format!("terminal-project:{id}"))
}

pub fn modifiers(s: &mut Workspace, mods: rune::Mods, tx: &mut Tx) {
    let command = rex_rune::keymap::command_key();
    let held = super::platform::keys::modifiers_on(mods, command);
    let only_primary = held
        == rex_rune::keymap::Modifiers {
            ctrl: !command,
            logo: command,
            ..Default::default()
        };
    let stepped = !held.ctrl && s.finish_control_tab(tx);
    if !stepped && (s.terminal_list.show_terminal_keys == only_primary || !s.lists_by_state()) {
        tx.live_only();
    }
    s.terminal_list.show_terminal_keys = only_primary;
    if only_primary {
        // A digit goes to the row that shows it.
        s.hold_rows(Instant::now(), tx);
    }
}

fn jump_hint(s: &Workspace, n: usize) -> Option<String> {
    let chords = s.shortcut_chords(
        super::actions::GOTO_TERMINAL,
        &serde_json::json!({"index":n}),
    );
    let [chord] = chords.as_slice() else {
        return None;
    };
    let [modifier, key] = chord.as_slice() else {
        return None;
    };
    if modifier != super::platform::keys::primary_name() {
        return None;
    }
    let symbol = if rex_rune::keymap::command_key() {
        "⌘"
    } else {
        "⌃"
    };
    Some(format!("{symbol}{key}"))
}

/// Pinning changes placement only. It cannot change a terminal's activity.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Pinned,
    Activity(Section),
}

impl Group {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Pinned => "Pinned",
            Self::Activity(section) => section.label(),
        }
    }
}

pub fn key(section: Group) -> &'static str {
    match section {
        Group::Pinned => "pinned",
        Group::Activity(Section::NeedsYou) => "needs-you",
        Group::Activity(Section::Ready) => "ready",
        Group::Activity(Section::Running) => "running",
        Group::Activity(Section::Tools) => "tools",
        Group::Activity(Section::Watching) => "watching",
        Group::Activity(Section::Idle) => "idle",
        Group::Activity(Section::Snoozed) => "snoozed",
    }
}

struct Arranged {
    pub section: Group,
    pub rows: Vec<Listed>,
    pub entries: Vec<terminal_rows::Entry>,
    /// How many tabs a section at the foot holds while it is folded to one line.
    pub count: Option<usize>,
    /// Its height with every task in sight.
    pub unfolded: f32,
}

pub struct Drawn {
    pub section: Group,
    pub el: El,
    pub height: f32,
    pub current: Option<(String, String)>,
}

fn missing_pins(s: &Workspace) -> Vec<El> {
    // The tab's own row has this height when its machine is back.
    let height = row_height(Group::Pinned, s.settings.pinned_expanded);
    // Allow manual unpinning even when the server is offline or still loading.
    s.settings
        .pinned_tabs
        .iter()
        .enumerate()
        .filter_map(|(i, pin)| {
            let (title, status, _) = s.pin_presentation(pin);
            let status = status?;
            let pin = pin.clone();
            Some(
                row()
                    .h(height)
                    .px(EDGE)
                    .pb(height - 2. * PAD - TITLE)
                    .center_y()
                    .gap(7.)
                    .help(format!("{title} · {status}"))
                    .child(el().size(MARK, MARK).center().child(glyph(
                        &PROJECT_PIN,
                        16.,
                        rgb(list_inks().muted),
                    )))
                    .child(
                        text(if pin.label.is_empty() {
                            "Pinned tab".to_owned()
                        } else {
                            pin.label.clone()
                        })
                        .font(ui(12.))
                        .color(rgb(list_inks().muted))
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                    )
                    .child(
                        el().key(format!("unpin-missing:{i}"))
                            .h(ROW)
                            .center()
                            .role("button")
                            .label(format!("Unpin {title} · {status}"))
                            .preserve_focus_on_press(true)
                            .cursor(Cursor::Pointer)
                            .on_press(move |s: &mut Workspace| s.unpin_in_rail(&pin))
                            .child(
                                text("Unpin")
                                    .font(medium(12.))
                                    .color(rgb(list_inks().label)),
                            ),
                    ),
            )
        })
        .collect()
}

pub fn list(s: &Workspace, now: Instant, cx: &rune::Cx<Workspace>) -> Vec<Drawn> {
    let mut listed = s.shown_sections(now);
    let only = s.list_tab().and_then(ListTab::group);
    let mut missing = if only.is_none_or(|group| group == Group::Pinned) {
        missing_pins(s)
    } else {
        Vec::new()
    };
    if !missing.is_empty() && listed.first().is_none_or(|(g, _)| *g != Group::Pinned) {
        listed.insert(0, (Group::Pinned, Vec::new()));
    }
    // Look up the opener before filtering. A selected child stays visible
    // even when the section containing its parent is folded.
    let mut parents = HashMap::new();
    let all = || listed.iter().flat_map(|(_, rows)| rows);
    if all().any(|l| l.terminal.facts.opener.is_some()) {
        for l in all() {
            for block in &l.terminal.blocks {
                parents.insert((l.host, block.clone()), l.terminal.name.clone());
            }
        }
    }
    let mut numbers = 1..=JUMPS;
    let arranged = s.arrange(listed, now);
    // The sections that stay put need their height.
    let section_key = |section| format!("terminal-section:{}", key(section));
    let heights: Vec<_> = (arranged.iter())
        .map(|a| {
            let height = cx.layout_with(&section_key(a.section), |[_, _, _, h]| h);
            (a.section, height.unwrap_or_default())
        })
        .collect();
    let room = cx.layout_size("sidebar-body").map_or(0., |[_, h]| h);
    arranged
        .into_iter()
        .enumerate()
        .map(|(i, a)| {
            let open = unfolded(s, a.section);
            let stays = at_foot(a.section) && {
                let mut then = heights.clone();
                then[i].1 = if open { ROW } else { a.unfolded };
                Ends::of(&then, room).foot_from <= i
            };
            let mut body = col().key(section_key(a.section)).instant_changes();
            // The tab says it.
            if only.is_none() {
                body = body.child(group_header(a.section, open, a.count, stays));
            }
            let mut current = None;
            for (i, entry) in a.entries.iter().enumerate() {
                let listed = &a.rows[entry.index];
                let t = &listed.terminal;
                let selected = s.lights(listed.host, &t.session, &t.window);
                let stopped = a.section == Group::Pinned && !entry.delegate && s.stopped(listed);
                let layout =
                    TaskLayout::new(t, open, entry.delegate, a.section, stopped, now, selected);
                if selected {
                    current = Some((row_key(listed), t.name.clone()));
                }
                let parent = listed
                    .terminal
                    .facts
                    .opener
                    .as_ref()
                    .and_then(|id| parents.get(&(listed.host, id.clone())));
                body = body.child(terminal_row(
                    s,
                    listed,
                    layout,
                    entry.helpers,
                    parent.map(String::as_str),
                    if open || compactable(a.section) {
                        numbers.next()
                    } else {
                        None
                    },
                    a.entries.get(i + 1).is_some_and(|next| next.delegate),
                ));
            }
            if a.section == Group::Pinned {
                for row in missing.drain(..) {
                    body = body.child(row);
                }
            }
            Drawn {
                section: a.section,
                el: body,
                height: heights[i].1,
                current,
            }
        })
        .collect()
}

/// What needs nobody stands together at the foot.
pub fn at_foot(section: Group) -> bool {
    matches!(
        section,
        Group::Activity(Section::Running | Section::Watching | Section::Idle | Section::Snoozed)
    )
}

fn compactable(section: Group) -> bool {
    matches!(
        section,
        Group::Pinned | Group::Activity(Section::NeedsYou | Section::Ready)
    )
}

fn unfolded(s: &Workspace, section: Group) -> bool {
    let set = &s.settings;
    match section {
        Group::Pinned => set.pinned_expanded,
        Group::Activity(Section::NeedsYou) => !set.needs_you_folded,
        Group::Activity(Section::Ready) => !set.ready_folded,
        Group::Activity(Section::Running) => set.running_open,
        Group::Activity(Section::Tools) => !set.tools_folded,
        Group::Activity(Section::Watching) => set.watching_open,
        Group::Activity(Section::Idle) => set.idle_open,
        Group::Activity(Section::Snoozed) => s.terminal_list.snoozed_open,
    }
}

/// `stays` says that it stays put at the foot by itself once pressed. Holding it there too would
/// scroll the other sections.
fn group_header(section: Group, open: bool, count: Option<usize>, stays: bool) -> El {
    let l = list_inks();
    let rest = match section {
        Group::Activity(Section::NeedsYou) => l.amber,
        Group::Pinned | Group::Activity(Section::Ready) => l.sec,
        Group::Activity(
            Section::Running
            | Section::Tools
            | Section::Watching
            | Section::Idle
            | Section::Snoozed,
        ) => l.muted,
    };
    let id = format!("terminal-section-header:{}", key(section));
    let label = section.label();
    let action = match (compactable(section), open) {
        (true, true) => "Hide descriptions in",
        (true, false) => "Show descriptions in",
        (false, true) => "Fold",
        (false, false) => "Show",
    };
    row()
        .key(id.clone())
        .role("button")
        .label(format!("{action} {label}"))
        .h(ROW)
        .px(EDGE)
        .gap(10.)
        .center_y()
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            let flag = match section {
                Group::Pinned => &mut s.settings.pinned_expanded,
                Group::Activity(Section::NeedsYou) => &mut s.settings.needs_you_folded,
                Group::Activity(Section::Ready) => &mut s.settings.ready_folded,
                Group::Activity(Section::Running) => &mut s.settings.running_open,
                Group::Activity(Section::Tools) => &mut s.settings.tools_folded,
                Group::Activity(Section::Watching) => &mut s.settings.watching_open,
                Group::Activity(Section::Idle) => &mut s.settings.idle_open,
                Group::Activity(Section::Snoozed) => &mut s.terminal_list.snoozed_open,
            };
            *flag = !*flag;
            if section != Group::Activity(Section::Snoozed) {
                s.save();
            }
            s.relist();
            tx.blur();
            if !stays {
                tx.keep_on_screen(id.clone());
            }
        })
        .child(text(label).font(medium(11.5).lh(17.)).color(rgb(rest)))
        .child(el().h(1.).grow(1.).fill(rgb(l.line)).inert())
        .children(count.map(|n| {
            text(n.to_string())
                .font(medium(11.5).lh(17.).features("'tnum' 1"))
                .color(rgb(rest))
        }))
        .child(el().w(MARK).center().child(
            glyph(if open { &STEP_DOWN } else { &RIGHT }, 16., rgb(rest)).group_color(rgb(l.ink)),
        ))
}

/// A button that shows at the end of a row while the pointer is on it.
fn row_button(key: String, label: &'static str, press: rune::TxHandler) -> El {
    el().key(key)
        .center()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label)
        .help(label)
        .preserve_focus_on_press(true)
        .on_press(press)
}

fn row_key(listed: &Listed) -> String {
    let Listed { host, terminal: t } = listed;
    format!("terminal:{host}:{}:{}", t.session, t.window)
}

fn terminal_row(
    s: &Workspace,
    listed: &Listed,
    layout: TaskLayout,
    helpers: Helpers,
    parent: Option<&str>,
    number: Option<usize>,
    more_children: bool,
) -> El {
    let Listed { host, terminal: t } = listed;
    let host = *host;
    let l = list_inks();
    let machine = &s.settings.hosts[host].label;
    let selected = layout.selected;
    let quiet = (layout.delegate && !layout.asks || t.section == Section::Snoozed) && !selected;
    let (title, meta, lit) = if t.highlighted {
        (l.highlighted.ink, l.highlighted.grey, l.highlighted.ink)
    } else if quiet {
        (l.muted, l.muted, l.ink)
    } else {
        (l.ink, l.label, l.ink)
    };
    let id = format!("{host}:{}", t.window);
    let session = t.session.clone();
    let window = t.window.clone();
    let (rename_session, rename_window) = (session.clone(), window.clone());
    let (menu_session, menu_window) = (session.clone(), window.clone());
    let duration = t.age.filter(|_| t.section == Section::Running);
    let duration = duration.map(|age| age.short(layout.now));
    let fresh = t.shown && matches!(t.state, State::Done { unseen: true });
    // The section can be the family's, for a question of a child.
    let needs_you = !layout.delegate && Section::of(t, false) == Section::NeedsYou;
    let attention = if layout.asks || layout.mixed && needs_you {
        Some("Needs you")
    } else if layout.stopped {
        Some(if fresh { "New result" } else { "Not running" })
    } else {
        None
    };
    let label = [
        Some(t.name.as_str()),
        t.wake.as_deref(),
        parent,
        t.facts.repo.as_deref(),
        Some(machine.as_str()),
        t.word.as_ref().map(|(word, _)| word.as_ref()),
        duration.as_deref(),
        attention.filter(|_| layout.stopped),
        t.description(),
        t.highlighted.then_some("Highlighted"),
        t.muted.then_some("Muted"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let mut card = col()
        .key(row_key(listed))
        .role("tab")
        .focus_selected(selected)
        .label(label.clone())
        .help(label)
        .mx(INSET)
        .radius(RADIUS)
        .continuous_corners()
        .pl(EDGE - INSET + if layout.delegate { HELPER_INSET } else { 0. })
        .pr(EDGE - INSET)
        .h(layout.height)
        .py(if layout.delegate { 0. } else { PAD })
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .pointer_buttons([PointerButton::Middle])
        .transition(rune::Transition::identity())
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            if tx.button() == PointerButton::Middle {
                close_tab(s, host, &session, &window, tx);
            } else {
                s.usage_log.action("row", "pointer");
                s.select_window(host, session.clone(), window.clone(), tx);
                tx.blur();
            }
        })
        .on_double_press(move |s: &mut Workspace, tx: &mut Tx| {
            if let Some(target) = s.tab_target(host, &rename_session, &rename_window) {
                s.perform(Intent::Window(target, TabAction::Rename), tx);
            }
        })
        .on_secondary_press(move |s: &mut Workspace, p, _| {
            s.tab_menu(host, &menu_session, &menu_window, (p.x, p.y))
        });
    let mut line = row()
        .w_full()
        .key(format!("terminal-line:{id}"))
        .h(if layout.delegate { ROW } else { TITLE })
        .center_y();
    let show_project = !layout.delegate && t.wake.is_none();
    let hint = number
        .filter(|_| s.terminal_list.show_terminal_keys)
        .and_then(|n| jump_hint(s, n));
    let icon = |hint: Option<&str>| match hint {
        Some(shortcut) => el().size(MARK, MARK).center().child(
            text(shortcut.to_owned())
                .font(mono(11.).lh(16.))
                .key(format!("terminal-jump:{id}"))
                .color(rgb(if t.highlighted {
                    l.highlighted.jump
                } else {
                    l.jump
                })),
        ),
        None => mark(s, host, t, &id),
    };
    if show_project {
        line = line.child(icon(hint.as_deref()).mr(MARK_GAP));
    }
    line = line.child(
        text(if t.facts.opener.is_some() {
            t.name
                .strip_prefix("delegate · ")
                .unwrap_or(&t.name)
                .to_owned()
        } else {
            t.name.clone()
        })
        .key(format!("terminal-name:{id}"))
        .font(
            TextStyle::new(
                if layout.delegate { 12. } else { 13. },
                if selected {
                    610.
                } else if layout.delegate {
                    480.
                } else {
                    545.
                },
            )
            .lh(18.),
        )
        .truncate()
        .shrink()
        .min_w(0.)
        .color(rgb(title))
        .group_color(rgb(lit)),
    );
    if fresh && attention.is_none() {
        line = line.child(
            el().key(format!("terminal-fresh:{id}"))
                .size(5., 5.)
                .radius(2.5)
                .ml(6.)
                .fill(rgb(if t.highlighted {
                    l.highlighted.grey
                } else {
                    l.sec
                }))
                .help("New result"),
        );
    }
    if t.shown && matches!(t.progress, Some(TerminalProgress::Paused(_))) && t.wake.is_none() {
        line = line.child(
            text("Paused")
                .key(format!("terminal-status:{id}"))
                .font(ui(11.).lh(16.))
                .ml(6.)
                .color(rgb(meta))
                .group_color(rgb(lit)),
        );
    }
    if let Some(why) = attention {
        line = line.child(
            el().key(format!("terminal-attention:{id}"))
                .size(6., 6.)
                .radius(3.)
                .ml(6.)
                .fill(rgb(l.amber))
                .help(why),
        );
    }
    if t.muted {
        line = line.child(
            glyph(&BELL_OFF, 13., rgb(meta))
                .key(format!("tab-muted:{}", t.window))
                .ml(5.)
                .help("Muted"),
        );
    }
    line = line.child(el().grow(1.));
    if !show_project && hint.is_some() {
        line = line.child(icon(hint.as_deref()))
    }
    let helper = t.facts.opener.is_some();
    if helper || t.show_snooze_clock() {
        let hover_id = (s.hosts[host].id, t.window.clone());
        let hovered = !s.terminal_list.show_terminal_keys
            && s.terminal_list.hovered_terminal.as_ref() == Some(&hover_id);
        if t.waiting() {
            let (session, window) = (t.session.clone(), t.window.clone());
            let answer = rune::TxHandler::new(move |s: &mut Workspace, tx| {
                s.answer_tab(host, &session, &window, tx);
            });
            card = card.a11y_action_handler("answer", "Answer", answer.clone());
            let key = format!("terminal-answer:{id}");
            line = line.children(hovered.then(|| {
                row_button(key, "Answer", answer)
                    .size(22., 20.)
                    .child(glyph(&look::COMMENT, 15., rgb(lit)))
            }));
        }
        let action = if helper {
            let (session, window) = (t.session.clone(), t.window.clone());
            let close = rune::TxHandler::new(move |s: &mut Workspace, tx| {
                close_tab(s, host, &session, &window, tx)
            });
            card = card.a11y_action_handler("close-helper", "Close helper", close.clone());
            hovered.then(|| {
                row_button(format!("terminal-close:{id}"), "Close helper", close).child(glyph(
                    &CLOSE,
                    16.,
                    rgb(lit),
                ))
            })
        } else {
            let clock = hovered && t.show_snooze_clock();
            clock.then(|| super::snooze::clock(host, &t.session, &t.window, lit))
        };
        if let Some(action) = action {
            line = line.child(action.size(22., 20.));
        }
        card = card.on_hover_change(move |s: &mut Workspace, inside, _| {
            if inside {
                s.terminal_list.hovered_terminal = Some(hover_id.clone());
            } else if s.terminal_list.hovered_terminal.as_ref() == Some(&hover_id) {
                s.terminal_list.hovered_terminal = None;
            }
        });
    }
    if helpers != Helpers::None {
        let open = helpers == Helpers::Open;
        let window = t.window.clone();
        let action = if open { "Fold helpers" } else { "Show helpers" };
        line = line.child(
            el().key(format!("terminal-helpers:{id}"))
                .role("button")
                .label(action)
                .help(action)
                .size(20., 20.)
                .center()
                .preserve_focus_on_press(true)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Workspace| {
                    let id = (s.hosts[host].id, window.clone());
                    if !s.terminal_list.helpers_open.remove(&id) {
                        s.terminal_list.helpers_open.insert(id);
                    }
                    s.relist();
                })
                .child(
                    glyph(if open { &STEP_DOWN } else { &RIGHT }, 16., rgb(meta))
                        .group_color(rgb(lit)),
                ),
        );
    }
    card = card.child(line);
    if let Some(topic) = layout.topic {
        let topic = if matches!(t.state, State::Done { .. })
            && t.message.as_deref().map(str::trim) == Some(topic)
            && let Some(result) = topic.strip_prefix("✅ ")
        {
            result.trim_start()
        } else {
            topic
        };
        let copy = topic.replace(['\n', '\r', '\t'], " ");
        card = card.child(
            col()
                .w_full()
                .h(if layout.asks { 15. } else { DETAIL })
                .mt(if layout.asks { -TUCK } else { 0. })
                .pl(if layout.asks { 0. } else { TITLE_INSET })
                .child(
                    text(copy)
                        .key(format!("terminal-topic:{id}"))
                        .font(ui(11.5).lh(15.))
                        .color(rgb(meta))
                        .wrap_anywhere()
                        .max_lines(if layout.asks { 1 } else { 2 }),
                ),
        );
    } else if let Some(wake) = &t.wake {
        card = card.child(
            super::snooze::wake_line(host, &t.session, &t.window, wake, t.highlighted).w_full(),
        );
    }
    let (rest, lift) = match (t.highlighted, selected) {
        (true, true) => (Some(rgb(l.highlighted.on)), rgb(l.highlighted.on)),
        (true, false) => (Some(rgb(l.highlighted.fill)), rgb(l.highlighted.hover)),
        (false, true) => (
            Some(rgb(ink()).alpha(l.on_screen)),
            rgb(ink()).alpha(l.on_screen),
        ),
        (false, false) => (None, rgb(ink()).alpha(l.hover)),
    };
    if let Some(rest) = rest {
        card = card.fill(rest);
    }
    card = card.hover_fill(lift).hover_group_pointer();
    if layout.delegate {
        let guide = EDGE - INSET + HELPER_INSET - 16.;
        card = card
            .child(
                el().pin(
                    Some(guide),
                    Some(0.),
                    None,
                    Some(if more_children {
                        0.
                    } else {
                        layout.height - ROW / 2.
                    }),
                )
                .w(1.)
                .fill(rgb(l.guide))
                .inert(),
            )
            .child(
                el().absolute(guide, ROW / 2.)
                    .size(9., 1.)
                    .fill(rgb(l.guide))
                    .inert(),
            );
    }
    if s.tab_targeted(host, &t.window) {
        card = card.child(target_ring(&t.window, RADIUS));
    }
    card
}

pub(super) fn close_tab(s: &mut Workspace, host: usize, session: &str, window: &str, tx: &mut Tx) {
    if let Some(target) = s.tab_target(host, session, window) {
        s.perform(Intent::Window(target, TabAction::Close), tx);
    }
}

/// Find a terminal shows the machine, background session and `message`.
fn said(machine: &str, t: &Terminal, message: Option<&str>) -> String {
    let background = t.background.then_some("Background");
    [Some(machine), background, message]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

impl Workspace {
    /// Both sidebars that list terminals use the same Ctrl K finder.
    pub(super) fn searches_terminals(&self) -> bool {
        self.by_state() || self.focus_rail_active()
    }

    pub fn switch_or_find(&mut self) {
        if self.searches_terminals() {
            self.find_terminals();
        } else {
            self.picker(true);
        }
    }

    pub fn switch_session_help(&self) -> String {
        if self.searches_terminals() {
            "Switch session".into()
        } else {
            self.shortcut_help("Switch session", "session.switch")
        }
    }

    pub fn find_terminals(&mut self) {
        self.open_panel(
            PanelKind::Terminals,
            "Find a terminal",
            &[("", "Filter terminals…", "")],
        );
    }

    /// Leave the sections in sidebar order. Enter follows the best name across
    /// sections, even if a more urgent terminal matches only by its message.
    pub(super) fn terminal_choice(&self, entries: &[Entry]) -> Option<usize> {
        let query = rex_rune::fuzzy::fold(&self.query());
        if !query.is_empty() {
            return entries
                .iter()
                .enumerate()
                .filter(|(_, e)| !e.highlights.is_empty())
                .min_by_key(|(_, e)| {
                    let label = rex_rune::fuzzy::fold(&e.label);
                    (label != query, !label.starts_with(&query))
                })
                .map(|(i, _)| i);
        }

        // Ctrl K, Enter goes back, even across machines with the same tab ids.
        if entries.first().is_some_and(|e| e.group == RECENT_GROUP) {
            return Some(0);
        }
        let current = self.row_in_front()?;
        entries.iter().position(|e| current.opened_by(e))
    }

    /// The terminal the person looks at, also while a navigation takes the screen elsewhere.
    fn row_in_front(&self) -> Option<Row> {
        match &self.navigation.pending {
            Some(p) if !self.slots.in_workspace() => p.from.clone(),
            _ => self.row_on_screen(),
        }
    }

    /// Find a terminal numbers its first rows. A number alone goes to its row while the field
    /// is empty, and with Ctrl or Command also during a search, which can hold digits.
    pub(super) fn go_to_found(&mut self, number: usize, tx: &mut Tx) {
        let action = self
            .entries()
            .into_iter()
            .nth(number - 1)
            .filter(|entry| entry.enabled)
            .map(|entry| entry.action);
        if let Some(action) = action {
            self.perform(action, tx);
        }
    }

    /// The key that goes to the finder's row `index`. Later rows keep its room, so their ages
    /// stay in one column.
    pub(super) fn found_key(&self, index: usize, lit: bool) -> El {
        let searching = self
            .panel
            .as_ref()
            .is_some_and(|p| !p.inputs[0].text.is_empty());
        let (width, modifier) = match (searching, rex_rune::keymap::command_key()) {
            (false, _) => (18., ""),
            (true, false) => (28., "⌃"),
            (true, true) => (28., "⌘"),
        };
        row().w(width).children(
            (index < JUMPS)
                .then(|| super::keycaps::keycap(&format!("{modifier}{}", index + 1), lit).w_full()),
        )
    }

    /// The find field's rows, drawn as Activity rows: the terminals last on screen, then the
    /// rest under the list's sections. A terminal matches by its title, its machine or its
    /// program's message. Under them, the lines its search found in what the
    /// terminals show ([`text_entries`](Workspace::text_entries)).
    pub fn terminal_entries(&self, query: &str) -> Vec<Entry> {
        let now = Instant::now();
        let listed: Vec<(Group, Listed)> = self
            .sidebar_sections(now)
            .into_iter()
            .flat_map(|(section, rows)| rows.into_iter().map(move |listed| (section, listed)))
            .collect();
        let mut rows: Vec<_> = listed
            .iter()
            .filter_map(|(section, Listed { host, terminal: t })| {
                let mut entry = self.terminal_entry(section.label(), *host, t, None, now);
                let place = entry.activity.take()?;
                let key = matching::label_or_fields(query, &mut entry, &place.place)?;
                entry.activity = Some(place);
                Some((entry, key))
            })
            .collect();
        let current = self.row_in_front();
        let mut recent: Vec<_> = self
            .navigation
            .recent()
            .filter_map(Row::aimed)
            .filter(|seen| Some(seen) != current.as_ref())
            .filter_map(|seen| {
                let at = rows.iter().position(|(entry, _)| seen.opened_by(entry))?;
                let (mut entry, key) = rows.remove(at);
                entry.group = RECENT_GROUP.into();
                Some((entry, key))
            })
            .take(RECENT)
            .collect();
        recent.append(&mut rows);
        let mut entries = matching::rank_in_groups(recent);
        if self.panel.as_ref().is_none_or(|p| p.text_reads.is_none()) {
            return entries;
        }
        // A terminal whose name matched gets no line of its own; one found by its machine or
        // message still does.
        let named: HashSet<(HostId, &str)> = entries
            .iter()
            .filter(|e| !e.highlights.is_empty())
            .filter_map(|e| match &e.action {
                Intent::ActivityTab(t) => Some((t.host, t.window.as_deref()?)),
                _ => None,
            })
            .collect();
        let rest = listed
            .iter()
            .map(|(_, l)| l)
            .filter(|l| !named.contains(&(self.hosts[l.host].id, l.terminal.window.as_str())));
        let lines = self.text_entries(query, rest);
        let topics = self.topic_entries(query, &listed, &entries, now);
        let (above, below) = if self.topics_below_lines() {
            (lines, topics)
        } else {
            (topics, lines)
        };
        entries.extend(above);
        entries.extend(below);
        entries
    }

    /// A terminal's row in the finder, under `group`. Its second line has `reason`, or else
    /// the first line of its description.
    pub(super) fn terminal_entry(
        &self,
        group: &'static str,
        host: usize,
        t: &Terminal,
        reason: Option<&str>,
        now: Instant,
    ) -> Entry {
        let message = reason.or_else(|| t.description().and_then(|m| m.lines().next()));
        let (word, tone, age) = match &t.wake {
            Some(wake) => (wake.clone(), muted(), None),
            None => {
                let (word, tone) = t.word.clone().unzip();
                (word.unwrap_or_default(), tone.unwrap_or_else(muted), t.age)
            }
        };
        let id = self.hosts[host].id;
        let mut entry = Entry::new(
            t.name.clone(),
            word,
            group,
            Intent::ActivityTab(NoteTarget {
                host: id,
                session: t.session.clone(),
                window: Some(t.window.clone()),
            }),
        );
        entry.id = Some(format!("terminal:{}:{}", id.0, t.window).into());
        entry.activity = Some(Presentation {
            icon: t.program.icon(),
            place: said(&self.settings.hosts[host].label, t, message),
            marks: Vec::new(),
            tone,
            elapsed: age.map(|age| elapsed(age, t.state.timed(), now)),
        });
        entry
    }
}

/// A row of the list by state: a host's tab, and the session that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub host: HostId,
    pub session: String,
    pub window: String,
}

impl Row {
    /// Whether the finder's `entry` opens this terminal.
    fn opened_by(&self, entry: &Entry) -> bool {
        matches!(&entry.action, Intent::ActivityTab(t) if t.host == self.host
            && t.session == self.session && t.window.as_ref() == Some(&self.window))
    }

    /// The terminal `visit` takes the screen to, when it names one.
    pub(super) fn aimed(visit: &Visit) -> Option<Self> {
        Some(Row {
            host: visit.host,
            session: visit.session.clone(),
            window: visit.window.clone()?,
        })
    }
}

/// The terminal on screen in the list by state, or the one a navigation is taking the screen
/// to, with the list's rows as they last stood around it.
#[derive(Clone, Debug)]
pub struct ScreenTerminal {
    pub at: Row,
    pub rows: Vec<Row>,
}

impl ScreenTerminal {
    /// Where the screen goes when this terminal closes, as a browser's does when its tab
    /// closes: the row below it in the list, else the row above, of those `rows` still lists;
    /// else the list's first row.
    fn next(&self, rows: &[Row]) -> Option<Row> {
        let still = |old: &Row| {
            rows.iter()
                .find(|r| r.host == old.host && r.window == old.window)
        };
        let here = self.rows.iter().position(|r| r == &self.at);
        let (above, below) = match here {
            Some(i) => (&self.rows[..i], &self.rows[i + 1..]),
            None => (&[][..], &[][..]),
        };
        below
            .iter()
            .chain(above.iter().rev())
            .find_map(still)
            .or(rows.first())
            .cloned()
    }
}

impl Workspace {
    /// Whether the list lights `host`'s tab `window` in `session` as the terminal on screen.
    /// Outside a workspace, while a navigation is on its way, that is the terminal in front
    /// when it set off: one to another host makes that host active before it answers, still
    /// on the tab it showed last, and the list never lights or lists that tab meanwhile.
    pub(super) fn lights(&self, host: usize, session: &str, window: &str) -> bool {
        match &self.navigation.pending {
            Some(p) if !self.slots.in_workspace() => p.from.as_ref().is_some_and(|from| {
                from.host == self.hosts[host].id && from.session == session && from.window == window
            }),
            _ => self.tab_in_front(host, session, window),
        }
    }

    /// `row`'s tab in another session of its host, where a move took it.
    fn moved_to(&self, row: &Row) -> Option<Row> {
        let model = &self.hosts[self.host_index(row.host)?].model;
        let (session, _) = model.views.iter().find(|(session, view)| {
            **session != row.session
                && view
                    .windows
                    .iter()
                    .any(|w| w.window_id.as_deref() == Some(row.window.as_str()))
        })?;
        Some(Row {
            host: row.host,
            session: session.clone(),
            window: row.window.clone(),
        })
    }

    /// Where the screen goes when `at` leaves its place in the list: the row below it, else
    /// the row above. A tab with nothing else leaves that to the whole list.
    pub(super) fn row_after(&self, at: &Row) -> Option<Row> {
        let now = Instant::now();
        let beside = |rows: Vec<Row>| match rows.iter().position(|r| r == at) {
            Some(i) => rows
                .get(i + 1)
                .or_else(|| rows.get(i.checked_sub(1)?))
                .cloned(),
            // The tab doesn't list it.
            None => rows.first().cloned(),
        };
        beside(self.shown_rows(now)).or_else(|| beside(self.every_row(now)))
    }

    /// Whether nothing in a family goes on by itself, by the section of its root. A muted tab
    /// says nothing, and one whose status its host hasn't told yet isn't known to have stopped.
    fn stopped(&self, l: &Listed) -> bool {
        let model = &self.hosts[l.host].model;
        l.terminal.shown
            && matches!(l.terminal.section, Section::Ready | Section::Idle)
            && !((model.activity_reading || model.activity_incomplete)
                && l.terminal
                    .blocks
                    .iter()
                    .any(|b| !model.status_read.contains(b)))
    }

    /// Move whole families before folding. In Pinned, those that need the person come first,
    /// then the stopped ones, each in saved pin order. Keep the actual
    /// status on each terminal for attention, snooze and search. Snooze wins
    /// until the family wakes. Host indices disambiguate identical window ids.
    pub(super) fn sidebar_sections(&self, now: Instant) -> Vec<(Group, Vec<Listed>)> {
        self.sections(now, false)
    }

    /// The sections, with the pinned tabs among the others if `together`.
    pub(super) fn sections(&self, now: Instant, together: bool) -> Vec<(Group, Vec<Listed>)> {
        let sections = if together {
            self.activity_sections(now)
        } else {
            self.sorted_sections(now)
        };
        match self.held(now).filter(|still| still.together == together) {
            Some(still) => still.place(self, sections),
            None => sections,
        }
    }

    /// Whether the list shows pinned tabs by their state, as its tab Needs you does.
    pub(super) fn lists_pins_together(&self) -> bool {
        self.list_tab() == Some(ListTab::NeedsYou)
    }

    /// The sections that the list shows: all of them, or the one of its tab.
    fn shown_sections(&self, now: Instant) -> Vec<(Group, Vec<Listed>)> {
        let mut sections = self.sections(now, self.lists_pins_together());
        if let Some(only) = self.list_tab().and_then(ListTab::group) {
            sections.retain(|(group, _)| *group == only);
        }
        sections
    }

    fn activity_sections(&self, now: Instant) -> Vec<(Group, Vec<Listed>)> {
        self.terminals_by_state(now)
            .into_iter()
            .map(|(section, rows)| (Group::Activity(section), rows))
            .collect()
    }

    fn sorted_sections(&self, now: Instant) -> Vec<(Group, Vec<Listed>)> {
        let mut sections = self.activity_sections(now);
        if !self.by_state() || self.settings.pinned_tabs.is_empty() {
            return sections;
        }
        let awake = |section: &Group| *section != Group::Activity(Section::Snoozed);
        let rows: Vec<&Listed> = sections
            .iter()
            .filter(|(section, _)| awake(section))
            .flat_map(|(_, rows)| rows)
            .collect();
        let roots = terminal_rows::family_roots(&rows, |l| (l.host, &l.terminal));
        let mut order = vec![None; rows.len()];
        for (l, &root) in rows.iter().zip(&roots) {
            if let Some(index) = self.pin_index(l.host, &l.terminal.session, &l.terminal.window) {
                let urgency = if rows[root].terminal.section == Section::NeedsYou {
                    0
                } else if self.stopped(rows[root]) {
                    1
                } else {
                    2
                };
                let place = (urgency, index);
                order[root] = Some(order[root].map_or(place, |other| place.min(other)));
            }
        }
        let mut places = roots.iter().map(|&root| order[root]);
        let mut pinned = Vec::new();
        for (_, rows) in sections.iter_mut().filter(|(section, _)| awake(section)) {
            for listed in std::mem::take(rows) {
                match places.next().flatten() {
                    Some(place) => pinned.push((place, listed)),
                    None => rows.push(listed),
                }
            }
        }
        sections.retain(|(_, rows)| !rows.is_empty());
        if !pinned.is_empty() {
            pinned.sort_by_key(|(place, _)| *place);
            sections.insert(
                0,
                (
                    Group::Pinned,
                    pinned.into_iter().map(|(_, row)| row).collect(),
                ),
            );
        }
        sections
    }

    fn arrange(&self, listed: Vec<(Group, Vec<Listed>)>, now: Instant) -> Vec<Arranged> {
        let held = self.held(now);
        listed
            .into_iter()
            .map(|(section, rows)| {
                let counted = at_foot(section) && !unfolded(self, section);
                let count = counted.then(|| {
                    let tabs = rows.iter().filter(|l| l.terminal.facts.opener.is_none());
                    tabs.count()
                });
                let mut entries = arrange(
                    &rows,
                    |l| {
                        self.lights(l.host, &l.terminal.session, &l.terminal.window)
                            || held.map_or(l.terminal.waiting(), |still| still.drew(self, l))
                    },
                    |l| {
                        self.terminal_list
                            .helpers_open
                            .contains(&(self.hosts[l.host].id, l.terminal.window.clone()))
                    },
                );
                let height = |e: &terminal_rows::Entry| if e.delegate { ROW } else { OPEN_ROW };
                let unfolded_height = ROW + entries.iter().map(height).sum::<f32>();
                if !compactable(section) && !unfolded(self, section) {
                    // Only the tabs on screen stay, each under its parent.
                    let mut parent = None;
                    let shown = entries.into_iter().flat_map(|mut e| {
                        let t = &rows[e.index].terminal;
                        let lit = self.lights(rows[e.index].host, &t.session, &t.window);
                        e.helpers = Helpers::None;
                        let above = if e.delegate {
                            parent.take_if(|_| lit)
                        } else {
                            parent = (!lit).then(|| e.clone());
                            None
                        };
                        [above, lit.then_some(e)].into_iter().flatten()
                    });
                    entries = shown.collect();
                }
                Arranged {
                    section,
                    rows,
                    entries,
                    count,
                    unfolded: unfolded_height,
                }
            })
            .collect()
    }

    /// A section's rows in the order the list shows them.
    fn rows_of<'a>(&'a self, a: &'a Arranged) -> impl Iterator<Item = Row> + 'a {
        a.entries.iter().map(|e| {
            let l = &a.rows[e.index];
            Row {
                host: self.hosts[l.host].id,
                session: l.terminal.session.clone(),
                window: l.terminal.window.clone(),
            }
        })
    }

    /// The list's rows in the order it shows them; folded helpers are not among them.
    pub(super) fn shown_rows(&self, now: Instant) -> Vec<Row> {
        self.rows_in(self.shown_sections(now), now)
    }

    /// The rows of all sections, whichever tab the list shows.
    fn every_row(&self, now: Instant) -> Vec<Row> {
        self.rows_in(self.sidebar_sections(now), now)
    }

    fn rows_in(&self, sections: Vec<(Group, Vec<Listed>)>, now: Instant) -> Vec<Row> {
        self.arrange(sections, now)
            .iter()
            .flat_map(|a| self.rows_of(a))
            .collect()
    }

    /// Compact rows keep their numbers. A selection left in an otherwise
    /// hidden section takes no number.
    pub(super) fn numbered_rows(&self, now: Instant) -> Vec<Row> {
        self.arrange(self.shown_sections(now), now)
            .iter()
            .filter(|a| compactable(a.section) || unfolded(self, a.section))
            .flat_map(|a| self.rows_of(a))
            .take(JUMPS)
            .collect()
    }

    /// `client.terminal.goto`: the screen goes to the row the list by state numbers `number`.
    /// Elsewhere, and past the last number, it does nothing.
    pub fn goto_terminal(&mut self, number: usize, tx: &mut Tx) {
        if !self.lists_by_state() {
            return;
        }
        let Some(row) = number
            .checked_sub(1)
            .and_then(|i| self.numbered_rows(Instant::now()).into_iter().nth(i))
        else {
            return;
        };
        if let Some(index) = self.host_index(row.host) {
            self.select_window(index, row.session, row.window, tx);
        }
    }

    /// The terminal on screen: the focused workspace slot's tab, or outside a workspace the
    /// active host's tab in its selected session.
    pub(super) fn row_on_screen(&self) -> Option<Row> {
        if self.slots.in_workspace() {
            let cx = self.slot_ctx(Some(self.slots.focused))?;
            let window = cx.window.and_then(|w| w.window_id.as_deref())?;
            return Some(Row {
                host: cx.host_id,
                session: cx.session.filter(|_| cx.model.connected)?.to_owned(),
                window: window.to_owned(),
            });
        }
        let model = self.model();
        let session = model.selected.as_ref().filter(|_| model.connected)?;
        Some(Row {
            host: self.hosts[self.active].id,
            session: session.clone(),
            window: model.active_window_id(session)?.to_owned(),
        })
    }

    /// Whether its host says `row`'s tab is gone: the host was removed, or it is connected and
    /// lists the tab in no session, with the tab's session gone or its layout read. An offline
    /// host, or a layout not read yet, can't say. A tab that moved to another session is there.
    fn row_closed(&self, row: &Row) -> bool {
        let Some(index) = self.host_index(row.host) else {
            return true;
        };
        let model = &self.hosts[index].model;
        let listed = model.views.values().any(|view| {
            view.windows
                .iter()
                .any(|w| w.window_id.as_deref() == Some(row.window.as_str()))
        });
        model.connected
            && !listed
            && (model.views.contains_key(&row.session)
                || !model.sessions.iter().any(|s| s.session_id == row.session))
    }

    /// The person picked what the screen shows: `at`, or nothing yet. A close passes the screen
    /// on from there.
    pub(super) fn aim_screen(&mut self, at: Option<Row>) {
        self.terminal_list.screen_terminal = at.map(|at| ScreenTerminal {
            at,
            rows: self.listed_rows(),
        });
    }

    /// The person changed what the list shows, so it shows that at once. A close passes the
    /// screen on along its rows as they stand now.
    pub(super) fn relist(&mut self) {
        self.terminal_list.still = None;
        self.keep_rows();
    }

    /// A close passes the screen on along the list's rows as they stand now.
    pub(super) fn keep_rows(&mut self) {
        let rows = self.listed_rows();
        if let Some(screen) = &mut self.terminal_list.screen_terminal {
            screen.rows = rows;
        }
    }

    /// The list's rows in By state; none otherwise. Under Activity they stay known for the
    /// list's return. While its tab is empty, a close goes on along the whole list.
    fn listed_rows(&self) -> Vec<Row> {
        if !self.by_state() {
            return Vec::new();
        }
        let now = Instant::now();
        let shown = self.shown_rows(now);
        if shown.is_empty() {
            self.every_row(now)
        } else {
            shown
        }
    }

    /// After a host's update. In the list by state, when the person's terminal has closed, by
    /// them, another client or its program, the screen goes to the row below it, else the row
    /// above ([`ScreenTerminal::next`]), wherever that terminal runs, and never rests on the
    /// empty session it leaves. Sessions stay as they are: this closes nothing. Top, Sidebar and
    /// Activity only keep track, so switching to By state starts from the terminal on screen.
    pub(super) fn follow_screen(&mut self, tx: &mut Tx) {
        let rows = self.listed_rows();
        // A navigation under way aimed the screen at its terminal.
        let aim = match &self.navigation.pending {
            Some(p) => Row::aimed(&p.visit),
            None => self.row_on_screen(),
        };
        if self.lists_by_state()
            && let Some(last) = &self.terminal_list.screen_terminal
            && aim.as_ref() != Some(&last.at)
        {
            let next = self
                .row_closed(&last.at)
                .then(|| last.next(&rows))
                .flatten();
            match next {
                Some(next) if aim.as_ref() != Some(&next) => {
                    if let Some(index) = self.host_index(next.host) {
                        // The navigation aims the screen at it.
                        self.select_window(index, next.session, next.window, tx);
                        return;
                    }
                }
                // Nothing on screen: the person's terminal stays theirs until its host says
                // it closed and the list has a row to go to, or lists it in another session,
                // where it follows it. A navigation refused because its terminal closed can
                // arrive before the layout that shows the close.
                None if aim.is_none() => {
                    if let Some(moved) = self.moved_to(&last.at)
                        && let Some(index) = self.host_index(moved.host)
                    {
                        self.select_window(index, moved.session, moved.window, tx);
                    }
                    return;
                }
                _ => {}
            }
        }
        // A terminal that closed on the way there leaves the list before its host refuses the
        // navigation: the rows that last held it still say what is next to it.
        let rows = match self.terminal_list.screen_terminal.take() {
            Some(last) if aim.as_ref() == Some(&last.at) && !rows.contains(&last.at) => last.rows,
            _ => rows,
        };
        self.terminal_list.screen_terminal = aim.map(|at| ScreenTerminal { at, rows });
    }
}
