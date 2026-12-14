//! The optional sidebar. Ctrl K searches sessions or, in By state, terminals.
use super::{
    activity::{
        progress_bar, tab_activity, tab_name, tab_programs, tab_progress, tab_word_with_working,
    },
    keycaps,
    panel::Intent,
    panes::divider_handle,
    tab_icons,
    tabs::{TabAction, muted_mark, number_digits, tab_number, target_ring},
    terminals::Section,
    theme::*,
    widgets::{SESSION_TILE, chrome_button, chrome_button_in, glyph, program_tile},
    workspace::Workspace,
};
use rex_rune::{connection::HostCommand, settings::HostFilter};
use rune::{
    Cursor, Cx, Edge, El, GrowthSpec, PointerButton, ScrollPos, ScrollSpec, SpringPair, Transition,
    Tx, col, el, row, text,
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

/// A host heads its sessions, or has a terminal count in Machines.
pub(super) fn host_header(s: &Workspace, index: usize, terminals: Option<usize>) -> El {
    let config = &s.settings.hosts[index];
    let model = &s.hosts[index].model;
    let connected = model.connected;
    let collapsed = terminals.is_none() && config.collapsed;
    let tone = rgb(if index == s.active && connected {
        ink()
    } else {
        muted_on_rail()
    });
    // Keep exactly one creation path in an empty group. A collapsed group and
    // a machine in By state have no inline New session row.
    let action = if !connected {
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
    } else if collapsed || terminals.is_some() || !model.sessions.is_empty() {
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
    let summary = if !connected {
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
        .pl(if terminals.is_some() { 10. } else { 0. })
        .gap(4.)
        .center_y()
        .on_secondary_press(move |s: &mut Workspace, p, _| s.host_menu(index, (p.x, p.y)))
        .children(terminals.is_none().then(|| {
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
                ))
        }))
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
                    if terminals.is_some() {
                        text(config.label.clone()).font(ui(12.5))
                    } else {
                        text(config.label.clone())
                            .font(label_caps())
                            .text_case(rune::TextCase::Uppercase)
                    }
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
        .children(
            terminals
                .filter(|_| connected && !s.hosts[index].model.activity_reading)
                .map(|count| {
                    text(count.to_string())
                        .key(format!("machine-count:{index}"))
                        .label(count_words(count, "terminal"))
                        .font(medium(10.5))
                        .color(rgb(muted_on_rail()))
                }),
        )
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
        .transition(no_presence())
        .motion(SNAPPY)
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
            s.leave_for_server(tx);
            s.select(index, target.clone(), tx);
            tx.blur();
        })
        .on_secondary_press(move |s: &mut Workspace, p, _| {
            s.session_menu(index, menu_id.clone(), (p.x, p.y))
        });
    if transfer {
        e = e.fill(rgb(accent()).alpha(0.10)).motion(STILL);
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
            } else {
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
        s.settings.interface.tab_icon_color,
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

/// The Find a session chip. Its shortcut shows only while it fits, so the words stay whole
/// in a narrow sidebar: the keycaps are the first thing to go.
fn session_search(s: &Workspace, width: f32) -> El {
    let label = "Find a session";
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

/// The sidebar header's filter button. Quiet on the rail while the filter is All and in
/// `ACCENT` while it narrows the list.
fn host_filter_button(s: &Workspace) -> El {
    let active = !matches!(s.settings.sidebar_host_filter, HostFilter::All);
    let label = host_filter_label(s);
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
            .child(host_header(s, index, None));
        if !config.collapsed {
            for (i, session) in host.model.sessions.iter().enumerate() {
                let id = &session.session_id;
                let mut heading = session_row(s, index, id, &session.label);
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
                group = group.child(if host.model.connected {
                    new_session(s, index)
                } else {
                    note("Waiting for connection…", muted_on_rail())
                });
            }
        }
        list = list.child(group.pb(GROUP_GAP));
    }
    (list, hidden)
}

pub fn sidebar(s: &Workspace, cx: &mut Cx<Workspace>) -> El {
    if s.by_state() {
        return by_state(s, cx);
    }
    let mut list = col().key("sidebar-content").px(8.);
    if s.multi_server_enabled() {
        list = list.child(workspaces_group(s));
    }
    let (mut list, hidden) = sessions(s, list);
    let total = s.hosts.iter().map(|h| h.model.sessions.len()).sum();
    if hidden > 0 {
        list = list.child(hidden_hosts_note(s, hidden).mb(GROUP_GAP));
    }
    let width = width(s);
    let [inner, viewport] = cx.layout_size("sidebar-list").unwrap_or_default();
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
    scroller = s
        .rearrange
        .measure_rail(scroller, super::drag::Rail::Sidebar);
    if overflow {
        scroller = scroller.on_scroll_offset(fx.watch(inner, viewport, |offset, max| {
            if offset < max - 1. {
                "More sessions and hosts below".into()
            } else {
                "Earlier sessions and hosts above".into()
            }
        }));
    }
    let mut area = col().key("sidebar-area").grow(1.).min_h(0.).child(scroller);
    if overflow {
        area = area
            .child(fx.thumb_el().key("sidebar-thumb").inert())
            .child(fx.hint_with_ink(muted_on_rail()).mt(8.));
    }
    // One host keeps the quiet single-host default: no filter button, no filter. With more
    // than one, the search chip and the filter button share the header.
    let find = if s.hosts.len() > 1 {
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
    let mut panel = panel()
        .pt(8.)
        .gap(8.)
        .child(
            row()
                .h(30.)
                .pl(14.)
                .pr(8.)
                .center_y()
                .child(
                    text("Sessions")
                        .font(strong(13.))
                        .color(rgb(ink()))
                        .grow(1.),
                )
                .child(chrome_button(
                    "new-session",
                    &PLUS,
                    "New session… · choose a host",
                    28.,
                    |s, tx| s.perform(Intent::ChooseHost(String::new()), tx),
                )),
        )
        .child(find);
    panel = panel.child(area).child(
        row()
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
            )
            .child(
                text(count_words(total, "session"))
                    .key("sidebar-session-count")
                    .font(ui(11.))
                    .color(rgb(muted_on_rail()))
                    .pr(6.),
            ),
    );
    frame(s, panel)
}

/// The sidebar's column inside its frame.
fn panel() -> El {
    col().w_full().grow(1.).min_h(0.)
}

/// The sidebar: the rail's fill, its width, and the line at its edge.
fn frame(s: &Workspace, panel: El) -> El {
    col()
        .key("sidebar")
        .fill(rgb(palette().surface_rail))
        .w(width(s))
        .h_full()
        .transition(
            Transition::move_edge(Edge::Leading)
                .combined(Transition::opacity())
                .springs(SpringPair::new(SNAPPY, SNAPPY)),
        )
        .child(panel)
        .child(
            el().pin(None, Some(0.), Some(0.), Some(0.))
                .w(1.)
                .fill(border_subtle())
                .inert(),
        )
}

/// The list by state: no title and no find field (Ctrl K finds), its sections from the top, 28
/// apart with no line between them, what waits over its one line, and the machines pinned at
/// the foot under a hairline. When the sections don't fit, what waits stays at the top, its
/// line the edge the rows scroll under, and the folded sections at the end, Running and
/// Background with the terminal on screen, stay above the machines under a line of their own,
/// while the sections between them scroll; the list ends in a 20 pt fade to the sidebar, and a
/// slim thumb runs 16 pt inside its ends. Where not a row of them would show, as with many
/// questions in a short window, the whole list scrolls. Every section is a row of one growth
/// stack that folds on its own spring, so a header that folds or opens stays where it is and
/// the rows under it open or close with one glide.
fn by_state(s: &Workspace, cx: &mut Cx<Workspace>) -> El {
    use super::terminal_list::{INSET, MACHINES_PAD, SECTION_GAP, hairline, key, list, unfolded};
    /// The list's room over its first section: what waits starts 4 under it, a header's name
    /// 4 inside its box.
    const TOP: f32 = 4.;
    /// Under what waits and its line, the next header's box 10 down; 9 where what waits stays
    /// at the top, and 6 from the list's top with nothing waiting.
    const UNDER_LINE: f32 = 10.;
    const OPENS: f32 = 9.;
    const OPENS_ALONE: f32 = 6.;
    /// The fade over the last 20 pt a scrolling list shows, solid over its last 6, and the space
    /// under the list's last row it covers: the line under the list takes the last point.
    const FADE: f32 = 20.;
    const SOLID: f32 = 6.;
    const END: f32 = FADE - 1.;
    /// The folded sections at the end: 8 under their line, 12 apart, and 8 over the machines'
    /// line.
    const DOCK: f32 = 8.;
    const DOCK_GAP: f32 = 12.;
    /// The thumb's track runs this far inside the list's ends.
    const CLEAR: f32 = 16.;
    /// A section folds or opens in one short glide, without a bounce.
    const FOLD: rune::Spring = rune::Spring::new(0.18, 0.);
    let (sections, machines) = list(s, std::time::Instant::now());
    let l = list_inks();
    let width = width(s);
    let n = sections.len();
    let top = sections
        .first()
        .is_some_and(|d| d.section == Section::NeedsYou);
    let first = usize::from(top);
    let dock = sections[first.min(n)..]
        .iter()
        .skip(1)
        .rev()
        .take_while(|d| unfolded(s, d.section) == Some(false))
        .count();
    /// How the list lays out: whole, scrolling, or with the parts from `Pinned`'s slot on
    /// (and Needs you at the top) staying put.
    #[derive(Clone, Copy)]
    enum Stack {
        Fits,
        Scrolls,
        Pinned(usize),
    }
    // Each slot's room above and under its section. What waits draws its own line.
    let pad = |i: usize, stack: Stack| match stack {
        Stack::Pinned(_) if top && i == 0 => (0., 0.),
        Stack::Pinned(docked) if i >= docked => (
            if i == docked { 1. + DOCK } else { 0. },
            if i + 1 == n { DOCK - 1. } else { DOCK_GAP },
        ),
        Stack::Pinned(docked) => (
            match (i == first, top) {
                // Under the line at the top, or from the list's own top.
                (true, true) => OPENS,
                (true, false) => OPENS_ALONE,
                (false, _) => 0.,
            },
            if i + 1 == docked { END } else { SECTION_GAP },
        ),
        Stack::Fits | Stack::Scrolls => (
            0.,
            match (i + 1 == n, matches!(stack, Stack::Scrolls)) {
                (false, _) if top && i == 0 => UNDER_LINE,
                (false, _) => SECTION_GAP,
                (true, true) => END,
                (true, false) => 0.,
            },
        ),
    };
    let slot_box = |i: usize, stack: Stack| {
        let (above, below) = pad(i, stack);
        above + sections[i].height + below
    };
    let height = |slots: std::ops::Range<usize>, stack: Stack| -> f32 {
        slots.map(|i| slot_box(i, stack)).sum()
    };
    let room = cx.layout_size("sidebar-body").map(|[_, h]| h);
    let overflow = room.filter(|room| height(0..n, Stack::Fits) > room + 0.5);
    // Once the list overflows, Needs you at the top and the folded sections at the end stay
    // put, all but the first of the sections between them, as long as each row between them
    // can show whole above the fade and the thumb has a track. Pinned, the gaps tighten, so
    // the list may fit after all: then it stays pinned, so a header never moves out of sight as
    // the window grows, but has no fade and no thumb.
    let pinned = overflow.and_then(|room| {
        let docked = n - dock;
        let stack = Stack::Pinned(docked);
        let above = height(0..first, stack);
        let below = height(docked..n, stack);
        let tallest = sections[first..docked]
            .iter()
            .map(|d| d.tallest)
            .fold(0., f32::max);
        let scrolls = height(0..n, stack) > room + 0.5;
        (room - above - below - FADE >= tallest.max(2. * CLEAR))
            .then_some((docked, above, below, room, scrolls))
    });
    let stack = match (pinned, overflow) {
        (Some((docked, ..)), _) => Stack::Pinned(docked),
        (None, Some(_)) => Stack::Scrolls,
        (None, None) => Stack::Fits,
    };
    let boxes: Vec<f32> = (0..n).map(|i| slot_box(i, stack)).collect();
    let bleed = INSET;
    let mut content = col()
        .key("sidebar-content")
        .growth(GrowthSpec::default())
        .instant_entrances();
    for (i, d) in sections.into_iter().enumerate() {
        let (above, below) = pad(i, stack);
        // Across the whole sidebar, so its cover reaches both edges.
        let mut slot = col()
            .key(format!("terminal-slot:{}", key(d.section)))
            .pl(bleed)
            .pr(INSET)
            .fold_glide(FOLD)
            .fold_feather(0.);
        let stays = pinned.is_some_and(|(docked, ..)| top && i == 0 || i >= docked);
        if stays {
            // A press between its rows is its own: it never reaches a row scrolled under it.
            slot = slot
                .preserve_focus_on_press(true)
                .on_press(|_: &mut Workspace| {})
                .child(
                    el().key("cover")
                        // It goes as the slot stops staying put, without a fade over the rows.
                        .transition(super::theme::no_presence())
                        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                        .fill(rgb(l.rail))
                        .inert(),
                );
        }
        // The line at an edge the rows scroll under: what waits brings its own, and the folded
        // sections at the end have one over them. Keyed, as the cover is, so the line never
        // takes the cover's place as it comes.
        slot = match pinned {
            Some(_) if top && i == 0 => slot.child(d.el).sticky_top(0.),
            Some((docked, ..)) if i >= docked => {
                let slot = if i == docked {
                    slot.child(hairline().key("line")).child(d.el.mt(DOCK))
                } else {
                    slot.child(d.el)
                };
                slot.pb(below).sticky_bottom(boxes[i + 1..].iter().sum())
            }
            _ => slot.pt(above).pb(below).child(d.el),
        };
        content = content.child(slot);
    }
    let mut list = col()
        .key("sidebar-list")
        .grow(1.)
        .min_h(0.)
        .ml(-bleed)
        .mr(-INSET)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(content);
    let mut body = col().key("sidebar-body").grow(1.).min_h(0.);
    // The fade over the last 20 pt the list shows, toward the sidebar.
    let fade = |bottom: f32| {
        col()
            .pin(Some(-bleed), Some(bottom - FADE), Some(-INSET), None)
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
            )
    };
    match (pinned, overflow) {
        (Some((_, above, below, room, true)), _) => {
            let thumb = s.sidebar_fx.thumb.clone();
            // 1 pt in from the sidebar's edge, 3 clear of a row's fill, on a track 16 pt inside
            // the list's ends; the line at the top is the list's first point.
            let x = width - 3. - INSET;
            let shown = room - above - below + 1.;
            let track = shown - 2. * CLEAR;
            let start = above - 1.;
            list = list.on_scroll_offset(move |p: ScrollPos| {
                let content = shown + p.max[1];
                let h = (track * shown / content.max(1.)).round().min(track);
                let y = track * p.offset[1] / content.max(1.);
                thumb.set([x, start + CLEAR + y, 2., h]);
            });
            body = body.child(list).child(fade(room - below)).child(
                el().absolute(0., 0.)
                    .size(2., 16.)
                    .radius(1.)
                    .fill(rgb(l.thumb))
                    .live_rect(&s.sidebar_fx.thumb)
                    .inert(),
            );
        }
        (None, Some(room)) => body = body.child(list).child(fade(room)),
        // Whole, or pinned with nothing left to scroll.
        _ => body = body.child(list),
    }
    frame(s, panel().pt(TOP).pr(INSET).child(body).child(machines))
        .pl(INSET)
        .pb(MACHINES_PAD)
}

/// The sidebar's resize edge, in the gutter beside it.
pub fn sidebar_edge(s: &Workspace) -> El {
    divider_handle(
        el().key("sidebar-edge").w(10.).mx(-5.).h_full(),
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
        tx.instant();
        if d.phase == rune::Phase::Up {
            s.sidebar_drag_start = None;
            s.save();
        }
    })
    .on_double_press(|s: &mut Workspace| {
        s.sidebar.reset_width();
        s.save();
    })
}

fn count_words(total: usize, noun: &str) -> String {
    format!("{total} {noun}{}", if total == 1 { "" } else { "s" })
}
