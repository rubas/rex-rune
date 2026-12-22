//! Status-first Focus Rail for the docked sidebar: segmented Focus | Minimal toggle,
//! inline filter, pinned, ready, working and snoozed tabs in full-width rows.
use super::{
    machine_icons, project_icons,
    sidebar::current_fill,
    terminals::short_elapsed,
    terminals::{Section, State, Terminal},
    theme::*,
    widgets::glyph,
    workspace::Workspace,
};
use rex_rune::{
    color::{contrast, deepen},
    fuzzy,
    ports::HostLocality,
    settings::{PinnedTab, interface::SidebarMode},
};
use rune::{Cursor, El, Key, KeyEvent, Span, Tx, col, el, row, text};
use rune_kit::TextInput;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

const ICON_SLOT: f32 = 16.;
const PROJECT_TILE: f32 = 16.;
const LINE1_GAP: f32 = 6.;
const LINE3_HEIGHT: f32 = 15.;
const META_GAP: f32 = 5.;
const TOGGLE_HEIGHT: f32 = 26.;
const FILTER_HEIGHT: f32 = 30.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RailSection {
    Pinned,
    Ready,
    Working,
    Tools,
    Snoozed,
}

impl RailSection {
    fn key(self) -> &'static str {
        match self {
            Self::Pinned => "pinned",
            Self::Ready => "ready",
            Self::Working => "working",
            Self::Tools => "tools",
            Self::Snoozed => "snoozed",
        }
    }

    fn heading(self) -> &'static str {
        match self {
            Self::Pinned => "Pinned",
            Self::Ready => "Ready",
            Self::Working => "Working",
            Self::Tools => "Tools",
            Self::Snoozed => "Snoozed",
        }
    }
}

enum RowSource {
    Pinned(PinnedTab, Option<(usize, Terminal)>),
    Live(usize, Terminal),
}

struct RailRow {
    row_key: String,
    project_key: String,
    title: String,
    subtitle: Subtitle,
    snooze: Option<Snooze>,
    host: Option<usize>,
    age_text: String,
    age: Duration,
    active: bool,
    connected: bool,
    quiet: bool,
    pinned: Option<PinnedTab>,
    target: Option<(usize, String, String)>,
    ready_rank: u8,
    search_blob: String,
}

enum Snooze {
    Clock,
    Wake(String),
}

enum Subtitle {
    /// Inline accented prefix + wrapped summary (up to 2 lines) for Done / NeedsYou / Error.
    Prefixed {
        prefix: String,
        prefix_color: u32,
        summary: Option<String>,
    },
    /// Quiet single-line muted subtitle for idle, working, or offline rows.
    Plain(String),
}

/// Quiet `Focus | Minimal` segmented toggle (`26pt` tall) at the top of the sidebar.
pub(super) fn mode_toggle(s: &Workspace, width: f32) -> El {
    let palette = palette();
    let k = palette.kit();
    let c = &k.c;
    let each = (width / 2.0).max(40.);
    let active = match s.settings.interface.sidebar_mode {
        SidebarMode::Focus => 0usize,
        SidebarMode::Minimal => 1usize,
    };
    let hairline = |color| rune::Shadow {
        spread: 0.5,
        color,
        ..Default::default()
    };
    let mut root = row()
        .key("sidebar-mode-toggle")
        .role("radiogroup")
        .w(each * 2.0)
        .h(TOGGLE_HEIGHT)
        .center_y()
        .radius(k.radius.sm)
        .fill(c.layer_01)
        .box_shadow(hairline(c.border_base))
        .child(
            el().key("sidebar-mode-indicator")
                .absolute(each * active as f32, 0.)
                .size(each, TOGGLE_HEIGHT)
                .radius(k.radius.sm)
                .fill(c.bg_base)
                .box_shadow(hairline(c.border_strong))
                .motion(k.motion.control),
        );
    for (index, (mode, key, label)) in [
        (SidebarMode::Focus, "sidebar-mode-focus", "Focus"),
        (SidebarMode::Minimal, "sidebar-mode-minimal", "Minimal"),
    ]
    .into_iter()
    .enumerate()
    {
        let on = active == index;
        let fg = if on {
            c.text_base
        } else {
            rgb(muted_on_rail())
        };
        let mut label_el = text(label)
            .font(if on { medium(12.) } else { ui(12.) })
            .color(fg)
            .truncate();
        if !on {
            label_el = label_el.group_color(c.text_base);
        }
        let mut cell = row()
            .key(key)
            .role("radio")
            .label(label)
            .focus_selected(on)
            .w(each)
            .h(TOGGLE_HEIGHT)
            .px(6.)
            .center()
            .radius(k.radius.sm)
            .hover_group()
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                s.set_sidebar_mode(mode);
                tx.blur();
            })
            .child(label_el);
        if !on {
            cell = cell.cursor(Cursor::Pointer).hover(c.hover).press(c.pressed);
        }
        root = root.child(cell);
    }
    root
}

fn navigate_target(
    s: &mut Workspace,
    pin: Option<&PinnedTab>,
    target: Option<&(usize, String, String)>,
    tx: &mut Tx,
) {
    if let Some(pin) = pin {
        s.goto_pin_in_rail(pin, tx);
    } else if let Some((host, session, window)) = target {
        s.select_window(*host, session.clone(), window.clone(), tx);
    }
}

fn open_rail_row(
    s: &mut Workspace,
    pin: Option<&PinnedTab>,
    target: Option<&(usize, String, String)>,
    active: bool,
    tx: &mut Tx,
) {
    if let Some((host, session, window)) = target
        && s.open_question_at(*host, session, window, tx)
    {
        return;
    }
    if pin.is_some() || active {
        navigate_target(s, pin, target, tx);
    } else if let Some((host, session, window)) = target
        && let Some(h) = s.hosts.get(*host)
    {
        s.open_quick_preview(
            super::overlay::Target {
                host: h.id,
                session: session.clone(),
                window: window.clone(),
            },
            tx,
        );
    }
}

fn filter_key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    s.clear_focus_history_walk();
    s.last_keypress = Some(Instant::now());
    if super::input::global_key(s, ev, tx) {
        return true;
    }
    match ev.key {
        Key::Escape => {
            super::input::consume_key(s, ev, tx);
            if s.focus_rail_filter.text.is_empty() {
                tx.blur();
            } else {
                // As when typing, the restored list should already be under the pointer.
                s.focus_rail_filter.clear();
                tx.instant();
            }
            true
        }
        Key::Enter => {
            super::input::consume_key(s, ev, tx);
            if let Some(first) = collect_sections(s, Instant::now())
                .into_iter()
                .flat_map(|(_, rows)| rows)
                .next()
            {
                navigate_target(s, first.pinned.as_ref(), first.target.as_ref(), tx);
                s.focus_rail_filter.clear();
                tx.blur();
            }
            true
        }
        Key::Up | Key::Down | Key::Tab => {
            super::input::consume_key(s, ev, tx);
            true
        }
        _ => false,
    }
}

/// Inline filter field (`Filter sessions…`) cleanly below the `Focus | Minimal` switch.
pub(super) fn filter_field(s: &Workspace) -> El {
    let mut field = TextInput::new(&s.focus_rail_filter)
        .placeholder("Filter sessions…")
        .label("Filter sessions")
        .leading_icon(&SEARCH)
        .leading_icon_size(14.)
        .text_style(ui(12.5))
        .height(FILTER_HEIGHT)
        .plain()
        .on_edit(|s: &mut Workspace| &mut s.focus_rail_filter)
        .on_change(|s: &mut Workspace, _| {
            s.clear_focus_history_walk();
            s.last_keypress = Some(Instant::now());
        })
        .on_key(filter_key)
        .width(None);
    if !s.focus_rail_filter.text.is_empty() {
        field = field
            .clear_button()
            .on_action(|s: &mut Workspace, tx: &mut Tx| {
                s.focus_rail_filter.clear();
                tx.blur();
                tx.instant();
            });
    }
    row().mx(8.).child(
        super::settings_kit::search_box(
            "focus-rail-filter-box",
            FILTER_HEIGHT,
            field.build(palette().kit()).key("focus-rail-filter"),
        )
        .w_full()
        .min_w(0.),
    )
}

fn done_prefix_for(surface: u32, dark: bool) -> u32 {
    let base = if dark { 0x7cc4ff } else { 0x0369a1 };
    if contrast(base, surface) >= 4.5 {
        base
    } else {
        deepen(base, None, surface, 4.5)
    }
}

fn done_prefix_color() -> u32 {
    let p = palette();
    done_prefix_for(p.surface_rail, p.dark)
}

fn row_active(s: &Workspace, host: usize, session: &str, window: &str) -> bool {
    let model = &s.hosts[host].model;
    let host_id = s.hosts[host].id;
    let direct = !s.slots.in_workspace()
        && host == s.active
        && model.selected.as_deref() == Some(session)
        && model.is_active_window(session, window);
    let in_slot = s.slots.in_workspace()
        && s.slots.leaves.iter().any(|slot| {
            slot.host == host_id
                && slot.session.as_deref() == Some(session)
                && s.slot_ctx(Some(slot.id))
                    .and_then(|cx| cx.window)
                    .and_then(|w| w.window_id.as_deref())
                    == Some(window)
        });
    direct || in_slot
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

fn live_subtitle(t: &Terminal) -> Subtitle {
    let summary = non_empty(t.message.as_deref())
        .or_else(|| non_empty(t.folder.as_deref()))
        .map(str::to_owned);
    if t.section == Section::NeedsYou {
        let (prefix, tone) = match &t.word {
            Some((word, tone)) => (word.as_ref().to_owned(), *tone),
            None => (
                match t.state {
                    State::Error => "Error",
                    _ => "Needs you",
                }
                .to_owned(),
                if t.state == State::Error {
                    danger()
                } else {
                    warning()
                },
            ),
        };
        return Subtitle::Prefixed {
            prefix,
            prefix_color: activity_ink(tone, muted_on_rail()),
            summary,
        };
    }
    if matches!(t.state, State::Done { .. }) && t.section != Section::Running {
        return Subtitle::Prefixed {
            prefix: "Done".to_owned(),
            prefix_color: done_prefix_color(),
            summary,
        };
    }
    let fallback = if t.section == Section::Running {
        "Working"
    } else {
        "Idle"
    };
    Subtitle::Plain(summary.unwrap_or_else(|| fallback.to_owned()))
}

fn build_row(s: &Workspace, source: RowSource, row_key: String, now: Instant) -> RailRow {
    match source {
        RowSource::Pinned(pin, Some((host, t))) => {
            build_live_row(s, host, t, Some(pin), row_key, now)
        }
        RowSource::Live(host, t) => build_live_row(s, host, t, None, row_key, now),
        RowSource::Pinned(pin, None) => {
            let host = s.pin_host(&pin);
            let (_, state, active) = s.pin_presentation(&pin);
            let title = if pin.label.trim().is_empty() {
                pin.session.clone()
            } else {
                pin.label.clone()
            };
            let host_label = host
                .map(|h| s.settings.hosts[h].label.as_str())
                .unwrap_or("");
            let subtitle_text = state.unwrap_or("Offline").to_owned();
            let search_blob = fuzzy::fold(&format!(
                "{title} {} {subtitle_text} {host_label}",
                pin.session
            ));
            let proj_key = project_icons::project_key(None, &pin.session, &title);
            RailRow {
                row_key,
                project_key: proj_key,
                title,
                subtitle: Subtitle::Plain(subtitle_text),
                snooze: None,
                host,
                age_text: String::new(),
                age: Duration::MAX,
                active,
                connected: false,
                quiet: false,
                pinned: Some(pin),
                target: None,
                ready_rank: 2,
                search_blob,
            }
        }
    }
}

fn build_live_row(
    s: &Workspace,
    host: usize,
    t: Terminal,
    pinned: Option<PinnedTab>,
    row_key: String,
    now: Instant,
) -> RailRow {
    let model = &s.hosts[host].model;
    let session_label = s.session_label(host, &t.session);
    let host_label = s.settings.hosts[host].label.as_str();
    let proj_key = t.facts.repo.clone().unwrap_or_else(|| {
        project_icons::project_key(t.folder.as_deref(), &session_label, &t.name)
    });
    let subtitle = live_subtitle(&t);
    let sub_text = match &subtitle {
        Subtitle::Prefixed {
            prefix,
            summary: Some(sum),
            ..
        } => format!("{prefix} {sum}"),
        Subtitle::Prefixed {
            prefix,
            summary: None,
            ..
        } => prefix.clone(),
        Subtitle::Plain(text) => text.clone(),
    };
    let ready_rank = if t.section == Section::NeedsYou {
        0
    } else if matches!(t.state, State::Done { .. }) {
        1
    } else {
        2
    };
    let search_blob = fuzzy::fold(&format!(
        "{} {sub_text} {} {session_label} {host_label}",
        t.name,
        t.folder.as_deref().unwrap_or("")
    ));
    let active = row_active(s, host, &t.session, &t.window);
    let age_text = t.age.map(|a| short_elapsed(a, now)).unwrap_or_default();
    RailRow {
        row_key,
        project_key: proj_key,
        snooze: if t.show_snooze_clock() {
            Some(Snooze::Clock)
        } else {
            t.wake.map(|w| Snooze::Wake(w.into_owned()))
        },
        title: t.name,
        subtitle,
        host: Some(host),
        age_text,
        age: t.age.map_or(Duration::MAX, |a| a.elapsed(now)),
        active,
        connected: model.connected,
        quiet: t.section == Section::Snoozed || (t.section == Section::Running && pinned.is_none()),
        pinned,
        target: Some((host, t.session, t.window)),
        ready_rank,
        search_blob,
    }
}

pub(super) fn pinned_row_key(pin: &PinnedTab) -> String {
    let ep_hash = pin
        .endpoint
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("pinned:{ep_hash:016x}:{}:{}", pin.session, pin.window)
}

fn collect_sections(s: &Workspace, now: Instant) -> Vec<(RailSection, Vec<RailRow>)> {
    let mut terminals_by_host: Vec<Vec<Terminal>> = (0..s.hosts.len())
        .map(|host| {
            if s.hosts[host].model.connected {
                let mut rows = s.terminals(host, now);
                for (i, _) in super::snooze::snoozed_helpers(host, &rows) {
                    rows[i].section = Section::Snoozed;
                }
                rows
            } else {
                Vec::new()
            }
        })
        .collect();

    let mut pinned_keys = HashSet::new();
    let mut pinned_rows = Vec::new();
    let mut snoozed_rows = Vec::new();
    for pin in &s.settings.pinned_tabs {
        let resolved = s.pin_host(pin).and_then(|host| {
            if !s.hosts[host].model.connected {
                return None;
            }
            let session = s
                .pin_window(host, pin)
                .map(|(sid, _)| sid.to_owned())
                .unwrap_or_else(|| pin.session.clone());
            let pos = terminals_by_host[host]
                .iter()
                .position(|t| t.session == session && t.window == pin.window)?;
            let terminal = terminals_by_host[host].remove(pos);
            pinned_keys.insert((host, terminal.session.clone(), terminal.window.clone()));
            Some((host, terminal))
        });
        let row_key = pinned_row_key(pin);
        let rows = if resolved
            .as_ref()
            .is_some_and(|(_, t)| t.section == Section::Snoozed)
        {
            &mut snoozed_rows
        } else {
            &mut pinned_rows
        };
        rows.push(build_row(
            s,
            RowSource::Pinned(pin.clone(), resolved),
            row_key,
            now,
        ));
    }

    let mut ready_rows = Vec::new();
    let mut working_rows = Vec::new();
    let mut tool_rows = Vec::new();
    for (host, terms) in terminals_by_host.into_iter().enumerate() {
        for t in terms {
            if pinned_keys.contains(&(host, t.session.clone(), t.window.clone())) {
                continue;
            }
            let row_key = format!("live:{host}:{}:{}", t.session, t.window);
            let rows = match t.section {
                Section::Snoozed => &mut snoozed_rows,
                Section::Running => &mut working_rows,
                Section::Tools => &mut tool_rows,
                Section::NeedsYou | Section::Ready => &mut ready_rows,
            };
            rows.push(build_row(s, RowSource::Live(host, t), row_key, now));
        }
    }

    // Rounding to seconds makes near-simultaneous results trade places under the pointer.
    ready_rows.sort_by_key(|r| (r.ready_rank, r.age));
    working_rows.sort_by_key(|r| r.age);

    let query = fuzzy::fold(s.focus_rail_filter.text.trim());
    let matches_query = |r: &RailRow| query.is_empty() || r.search_blob.contains(&query);
    pinned_rows.retain(matches_query);
    ready_rows.retain(matches_query);
    working_rows.retain(matches_query);
    tool_rows.retain(matches_query);
    snoozed_rows.retain(matches_query);

    let mut sections = Vec::new();
    if !pinned_rows.is_empty() {
        sections.push((RailSection::Pinned, pinned_rows));
    }
    if !ready_rows.is_empty() {
        sections.push((RailSection::Ready, ready_rows));
    }
    if !working_rows.is_empty() {
        sections.push((RailSection::Working, working_rows));
    }
    if !tool_rows.is_empty() {
        sections.push((RailSection::Tools, tool_rows));
    }
    if !snoozed_rows.is_empty() {
        if !s.terminal_list.snoozed_open && query.is_empty() {
            snoozed_rows.retain(|r| r.active);
        }
        sections.push((RailSection::Snoozed, snoozed_rows));
    }
    sections
}

fn host_meta<'a>(s: &'a Workspace, item: &'a RailRow) -> (&'static rune::Icon, &'a str) {
    if let Some(cfg) = item.host.and_then(|h| s.settings.hosts.get(h)) {
        let fallback = if HostLocality::from_endpoint(&cfg.endpoint) != HostLocality::Local {
            "server"
        } else {
            "monitor"
        };
        let icon = machine_icons::icon(Some(cfg.icon.as_deref().unwrap_or(fallback)));
        return (icon, cfg.label.as_str());
    }
    if let Some(pin) = &item.pinned {
        let fallback = if HostLocality::from_endpoint(&pin.endpoint) != HostLocality::Local {
            "server"
        } else {
            "monitor"
        };
        return (machine_icons::icon(Some(fallback)), pin.endpoint.as_str());
    }
    (machine_icons::icon(Some("monitor")), "local")
}

fn section_heading(s: &Workspace, section: RailSection) -> El {
    let heading = row()
        .key(format!("focus-section-heading:{}", section.key()))
        .px(6.)
        .pt(6.)
        .pb(2.)
        .child(
            text(section.heading())
                .font(label_caps())
                .text_case(rune::TextCase::Uppercase)
                .color(rgb(muted_on_rail())),
        );
    if section != RailSection::Snoozed || !s.focus_rail_filter.text.trim().is_empty() {
        return heading;
    }
    heading
        .role("button")
        .label(if s.terminal_list.snoozed_open {
            "Fold Snoozed"
        } else {
            "Show Snoozed"
        })
        .hover(tint(0.06))
        .radius(6.)
        .cursor(Cursor::Pointer)
        .center_y()
        .preserve_focus_on_press(true)
        .on_press(|s: &mut Workspace, tx: &mut Tx| {
            s.terminal_list.snoozed_open = !s.terminal_list.snoozed_open;
            // Wake now must already be under the pointer as the section opens.
            tx.instant();
        })
        .child(el().grow(1.))
        .child(glyph(
            if s.terminal_list.snoozed_open {
                &STEP_DOWN
            } else {
                &RIGHT
            },
            14.,
            rgb(muted_on_rail()),
        ))
}

fn subtitle_el(subtitle: &Subtitle, row_key: &str) -> El {
    match subtitle {
        Subtitle::Prefixed {
            prefix,
            prefix_color,
            summary,
        } => {
            let full = match summary {
                Some(sum) => format!("{prefix}  {sum}"),
                None => prefix.clone(),
            };
            text(full.clone())
                .key(format!("focus-subtitle:{row_key}"))
                .w_full()
                .font(ui(11.5))
                .color(rgb(muted_on_rail()))
                .spans([Span::new(0, prefix.len())
                    .weight(500.)
                    .color(rgb(*prefix_color))])
                .wrap()
                .max_lines(2)
                .help_when_truncated(full)
        }
        Subtitle::Plain(line) => text(line.clone())
            .key(format!("focus-subtitle:{row_key}"))
            .w_full()
            .font(ui(11.5))
            .color(rgb(muted_on_rail()))
            .truncate()
            .help_when_truncated(line.clone()),
    }
}

fn rail_row(s: &Workspace, item: RailRow, first_active: &mut bool) -> El {
    let row_key = item.row_key.clone();
    let hovered = s.hovered_rail_row.as_deref() == Some(row_key.as_str());
    let is_pinned = item.pinned.is_some();
    let title_color = if item.active {
        ink()
    } else if item.quiet {
        palette().list.muted
    } else if item.connected || item.pinned.is_some() {
        palette().list.ink
    } else {
        palette().stale_on_rail
    };

    let icon = el()
        .key(format!("focus-icon:{row_key}"))
        .size(ICON_SLOT, ICON_SLOT)
        .min_w(ICON_SLOT)
        .center()
        .child(project_icons::editable_mark(
            s,
            &item.project_key,
            PROJECT_TILE,
        ));

    let wake = match (&item.snooze, &item.target) {
        (Some(Snooze::Wake(label)), Some((host, session, window))) => {
            Some(super::snooze::wake_line(*host, session, window, label, false).w_full())
        }
        _ => None,
    };
    let title = text(item.title.clone())
        .key(format!("focus-title:{row_key}"))
        .font(medium(12.5))
        .color(rgb(title_color))
        .grow(1.)
        .shrink()
        .min_w(0.)
        .help_when_truncated(item.title.clone());
    let title = if wake.is_some() {
        title.truncate()
    } else {
        title.wrap().max_lines(2)
    };

    let line1 = row()
        .key(format!("focus-line1:{row_key}"))
        .w_full()
        .center_y()
        .gap(LINE1_GAP)
        .child(icon)
        .child(title);

    let (machine_icon, machine_label) = host_meta(s, &item);
    let machine = glyph(machine_icon, 12., rgb(muted_on_rail()))
        .key(format!("focus-machine:{row_key}"))
        .help(machine_label.to_owned());
    // Snoozed tabs use the end of the title line for the machine or pin.
    let mut meta = if wake.is_some() {
        let slot = el().size(22., ICON_SLOT).center();
        if hovered { slot } else { slot.child(machine) }
    } else {
        let mut line = row()
            .key(format!("focus-line3:{row_key}"))
            .w_full()
            .h(LINE3_HEIGHT)
            .center_y()
            .gap(META_GAP)
            .child(machine);
        if !item.age_text.is_empty() {
            line = line.child(
                text(item.age_text.clone())
                    .key(format!("focus-age:{row_key}"))
                    .font(ui(10.5).features("'tnum' 1"))
                    .color(rgb(muted_on_rail())),
            );
        }
        line = line.child(el().grow(1.));
        if hovered
            && matches!(item.snooze, Some(Snooze::Clock))
            && let Some((host, session, window)) = &item.target
        {
            line = line.child(
                super::snooze::clock(*host, session, window, muted_on_rail()).size(22., 22.),
            );
        }
        line
    };
    if hovered && (is_pinned || item.target.is_some()) {
        let pin_action = item.pinned.clone();
        let target_action = item.target.clone();
        let pin_label = if is_pinned { "Unpin tab" } else { "Pin tab" };
        let pin_tint = if is_pinned {
            palette().accent_on_list
        } else {
            muted_on_rail()
        };
        meta = meta.child(
            el().key(format!("focus-pin:{row_key}"))
                .role("button")
                .label(pin_label)
                .help(pin_label)
                .size(22., LINE3_HEIGHT)
                .center()
                .radius(4.5)
                .hover(tint(0.10))
                .press(tint(0.14))
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.hovered_rail_row = None;
                    if let Some(pin) = &pin_action {
                        s.unpin_in_rail(pin);
                    } else if let Some((host, session, window)) = &target_action
                        && let Some(target) = s.tab_target(*host, session, window)
                    {
                        s.toggle_pin_in_rail(&target);
                    }
                    tx.blur();
                })
                .child(glyph(&PROJECT_PIN, 12., rgb(pin_tint))),
        );
    }

    let nav_pin = item.pinned.clone();
    let nav_target = item.target.clone();
    let is_active = item.active;
    let hover_key = row_key.clone();
    let mut e = col()
        .key(format!("focus-row:{row_key}"))
        .role("tab")
        .focus_selected(item.active)
        .label(item.title.clone())
        .w_full()
        .px(6.)
        .py(6.)
        .gap(3.)
        .radius(8.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_hover_change(move |s: &mut Workspace, inside, _| {
            if inside {
                s.hovered_rail_row = Some(hover_key.clone());
            } else if s.hovered_rail_row.as_deref() == Some(hover_key.as_str()) {
                s.hovered_rail_row = None;
            }
        })
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            open_rail_row(s, nav_pin.as_ref(), nav_target.as_ref(), is_active, tx);
            if s.question_card.is_open() {
                return;
            }
            if !s.is_quick_preview_open() {
                tx.blur();
            }
        });

    let asks = item
        .target
        .as_ref()
        .and_then(|(host, _, window)| super::question_card::row_fill(s, *host, window));
    if let Some(fill) = asks {
        e = e.fill(fill);
    } else if item.active {
        let fill = if !*first_active {
            *first_active = true;
            current_fill("focus-rail-current")
        } else {
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(8.)
                .continuous_corners()
                .fill(tint(0.10))
                .border(1., border_strong())
                .inert()
        };
        e = e.child(fill);
    } else {
        e = e.hover(tint(if item.connected { 0.06 } else { 0.05 }));
    }

    if let Some((host, session, window)) = item.target {
        if s.tab_targeted(host, &window) {
            e = e.child(super::tabs::target_ring(&window, 8.));
        }
        e = e.on_secondary_press(move |s: &mut Workspace, p, _| {
            s.tab_menu(host, &session, &window, (p.x, p.y))
        });
    }
    if let Some(wake) = wake {
        e.child(line1.child(meta)).child(wake)
    } else {
        e.child(line1)
            .child(subtitle_el(&item.subtitle, &row_key))
            .child(meta)
    }
}

/// [`list`] for the sidebar as it was last laid out.
pub(super) fn docked(s: &Workspace, cx: &rune::Cx<Workspace>) -> (El, Option<El>) {
    // Leave a full multiline row, the overflow hint and the gap above Snoozed.
    let dock = cx
        .layout_size("focus-body")
        .zip(cx.layout_size("focus-section:snoozed"))
        .is_none_or(|([_, room], [_, height])| room - height >= 104. + 32. + 8.);
    list(s, Instant::now(), dock)
}

/// The scrolling list and, when it fits, a separate Snoozed section below it.
pub(super) fn list(s: &Workspace, now: Instant, dock_snoozed: bool) -> (El, Option<El>) {
    let sections = collect_sections(s, now);
    let mut content = col().key("sidebar-content").px(4.).gap(2.);
    if sections.is_empty() {
        let empty_text = if s.focus_rail_filter.text.trim().is_empty() {
            "No sessions yet"
        } else {
            "No matching sessions"
        };
        content = content.child(
            row().px(8.).py(12.).child(
                text(empty_text)
                    .key("focus-rail-empty")
                    .font(ui(12.))
                    .color(rgb(muted_on_rail())),
            ),
        );
    }

    let mut first_active = false;
    let total = sections.len();
    for (idx, (section, rows)) in sections.into_iter().enumerate() {
        let foot = dock_snoozed
            && section == RailSection::Snoozed
            && s.focus_rail_filter.text.trim().is_empty();
        if section == RailSection::Working && idx > 0 {
            content = content.child(
                el().key("focus-rail-working-divider")
                    .h(1.)
                    .mx(6.)
                    .my(6.)
                    .fill(border_subtle())
                    .inert(),
            );
        } else if idx > 0 && !foot {
            content = content.child(el().h(6.).inert());
        }
        let mut group = col()
            .key(format!("focus-section:{}", section.key()))
            .gap(2.)
            .child(section_heading(s, section));
        for item in rows {
            group = group.child(rail_row(s, item, &mut first_active));
        }
        if idx + 1 == total {
            group = group.pb(8.);
        }
        if foot {
            return (content, Some(group));
        }
        content = content.child(group);
    }
    (content, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_rune::chrome_theme::BUILTINS;
    use rex_rune::settings::ChromeTheme;

    #[test]
    fn done_prefix_color_uses_midnight_sky_and_holds_contrast() {
        let midnight = palette_of(&ChromeTheme::from_id("midnight"));
        assert_eq!(
            done_prefix_for(midnight.surface_rail, midnight.dark),
            0x7cc4ff
        );
        for builtin in BUILTINS {
            let p = palette_of(&ChromeTheme::from_id(builtin.id));
            let c = done_prefix_for(p.surface_rail, p.dark);
            assert!(
                contrast(c, p.surface_rail) >= 4.5,
                "{}: {:06x} on {:06x}",
                builtin.id,
                c,
                p.surface_rail
            );
        }
    }
}
