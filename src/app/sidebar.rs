//! The optional sidebar. Ctrl K searches sessions or, in By state, terminals.
mod filters;
pub(super) use filters::Filter;

use super::{
    activity::{
        progress_bar, tab_activity, tab_name, tab_programs, tab_progress, tab_word_with_working,
    },
    keycaps,
    panel::Intent,
    panes::divider_handle,
    tab_icons,
    tabs::{TabAction, muted_mark, number_digits, tab_number, target_ring},
    terminal_list::Group,
    terminals::Section,
    theme::*,
    widgets::{SESSION_TILE, chrome_button, chrome_button_in, glyph, program_tile},
    workspace::Workspace,
};
use rex_rune::{
    connection::{HostCommand, perform::sanitize_text},
    settings::{HostFilter, interface::SidebarMode},
};
use rune::{
    Cursor, Cx, Edge, El, GrowthSpec, PointerButton, ScrollPos, ScrollSpec, Transition, Tx, col,
    el, row, text,
};

const HOST_ROW: f32 = 28.;
const SESSION_ROW: f32 = 32.;
const NOTE_ROW: f32 = 28.;
const GROUP_GAP: f32 = 12.;
const TAB_INDENT: f32 = 14.;

/// Keep the rail docked even at 640 pt, leaving 440 pt for the canvas.
/// A temporary width constraint never overwrites the saved preference.
fn max_width(s: &Workspace) -> f32 {
    (s.viewport[0] / s.ui_scale() - 440.).max(200.)
}

pub(super) fn width(s: &Workspace) -> f32 {
    s.sidebar.width().min(max_width(s))
}

impl Workspace {
    /// Pane rectangles are computed before Rune reports the new flex layout. Apply the
    /// sidebar inset to the last measured row now so splits never use the previous width.
    pub(super) fn layout_sidebar(&mut self) {
        let [x, y, w, h] = self.slots.area;
        let left = if self.sidebar.is_open() {
            width(self)
        } else {
            0.
        };
        if w > 0. && x != left {
            self.on_workspace_layout([left, y, (x + w - left).max(0.), h]);
        }
    }
}

/// A host heads its sessions.
pub(super) fn host_header(s: &Workspace, index: usize) -> El {
    let config = &s.settings.hosts[index];
    let model = &s.hosts[index].model;
    let connected = model.connected;
    let collapsed = config.collapsed;
    // A first launch's host is not yet expected to connect: no failure words on it.
    let first_run = index == s.active && s.first_run();
    let tone = rgb(if index == s.active && connected {
        ink()
    } else {
        muted_on_rail()
    });
    // Keep exactly one creation path in an empty group. A collapsed group has no inline
    // New session row.
    let action = if first_run {
        None
    } else if !connected {
        Some(
            row()
                .key(format!("retry-host:{index}"))
                .role("button")
                .label(format!("Retry connection to {}", config.label))
                .help(model.status.clone())
                .h(24.)
                .px(6.)
                .center()
                .radius(6.)
                .fill(rgb(warning()).alpha(0.08))
                .hover(tint(0.06))
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.clear_focus_history_walk();
                    s.send(index, HostCommand::Reconnect);
                    tx.blur();
                })
                .child(text("Retry").font(medium(11.5)).color(rgb(ink()))),
        )
    } else if collapsed || !model.sessions.is_empty() {
        let label = format!("New session on {}", config.label);
        Some(chrome_button_in(
            format!("host-new-session:{index}"),
            &PLUS,
            &label,
            &label,
            28.,
            rgb(muted_on_rail()),
            move |s, tx| s.create_session(index, None, tx),
        ))
    } else {
        None
    };
    let summary = if first_run {
        None
    } else if !connected {
        Some(
            text("Offline")
                .key(format!("host-offline:{index}"))
                .font(medium(10.5))
                .color(rgb(palette().warning_on_chip)),
        )
    } else if collapsed {
        s.collapsed_word(index).map(|(word, color, tab)| {
            text(word.to_string())
                .key(format!("host-word:{index}"))
                .label(format!("{word}: {tab}"))
                .help(tab)
                .font(medium(10.5))
                .color(rgb(activity_ink(color, muted_on_rail())))
        })
    } else {
        None
    };
    let count_margin = if summary.is_some() { 2. } else { 0. };
    row()
        .key(format!("host:{index}"))
        .h(HOST_ROW)
        .gap(4.)
        .center_y()
        .on_secondary_press(move |s: &mut Workspace, p, _| s.host_menu(index, (p.x, p.y)))
        .child(
            el().key(format!("host-disclosure:{index}"))
                .role("button")
                .label(if config.collapsed {
                    "Expand host"
                } else {
                    "Collapse host"
                })
                .size(28., 28.)
                .center()
                .radius(6.)
                .hover(tint(0.06))
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .help(if config.collapsed {
                    "Expand host"
                } else {
                    "Collapse host"
                })
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.clear_focus_history_walk();
                    s.settings.hosts[index].collapsed = !s.settings.hosts[index].collapsed;
                    s.save();
                    tx.blur();
                })
                .child(glyph(
                    if config.collapsed { &RIGHT } else { &CHEVRON },
                    13.,
                    rgb(muted_on_rail()),
                )),
        )
        .child(
            row()
                .key(format!("host-label:{index}"))
                .role("button")
                .label(config.label.clone())
                .grow(1.)
                .shrink()
                .min_w(0.)
                .h_full()
                .gap(4.)
                .center_y()
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.activate_host(index, tx);
                    tx.blur();
                })
                .child(host_glyph(
                    s,
                    format!("sidebar-host-icon:{index}"),
                    &config.endpoint,
                    palette().surface_rail,
                ))
                .child(
                    text(config.label.clone())
                        .font(label_caps())
                        .text_case(rune::TextCase::Uppercase)
                        .color(tone)
                        .truncate()
                        .help_when_truncated(config.label.clone())
                        .grow(1.)
                        .min_w(0.)
                        .shrink(),
                ),
        )
        .children(summary)
        .children((connected && collapsed).then(|| {
            text(model.sessions.len().to_string())
                .key(format!("host-count:{index}"))
                .ml(count_margin)
                .label(count_words(model.sessions.len(), "session"))
                .font(medium(10.5))
                .color(rgb(muted_on_rail()))
        }))
        .children(action)
}

/// The sidebar's Workspaces header: its glyph and caps, and New workspace.
fn workspaces_header(empty: bool) -> El {
    row()
        .key("workspaces-header")
        .h(HOST_ROW)
        .gap(4.)
        .center_y()
        .child(el().size(28., 28.).center().child(glyph(
            &WORKSPACE_GRID,
            13.,
            rgb(muted_on_rail()),
        )))
        .child(
            text("Workspaces")
                .font(label_caps())
                .text_case(rune::TextCase::Uppercase)
                .color(rgb(muted_on_rail()))
                .truncate()
                .grow(1.)
                .shrink(),
        )
        .children((!empty).then(|| {
            chrome_button("workspace-new", &PLUS, "New workspace", 28., |s, tx| {
                s.new_workspace(tx)
            })
        }))
}

/// With no workspaces yet, the way to make one, as a host with no sessions offers one.
fn new_workspace_row() -> El {
    row()
        .key("workspace-new-row")
        .role("button")
        .label("New workspace")
        .h(SESSION_ROW)
        .px(10.)
        .gap(10.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .fill(tint(0.04))
        .hover(tint(0.08))
        .press(tint(0.12))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(|s: &mut Workspace, tx: &mut Tx| {
            s.new_workspace(tx);
            tx.blur();
        })
        .child(glyph(&PLUS, 14., rgb(palette().accent_on_list)))
        .child(
            text("New workspace")
                .font(medium(12.5))
                .color(rgb(palette().accent_on_list))
                .truncate(),
        )
}

/// How many slots of workspace `ws` show something: the open one as it is now.
fn workspace_slots(s: &Workspace, ws: &rex_rune::settings::workspaces::SavedWorkspace) -> usize {
    if s.slots.workspace_id() == Some(ws.id.as_str()) {
        s.slots
            .leaves
            .iter()
            .filter(|slot| slot.session.is_some() || slot.saved.is_some())
            .count()
    } else {
        ws.slot_count()
    }
}

fn workspace_row(s: &Workspace, ws: &rex_rune::settings::workspaces::SavedWorkspace) -> El {
    use super::{panel::PanelKind, slots::WorkspaceAction};
    let open = s.slots.workspace_id() == Some(ws.id.as_str());
    let count = workspace_slots(s, ws);
    let targeted = s.panel.as_ref().is_some_and(|p| match &p.kind {
        PanelKind::WorkspaceRow(id) | PanelKind::DeleteWorkspace(id) => *id == ws.id,
        PanelKind::Form(super::panel::Form::RenameWorkspace(id)) => *id == ws.id,
        _ => false,
    });
    let (go, rename, menu) = (ws.id.clone(), ws.id.clone(), ws.id.clone());
    let mut e = row()
        .key(format!("workspace-row:{}", ws.id))
        .role("button")
        .label(if open {
            format!("{} (current)", ws.name)
        } else {
            ws.name.clone()
        })
        .h(SESSION_ROW)
        .px(10.)
        .gap(10.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            s.perform(Intent::WorkspaceRow(go.clone(), WorkspaceAction::Open), tx);
            tx.blur();
        })
        .on_double_press(move |s: &mut Workspace, tx: &mut Tx| {
            s.perform(
                Intent::WorkspaceRow(rename.clone(), WorkspaceAction::Rename),
                tx,
            );
        })
        .on_secondary_press(move |s: &mut Workspace, p, _| {
            s.open_workspace_row_menu(&menu, (p.x, p.y))
        });
    if open && !targeted {
        e = e.child(current_fill("workspace-current"));
    } else if !targeted {
        e = e.hover(tint(0.05));
    }
    e = e
        .child(glyph(
            &WORKSPACE_GRID,
            14.,
            rgb(if open { ink() } else { muted_on_rail() }),
        ))
        .child(
            text(ws.name.clone())
                .font(if open { medium(13.) } else { ui(13.) })
                .color(rgb(if open { ink() } else { muted_on_rail() }))
                .truncate()
                .help_when_truncated(ws.name.clone())
                .grow(1.)
                .shrink(),
        );
    if count > 0 {
        e = e.child(
            text(count.to_string())
                .key(format!("workspace-count:{}", ws.id))
                .label(super::slots::workspaces::slot_count_words(count).to_lowercase())
                .font(medium(10.5))
                .color(rgb(muted_on_rail())),
        );
    }
    if targeted {
        e = e.child(
            el().key(format!("workspace-target:{}", ws.id))
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(8.)
                .continuous_corners()
                .border(1.5, rgb(accent()))
                .inert()
                .motion(STILL),
        );
    }
    e
}

/// The raised fill of the row on screen, which moves from row to row.
pub(super) fn current_fill(id: &'static str) -> El {
    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .radius(8.)
        .continuous_corners()
        .key(id)
        .fill(tint(0.10))
        .border(1., border_strong())
        .inert()
        .matched(id)
        .matched_in_place()
        .transition(no_presence())
        .motion(chrome_motion())
}

/// The Workspaces group at the top of the list.
fn workspaces_group(s: &Workspace) -> El {
    let mut group = col()
        .key("group:workspaces")
        .gap(2.)
        .child(workspaces_header(s.settings.workspaces.is_empty()));
    if s.settings.workspaces.is_empty() {
        group = group.child(new_workspace_row());
    }
    for ws in &s.settings.workspaces {
        group = group.child(workspace_row(s, ws));
    }
    group.pb(GROUP_GAP).child(
        el().key("workspaces-separator")
            .h(1.)
            .mx(4.)
            .mt(GROUP_GAP - 2.)
            .fill(border_subtle())
            .inert(),
    )
}

fn session_row(s: &Workspace, index: usize, id: &str, label: &str) -> El {
    use super::drag::{self, Cue, Item};
    let host = &s.hosts[index];
    // In a workspace, the workspace is what is on screen; a session one of its slots shows
    // is named in ink.
    let selected =
        !s.slots.in_workspace() && index == s.active && host.model.selected.as_deref() == Some(id);
    let secondary = if host.model.connected || selected {
        muted_on_rail()
    } else {
        palette().stale_on_rail
    };
    let in_slot = s.slots.in_workspace()
        && s.slots
            .leaves
            .iter()
            .any(|slot| slot.host == host.id && slot.session.as_deref() == Some(id));
    // A count earns its place only when it says something: a session has one tab unless
    // told otherwise.
    let count = host
        .model
        .views
        .get(id)
        .map(|v| v.windows.len())
        .filter(|count| *count > 1);
    let target = id.to_owned();
    let menu_id = id.to_owned();
    // The session a session menu, its rename form or its close confirm acts on.
    let targeted = s
        .panel
        .as_ref()
        .and_then(|p| p.session.as_ref())
        .is_some_and(|t| t.host == index && t.session == id);
    let transfer = matches!(&s.rearrange.cue, Some(Cue::Transfer { host: to, session })
        if *to == host.id && session == id);
    let mut e = row()
        .key(format!("session:{index}:{id}"))
        .role("button")
        .label(if selected {
            format!("{label} (current)")
        } else {
            label.to_owned()
        })
        .h(if s.settings.vertical_tabs {
            24.
        } else {
            SESSION_ROW
        })
        .px(10.)
        .gap(10.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            if s.open_question_of(index, &target, tx) {
                return;
            }
            s.leave_for_server(tx);
            s.select(index, target.clone(), tx);
            tx.blur();
        })
        .on_secondary_press(move |s: &mut Workspace, p, _| {
            s.session_menu(index, menu_id.clone(), (p.x, p.y))
        });
    if transfer {
        e = e.fill(rgb(accent()).alpha(0.10)).motion(STILL);
    } else if let Some(fill) = super::question_card::session_fill(s, index, id) {
        e = e.fill(fill);
    } else if !targeted {
        e = if selected && !s.settings.vertical_tabs {
            e.child(current_fill("sidebar-current"))
        } else {
            e.hover(tint(0.05))
        };
    }
    e = e
        .children((!s.settings.vertical_tabs).then(|| {
            program_tile(s.session_icon(index, id), SESSION_TILE).opacity(if host.model.connected {
                1.
            } else {
                0.65
            })
        }))
        .child(
            text(label.to_owned())
                .font(if s.settings.vertical_tabs {
                    medium(11.)
                } else if selected {
                    medium(13.)
                } else {
                    ui(13.)
                })
                .color(rgb(
                    if host.model.connected && !s.settings.vertical_tabs && (selected || in_slot) {
                        ink()
                    } else {
                        secondary
                    },
                ))
                .truncate()
                // On the name itself: a tooltip shows only for the text that was cut, and
                // a word beside the name leaves it less room.
                .help_when_truncated(format!("{} · {label}", s.settings.hosts[index].label))
                .grow(1.)
                .shrink(),
        );
    // A session on screen speaks through its tabs, and so does one whose tabs are listed
    // under it; any other says the most pressing thing one of its tabs would.
    if !selected
        && !transfer
        && !s.settings.vertical_tabs
        && let Some((word, tone, tab)) = s.session_word(index, id)
    {
        e = e.child(
            text(word.to_string())
                .key(format!("session-word:{index}:{id}"))
                .label(format!("{word}: {tab}"))
                .help(tab)
                .font(medium(10.5))
                .color(rgb(activity_ink(tone, muted_on_rail()))),
        );
    }
    if let Some(count) = count {
        e = e.child(
            text(count.to_string())
                .key(format!("session-count:{index}:{id}"))
                .label(format!("{count} tabs"))
                .font(medium(10.5))
                .color(rgb(secondary)),
        );
    }
    if transfer {
        e = e.child(
            row()
                .key(format!("session-move:{index}:{id}"))
                .h(18.)
                .px(6.)
                .center()
                .radius(6.)
                .fill(rgb(accent()))
                .inert()
                .child(text("Move").font(medium(10.5)).color(rgb(on_accent()))),
        );
    }
    if targeted || transfer {
        // An overlay, so the outline never shifts the row; above the selected fill.
        e = e.child(
            el().key(format!("session-target:{index}:{id}"))
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(8.)
                .continuous_corners()
                .border(1.5, rgb(accent()))
                .inert()
                .motion(STILL),
        );
    }
    let item = Item::Session(host.id, id.to_owned());
    if s.rearrange.dimmed(&item) {
        e = e.opacity(drag::DIM);
    }
    drag::attach(s.rearrange.measure_item(e, item.clone()), item)
}

fn window_row(
    s: &Workspace,
    index: usize,
    session: &str,
    tab: &rexrs::api::session::Window,
    number: Option<(usize, usize)>,
) -> El {
    use super::drag::{self, Item, Rail};
    let Some(id) = tab.window_id.as_deref() else {
        return el();
    };
    let model = &s.hosts[index].model;
    let host_id = s.hosts[index].id;
    // In a workspace no tab row is the one on screen; those its slots show are in ink.
    let active = !s.slots.in_workspace()
        && index == s.active
        && model.selected.as_deref() == Some(session)
        && model.is_active_window(session, id);
    let in_slot = s.slots.in_workspace()
        && s.slots.leaves.iter().any(|slot| {
            slot.host == host_id
                && slot.session.as_deref() == Some(session)
                && s.slot_ctx(Some(slot.id))
                    .and_then(|cx| cx.window)
                    .and_then(|w| w.window_id.as_deref())
                    == Some(id)
        });
    let activity = tab_activity(model, tab);
    let label = tab_name(model, tab, s.generated_titles());
    let (target_session, target_window) = (session.to_owned(), id.to_owned());
    let (rename_session, rename_window) = (session.to_owned(), id.to_owned());
    let (menu_session, menu_window) = (session.to_owned(), id.to_owned());
    let shown = s.tab_activity_shown(index, id);
    let quiet = s.tab_muted(index, id);
    let working = shown && model.connected && s.settings.notifications.show_working_in_tabs;
    let word = shown
        .then(|| {
            tab_word_with_working(
                &activity,
                s.unseen_on(index, id),
                s.bell_on(index, id),
                working,
            )
        })
        .flatten();
    let mut row = row()
        .key(format!("sidebar-tab:{index}:{session}:{id}"))
        .role("tab")
        .focus_selected(active)
        .label(match (&word, quiet) {
            (Some((word, _)), _) => format!("{label} · {word}"),
            (None, true) => format!("{label} · Muted"),
            (None, false) => label.clone(),
        })
        .h(32.)
        .ml(TAB_INDENT)
        .pl(10.)
        .pr(8.)
        .gap(8.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .help_when_truncated(label.clone())
        .tab_index(-1)
        .pointer_buttons([PointerButton::Middle])
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            // Middle-click closes, behind the same confirmation as Close tab.
            if tx.button() == PointerButton::Middle {
                if let Some(target) = s.tab_target(index, &target_session, &target_window) {
                    s.perform(Intent::Window(target, TabAction::Close), tx);
                }
            } else if !s.open_question_at(index, &target_session, &target_window, tx) {
                s.leave_for_server(tx);
                s.select_window(index, target_session.clone(), target_window.clone(), tx);
                tx.blur();
            }
        })
        .on_double_press(move |s: &mut Workspace, tx: &mut Tx| {
            if let Some(target) = s.tab_target(index, &rename_session, &rename_window) {
                s.perform(Intent::Window(target, TabAction::Rename), tx);
            }
        })
        .on_secondary_press(move |s: &mut Workspace, p, _| {
            s.tab_menu(index, &menu_session, &menu_window, (p.x, p.y))
        });
    let targeted = s.tab_targeted(index, id);
    row = if targeted {
        row
    } else if let Some(fill) = super::question_card::row_fill(s, index, id) {
        row.fill(fill)
    } else if active {
        row.child(current_fill("sidebar-current"))
    } else {
        row.hover(tint(if model.connected { 0.06 } else { 0.05 }))
    };
    if let Some((position, digits)) = number {
        row = row.child(tab_number(
            format!("sidebar-tab-number:{index}:{session}:{id}"),
            position,
            Some(digits),
        ));
    }
    // First tighten spacing around a large icon set. Keep a reported word
    // whole even with numbers, five program icons and a 200 pt rail.
    let mut icons = tab_icons::icons_of(
        &tab_programs(model, tab),
        s.settings.interface.tab_icon_count,
    );
    let mark = word
        .as_ref()
        .map(|(word, _)| rune::text::measure(word, &[], medium(10.5), None).0)
        .or(quiet.then_some(14.));
    let numbers = number.map_or(0., |(_, digits)| super::tabs::number_width(digits) + 8.);
    let room = width(s) - 16. - TAB_INDENT - numbers - mark.map_or(0., |w| w + 8.);
    if room < 18. + tab_icons::leading_width(icons.len()) + 20. {
        row = row.px(4.).gap(2.);
        icons.truncate(((room - 8.) / 17.) as usize);
    }
    let secondary = if model.connected || active {
        muted_on_rail()
    } else {
        palette().stale_on_rail
    };
    row = tab_icons::append(
        row,
        &format!("sidebar-tab-icon:{index}:{session}:{id}"),
        &icons,
        active,
        &s.settings.interface,
        if model.connected { 1. } else { 0.65 },
    )
    .child(
        text(label)
            .key(format!("sidebar-tab-name:{index}:{session}:{id}"))
            .font(if active { medium(12.5) } else { ui(12.5) })
            .color(rgb(if model.connected && (active || in_slot) {
                ink()
            } else {
                secondary
            }))
            .truncate()
            .grow(1.)
            .min_w(0.),
    );
    if let Some((word, tone)) = word {
        row = row.child(text(word).font(medium(10.5)).color(rgb(if model.connected {
            activity_ink(tone, muted_on_rail())
        } else {
            secondary
        })));
    }
    if quiet {
        row = row.child(muted_mark(id));
    }
    if shown && let Some(progress) = tab_progress(&activity) {
        row = row.child(progress_bar(format!("tab-progress:{id}"), progress, 10.));
    }
    if targeted {
        row = row.child(target_ring(id, 8.));
    }
    let item = Item::Tab(
        Rail::Sidebar,
        s.hosts[index].id,
        session.to_owned(),
        id.to_owned(),
    );
    if s.rearrange.dimmed(&item) {
        row = row.opacity(drag::DIM);
    }
    drag::attach(s.rearrange.measure_item(row, item.clone()), item)
}

fn note(text_: &str, color: u32) -> El {
    row().h(NOTE_ROW).px(12.).center_y().child(
        text(text_.to_owned())
            .font(ui(12.5))
            .color(rgb(color))
            .truncate(),
    )
}

fn new_session(s: &Workspace, index: usize) -> El {
    let help = format!("New session on {}", s.settings.hosts[index].label);
    row()
        .key(format!("new-session-on:{index}"))
        .role("button")
        .label(help.clone())
        .help(help)
        .h(SESSION_ROW)
        .px(10.)
        .gap(10.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .fill(tint(0.04))
        .hover(tint(0.08))
        .press(tint(0.12))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            s.perform(Intent::CreateOn(index, None), tx);
            tx.blur();
        })
        .child(glyph(&PLUS, 14., rgb(palette().accent_on_list)))
        .child(
            text("New session")
                .font(medium(12.5))
                .color(rgb(palette().accent_on_list))
                .truncate(),
        )
}

/// The chip that finds a session, or a terminal where the sidebar lists those. Its shortcut shows only while it fits, so the words stay whole
/// in a narrow sidebar: the keycaps are the first thing to go.
fn session_search(s: &Workspace, width: f32) -> El {
    let label = if s.searches_terminals() {
        "Find a terminal"
    } else {
        "Find a session"
    };
    let chords = s.shortcut_chords("session.switch", &serde_json::Value::Null);
    // The chip's padding and gaps, the glyph, and the words.
    let prose = 20. + 14. + 8. + rune::text::measure(label, &[], ui(12.5), None).0;
    let fit = !chords.is_empty() && prose + 8. + keycaps::width(&chords) <= width;
    let mut find = chip(
        row()
            .key("session-search")
            .role("button")
            .label(label)
            .h(32.)
            .px(10.)
            .gap(8.)
            .center_y()
            .hover(tint(0.08))
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .on_press(|s: &mut Workspace, tx: &mut Tx| {
                s.switch_or_find();
                if let Some(panel) = s.panel.as_mut()
                    && matches!(panel.kind, super::panel::PanelKind::Picker(true))
                {
                    panel.anchor_to = Some("session-search".into());
                }
                tx.blur();
            })
            .child(glyph(&SEARCH, 14., rgb(muted_on_rail())))
            .child(
                text(label)
                    .font(ui(12.5))
                    .color(rgb(muted_on_rail()))
                    .truncate()
                    .grow(1.)
                    .shrink()
                    .min_w(0.),
            ),
    );
    if fit {
        find = find.child(keycaps::keycaps(&chords, false).key("session-search-keys"));
    }
    find
}

/// What the filter button says it filters by, in its label and tooltip.
fn host_filter_label(s: &Workspace) -> String {
    match &s.settings.sidebar_host_filter {
        HostFilter::All => "Filter hosts · All Hosts".to_owned(),
        HostFilter::Online => "Filter hosts · Online Hosts".to_owned(),
        HostFilter::Selected(set) => format!("Filter hosts · {} selected", set.len()),
    }
}

fn activity_eye(s: &Workspace) -> El {
    let active = s.activity_sidebar();
    let action = if active {
        "Show All Tabs"
    } else {
        "Show Activity"
    };
    let help = s.shortcut_help(action, super::actions::SIDEBAR_ACTIVITY_TOGGLE);
    let eye = chrome_button_in(
        "sidebar-activity-eye",
        &EYE,
        action,
        &help,
        28.,
        rgb(muted_on_rail()),
        |s, tx| s.toggle_sidebar_activity(tx),
    );
    if active {
        eye.fill(tint(0.13)).hover(tint(0.18))
    } else {
        eye
    }
}

/// The sidebar header's filter button. Quiet on the rail while at default and in
/// `ACCENT` while it narrows or regroups the list.
fn host_filter_button(s: &Workspace) -> El {
    let active = s.sidebar_filter_active();
    let label = if s.by_state() {
        let title = s.sidebar_filter_title();
        match &s.settings.sidebar_host_filter {
            HostFilter::All => title.to_owned(),
            HostFilter::Online => format!("{title} · Online Hosts"),
            HostFilter::Selected(set) => format!("{title} · {} selected", set.len()),
        }
    } else {
        host_filter_label(s)
    };
    let mut button = chip(
        row()
            .key("sidebar-host-filter")
            .role("button")
            .label(label.clone())
            .help(label)
            .size(32., 32.)
            .center()
            .radius(8.)
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .on_press(|s: &mut Workspace, tx: &mut Tx| s.open_host_filter(tx))
            .child(glyph(
                &FILTER,
                16.,
                rgb(if active {
                    filter_ink()
                } else {
                    muted_on_rail()
                }),
            )),
    );
    if active {
        button = button
            .fill(tint(0.10))
            .hover(tint(0.11))
            .border(1., rgb(filter_ink()).alpha(0.55));
    } else {
        button = button.hover(tint(0.08));
    }
    button
}

/// The quiet line that says how many hosts the filter hides. No dot, no warning: the hosts
/// are saved and reconnect in the background.
fn hidden_hosts_note(s: &Workspace, hidden: usize) -> El {
    let noun = if hidden == 1 { "host" } else { "hosts" };
    let word = match s.settings.sidebar_host_filter {
        HostFilter::Online => format!("{hidden} offline {noun} hidden"),
        _ => format!("{hidden} {noun} hidden"),
    };
    note(&word, muted_on_rail())
        .key("sidebar-hidden-hosts")
        .label(word)
}

fn sessions(s: &Workspace, mut list: El) -> (El, usize) {
    let mut hidden = 0;
    for (index, host) in s.hosts.iter().enumerate() {
        if !s.host_visible_in_sidebar(index) {
            hidden += 1;
            continue;
        }
        let config = &s.settings.hosts[index];
        let mut group = col()
            .key(format!("group:{index}"))
            .gap(2.)
            .child(host_header(s, index));
        if !config.collapsed {
            for (i, session) in host.model.sessions.iter().enumerate() {
                let id = &session.session_id;
                let mut heading = session_row(s, index, id, &sanitize_text(&session.label, 160));
                if i > 0 && s.settings.vertical_tabs {
                    heading = heading.mt(6.);
                }
                group = group.child(heading);
                if s.settings.vertical_tabs
                    && let Some(view) = host.model.views.get(id)
                    && view.windows.iter().any(|tab| tab.window_id.is_some())
                {
                    // One continuous guide, outside the measured tab hit areas.
                    let mut tabs = col().gap(2.).child(
                        el().key(format!("sidebar-guide:{index}:{id}"))
                            .pin(Some(10.), Some(0.), None, Some(0.))
                            .w(1.)
                            .fill(border_subtle())
                            .inert(),
                    );
                    let digits = number_digits(view.windows.len());
                    for (position, tab) in view.windows.iter().enumerate() {
                        if tab.window_id.is_some() {
                            let number = s
                                .settings
                                .interface
                                .tab_numbers
                                .then_some((position + 1, digits));
                            tabs = tabs.child(window_row(s, index, id, tab, number));
                        }
                    }
                    group = group.child(tabs);
                }
            }
            if host.model.sessions.is_empty() {
                if host.model.connected {
                    group = group.child(new_session(s, index));
                } else if !(index == s.active && s.first_run()) {
                    group = group.child(note("Waiting for connection…", muted_on_rail()));
                }
            }
        }
        list = list.child(group.pb(GROUP_GAP));
    }
    (list, hidden)
}

pub fn sidebar(s: &Workspace, cx: &mut Cx<Workspace>) -> El {
    let activity = s.activity_sidebar();
    if s.lists_by_state() {
        return by_state(s, cx);
    }
    let focus = !activity && s.settings.interface.sidebar_mode == SidebarMode::Focus;
    let width = width(s);
    let [inner, viewport] = cx.layout_size("sidebar-list").unwrap_or_default();
    let (list, snoozed, total) = if focus {
        // Leave a full multiline row, the overflow hint and the gap above Snoozed.
        let dock = cx
            .layout_size("focus-body")
            .zip(cx.layout_size("focus-section:snoozed"))
            .is_none_or(|([_, room], [_, height])| room - height >= 104. + 32. + 8.);
        let (list, snoozed) = super::focus_rail::list(s, std::time::Instant::now(), dock);
        (list, snoozed, None)
    } else {
        let mut list = col().key("sidebar-content").px(8.);
        if s.multi_server_enabled() {
            list = list.child(workspaces_group(s));
        }
        let (mut list, hidden, total) = if activity {
            let (list, hidden, panes) = super::activity_sidebar::list(
                s,
                list,
                cx.layout("sidebar-list").unwrap_or_default(),
            );
            (list, hidden, count_words(panes, "pane"))
        } else {
            let (list, hidden) = sessions(s, list);
            let total = s.hosts.iter().map(|h| h.model.sessions.len()).sum();
            (list, hidden, count_words(total, "session"))
        };
        if hidden > 0 {
            list = list.child(hidden_hosts_note(s, hidden).mb(GROUP_GAP));
        }
        (list, None, Some(total))
    };
    // Measure without the overflow hint so it can disappear when the list shrinks.
    let overflow = cx
        .layout_size("sidebar-content")
        .zip(cx.layout_size("sidebar-area"))
        .is_some_and(|([_, content], [_, available])| available > 0. && content > available + 1.);
    let fx = &s.sidebar_fx;
    let mut scroller = col()
        .key("sidebar-list")
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(12.)
        .child(list);
    if !focus {
        scroller = s
            .rearrange
            .measure_rail(scroller, super::drag::Rail::Sidebar);
    }
    if overflow {
        scroller =
            scroller.on_scroll_offset(fx.watch(inner, viewport, move |offset, max| {
                match (activity, offset < max - 1.) {
                    (true, true) => "More activity below".into(),
                    (true, false) => "Earlier activity above".into(),
                    (false, true) => "More sessions and hosts below".into(),
                    (false, false) => "Earlier sessions and hosts above".into(),
                }
            }));
    }
    let mut area = col().key("sidebar-area").grow(1.).min_h(0.).child(scroller);
    if overflow {
        area = area
            .child(fx.thumb_el().key("sidebar-thumb").inert())
            .child(fx.hint_with_ink(muted_on_rail()).mt(8.));
    }
    if focus {
        area = col()
            .key("focus-body")
            .grow(1.)
            .min_h(0.)
            .gap(8.)
            .child(area);
        if let Some(group) = snoozed {
            area = area.child(group.mx(4.).wheel_scrolls("sidebar-list"));
        }
    }
    let find = if focus {
        super::focus_rail::filter_field(s)
    } else if s.has_sidebar_filters() {
        // One host in the session sidebar keeps the quiet single-host default: no filter
        // button, no filter. Activity and multi-host sidebars share the header with the
        // filter button.
        let room = (width - 16.).max(0.);
        row()
            .mx(8.)
            .gap(6.)
            .center_y()
            .child(
                session_search(s, (room - 6. - 32.).max(0.))
                    .grow(1.)
                    .shrink()
                    .min_w(0.),
            )
            .child(host_filter_button(s))
    } else {
        session_search(s, (width - 16.).max(0.)).mx(8.)
    };
    let mut heading = row()
        .key("sidebar-heading")
        .h(30.)
        .px(8.)
        .gap(6.)
        .center_y();
    heading = if activity {
        heading
            .child(
                text("Activity")
                    .font(strong(13.))
                    .color(rgb(ink()))
                    .grow(1.),
            )
            .child(activity_eye(s))
    } else {
        let toggle_w = (width - 16. - 6. - 28.).max(80.);
        heading.child(super::focus_rail::mode_toggle(s, toggle_w))
    };
    let mut panel = panel()
        .pt(8.)
        .gap(8.)
        .child(heading.child(chrome_button(
            "new-session",
            &PLUS,
            "New session… · choose a host",
            28.,
            |s, tx| s.perform(Intent::ChooseHost(String::new()), tx),
        )))
        .child(find);
    if activity
        && !s.first_run()
        && let coverage = s.activity_coverage()
        && !coverage.is_empty()
    {
        panel = panel.child(
            text(coverage)
                .key("terminal-coverage")
                .mx(18.)
                .font(ui(11.))
                .color(rgb(muted_on_rail()))
                .wrap(),
        );
    }
    let mut footer = row()
        .key("sidebar-footer")
        .h(38.)
        .child(
            el().pin(Some(0.), Some(0.), Some(0.), None)
                .h(1.)
                .fill(border_subtle())
                .inert(),
        )
        .px(8.)
        .center_y()
        .justify_between()
        .child(
            row()
                .key("add-host")
                .role("button")
                .label("Add host")
                .h(28.)
                .px(8.)
                .gap(6.)
                .center_y()
                .radius(8.)
                .hover(tint(0.06))
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press(|s: &mut Workspace, tx: &mut Tx| s.perform(Intent::AddHost, tx))
                .child(glyph(&PLUS, 14., rgb(muted_on_rail())))
                .child(text("Add host").font(ui(12.)).color(rgb(muted_on_rail()))),
        );
    if let Some(total) = total {
        footer = footer.child(
            text(total)
                .key("sidebar-session-count")
                .font(ui(11.))
                .color(rgb(muted_on_rail()))
                .pr(6.),
        );
    }
    panel = panel.child(area).child(footer);
    frame(s, panel)
}

/// The sidebar's column inside its frame.
fn panel() -> El {
    col().w_full().grow(1.).min_h(0.)
}

/// The sidebar: the rail's fill, its width, and the line at its edge.
fn frame(s: &Workspace, panel: El) -> El {
    let p = palette();
    let mut rail = col()
        .key("sidebar")
        .w(width(s))
        .h_full()
        .motion(STILL)
        .transition(Transition::move_edge(Edge::Leading).springs(chrome_pair()));
    if s.background_opacity() >= 1. {
        rail = rail.fill(rgb(p.surface_rail));
    } else if p.surface_rail != p.ground {
        // Replace the translucent window ground with the sidebar's colour while keeping
        // the window's alpha intact (no double-blending).
        rail = rail.child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .fill(rgb(p.surface_rail))
                .blend_mode(rune::BlendMode::SrcAtop)
                .inert(),
        );
    }
    rail.child(panel).child(
        el().pin(None, Some(0.), Some(0.), Some(0.))
            .w(1.)
            .fill(border_subtle())
            .inert(),
    )
}

/// Rebuild only when the selected row crosses an edge of the visible strip.
/// Center inside that strip so neither sticky section can cover the target.
fn return_to_task(cx: &Cx<Workspace>, key: &str, name: &str, top: f32, bottom: f32) -> Option<El> {
    let origin = cx.layout_with("sidebar-list", |r| r[1])?;
    let above = cx.window_layout_with(key, move |r| {
        let center = r[1] + r[3] / 2. - origin;
        if center < top {
            Some(true)
        } else if center > bottom {
            Some(false)
        } else {
            None
        }
    })??;
    let center = cx.layout_with(key, |r| r[1] + r[3] / 2.)? - origin;
    let offset = (center - (top + bottom) / 2.).max(0.);
    let l = list_inks();
    let label = format!("Back to {name}");
    let button = row()
        .key("return-to-task")
        .h(30.)
        .radius(8.)
        .pl(4.5)
        .pr(8.)
        .gap(6.)
        .center_y()
        .role("button")
        .label(label.clone())
        .help(label.clone())
        .fill(rgb(l.rail))
        .border(1., rgb(l.guide))
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .wheel_scrolls("sidebar-list")
        .on_press(move |_: &mut Workspace, tx: &mut Tx| tx.scroll_to_y("sidebar-list", offset))
        .child(
            glyph(if above { &STEP_UP } else { &STEP_DOWN }, 16., rgb(l.sec))
                .group_color(rgb(l.ink)),
        )
        .child(
            text(label)
                .font(medium(12.))
                .color(rgb(l.ink))
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    Some(
        col()
            .pin(
                Some(0.),
                Some(if above { top } else { bottom - 42. }),
                Some(0.),
                None,
            )
            .h(42.)
            // The fixed header already leaves a gap below its last row.
            .pt(if above && top > 0. { 0. } else { 6. })
            .px(super::terminal_list::INSET)
            .fill(rgb(l.rail))
            .wheel_scrolls("sidebar-list")
            .preserve_focus_on_press(true)
            .on_press(|_: &mut Workspace| {})
            .child(button),
    )
}

/// Leave Snoozed at the foot. On overflow keep the two ends in sight
/// only while there is still space to scroll through the other sections.
fn by_state(s: &Workspace, cx: &mut Cx<Workspace>) -> El {
    use super::terminal_list::{ROW, SECTION_GAP, key, list};
    const FADE: f32 = 16.;
    const SOLID: f32 = 4.;
    const CLEAR: f32 = 10.;
    const FOLD: rune::Spring = rune::Spring::new(0.18, 0.);
    let sections = list(s, std::time::Instant::now(), cx);
    let l = list_inks();
    let width = width(s);
    let room = cx
        .layout_size("sidebar-body")
        .map_or(0., |[_, height]| height);
    let height = sections.iter().map(|d| d.height).sum::<f32>()
        + SECTION_GAP * sections.len().saturating_sub(1) as f32;
    let extra = (room - height).max(0.);
    let overflow = room > 0. && height > room + 0.5;
    let pinned = |section, available: f32| {
        sections
            .iter()
            .find(|d| d.section == section)
            .map(|d| d.height + SECTION_GAP)
            .filter(|h| overflow && available - h >= 2. * ROW + FADE)
            .unwrap_or_default()
    };
    let top = if sections.first().is_some_and(|d| d.section == Group::Pinned) {
        Group::Pinned
    } else {
        Group::Activity(Section::NeedsYou)
    };
    let above = pinned(top, room);
    let below = pinned(Group::Activity(Section::Snoozed), room - above);
    let mut content = col()
        .key("sidebar-content")
        .growth(GrowthSpec::default())
        .instant_entrances();
    let mut back = None;
    for (i, d) in sections.into_iter().enumerate() {
        let head = above > 0. && d.section == top;
        let foot = below > 0. && d.section == Group::Activity(Section::Snoozed);
        if overflow
            && !head
            && !foot
            && let Some((key, name)) = &d.current
        {
            back = return_to_task(cx, key, name, above, room - below - FADE);
        }
        let mut slot = col()
            .key(format!("terminal-slot:{}", key(d.section)))
            .fold_glide(FOLD)
            .fold_feather(0.);
        if head || foot {
            slot = slot
                .preserve_focus_on_press(true)
                .on_press(|_: &mut Workspace| {})
                .child(
                    el().key("cover")
                        .transition(super::theme::no_presence())
                        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                        .fill(rgb(l.rail))
                        .inert(),
                );
        }
        if head {
            slot = slot.sticky_top(0.).pb(SECTION_GAP).child(
                el().key("sidebar-fade-top")
                    .pin(Some(0.), None, Some(0.), Some(-FADE))
                    .h(FADE)
                    .gradient(rgb(l.rail), rgb(l.rail).alpha(0.))
                    .stuck_reveal(FADE)
                    .inert(),
            );
        } else if foot {
            slot = slot.sticky_bottom(0.).pt(SECTION_GAP).mt(FADE);
        } else {
            let mut gap = if i == 0 || (i == 1 && above > 0.) {
                0.
            } else {
                SECTION_GAP
            };
            if d.section == Group::Activity(Section::Snoozed) {
                gap += extra;
            }
            slot = slot.pt(gap);
        }
        content = content.child(slot.child(d.el));
    }
    if overflow && below == 0. {
        content = content.pb(FADE);
    }
    let mut list = col()
        .key("sidebar-list")
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(content);
    let mut body = col().key("sidebar-body").grow(1.).min_h(0.);
    // Fade out the scrolling rows above the foot.
    if overflow && room > 2. * CLEAR {
        let fade = col()
            .pin(Some(0.), Some(room - below - FADE), Some(0.), None)
            .h(FADE)
            .child(
                el().key("sidebar-fade")
                    .h(FADE - SOLID)
                    .gradient(rgb(l.rail).alpha(0.), rgb(l.rail))
                    .inert(),
            )
            // Where nothing of a row shows, a press is the fade's own, as between the rows of
            // a part that stays put.
            .child(
                el().key("sidebar-fade-floor")
                    .h(SOLID)
                    .fill(rgb(l.rail))
                    .preserve_focus_on_press(true)
                    .on_press(|_: &mut Workspace| {})
                    .wheel_scrolls("sidebar-list")
                    .a11y_hidden(),
            );
        let thumb = s.sidebar_fx.thumb.clone();
        let x = width - 3.;
        let shown = room - above - below;
        let track = shown - 2. * CLEAR;
        list = list.on_scroll_offset(move |p: ScrollPos| {
            let content = shown + p.max[1];
            let h = (track * shown / content.max(1.)).round().min(track);
            let y = track * p.offset[1] / content.max(1.);
            thumb.set([x, above + CLEAR + y, 2., h]);
        });
        body = body.child(list).child(fade).child(
            el().absolute(0., 0.)
                .size(2., 16.)
                .radius(1.)
                .fill(rgb(l.thumb))
                .live_rect(&s.sidebar_fx.thumb)
                .inert(),
        );
    } else {
        body = body.child(list);
    }
    if let Some(back) = back {
        body = body.child(back);
    }
    frame(
        s,
        panel()
            .py(10.)
            .child(body)
            .child(super::projects::server_buttons(s)),
    )
}

/// The sidebar's resize edge, in the gutter beside it.
pub fn sidebar_edge(s: &Workspace) -> El {
    divider_handle(
        el().key("sidebar-edge")
            .w(10.)
            .mx(-5.)
            .h_full()
            .motion(STILL)
            .transition(Transition::offset(-width(s), 0.).springs(chrome_pair())),
        true,
        s.sidebar_drag_start.is_some(),
        false,
    )
    .on_drag(|s: &mut Workspace, d, tx| {
        // Drag from the visible edge. Returning to a constrained edge
        // restores the full preference, even after a narrower preview.
        let saved = *s.sidebar_drag_start.get_or_insert(s.sidebar.width());
        let limit = max_width(s);
        let next = saved.min(limit) + d.dx / s.ui_scale();
        s.sidebar.drag_to(next.min(limit));
        // At minimum width even a leftward drag can leave the edge still.
        // Keep drag_to's collapse behavior, but don't save an invisible resize.
        if saved > limit && (next >= limit || s.sidebar.width() >= limit) {
            s.sidebar.set_width(saved);
        }
        s.layout_sidebar();
        tx.instant();
        if d.phase == rune::Phase::Up {
            s.sidebar_drag_start = None;
            s.save();
        }
    })
    .on_double_press(|s: &mut Workspace| {
        s.sidebar.reset_width();
        s.layout_sidebar();
        s.save();
    })
}

fn count_words(total: usize, noun: &str) -> String {
    format!("{total} {noun}{}", if total == 1 { "" } else { "s" })
}
