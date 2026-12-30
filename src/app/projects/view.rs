//! A search field over the projects, and the task of a new agent in the selected one.
use super::*;
use crate::app::{
    bindings, dialogs, drag, input, machine_icons, platform::keys, project_icons,
    settings_kit::on_return, spoken, theme::*, voice_level, voice_task, widgets::glyph,
};
use rune::{Cursor, El, GrowthSpec, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Spinner, TextArea, TextAreaMetrics, TextInput};

pub fn server_buttons(s: &Workspace) -> El {
    use crate::app::server_usage;
    let buttons = s.hosts.iter().zip(&s.settings.hosts).map(|(host, config)| {
        let id = host.id;
        let (label, color) = if host.model.connected {
            (
                format!("Open projects on {}", config.label),
                list_inks().ink,
            )
        } else if s.first_run() {
            // Nobody asked to connect yet: no failure words or colour.
            (config.label.clone(), list_inks().sec)
        } else if host.model.awaits_retry() {
            // Waiting for Retry is what the person chose, so nothing is wrong.
            (format!("{} paused", config.label), list_inks().sec)
        } else {
            (format!("{} offline", config.label), danger())
        };
        let button = control(
            format!("open-projects:{}", id.0),
            label.clone(),
            move |s, _| s.open_projects_on(Some(id)),
        )
        .tab_index(-1)
        .size(36., 36.)
        .center()
        .child(glyph(
            machine_icons::icon(config.icon.as_deref()),
            17.,
            rgb(color),
        ));
        let button = drag::server(s, id, server_usage::watch(button, id));
        if host.model.connected {
            button
        } else {
            button.help(label)
        }
    });
    let voice = voice_task::button(s, [32., 17.], list_inks().ink)
        // Under the arrows that fold the sections, with its fill as far right as theirs.
        .map(|button| button.mr(-3.));
    col()
        .key("project-servers")
        .mt(6.)
        .px(8.)
        .gap(5.)
        .child(el().h(1.).mx(7.).fill(rgb(list_inks().line)))
        // Let long server lists scroll after two rows, keeping room for terminals.
        .child(
            row()
                .center_y()
                // As much room as on the other side, so the servers stay in the middle.
                .children(
                    voice
                        .is_some()
                        .then(|| el().key("project-servers-room").w(29.)),
                )
                .child(
                    col()
                        .key("project-servers-list")
                        .grow(1.)
                        .min_w(0.)
                        .max_h(76.)
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .child(s.rearrange.measure_rail(
                            row().flex_wrap().justify_center().gap(4.).children(buttons),
                            drag::Rail::Servers,
                        )),
                )
                .children(voice),
        )
        .children(server_usage::card(s))
}

pub(super) fn choose_server(s: &mut Workspace, id: HostId) {
    let Some(index) = s.host_index(id) else {
        return;
    };
    if !s.hosts[index].model.connected {
        s.send(index, HostCommand::Reconnect);
        return;
    }
    if matches!(s.hosts[index].project_listing(), Some(Listing::Failed(_))) {
        s.hosts[index].projects = None;
        s.read_projects(false);
        return;
    }
    // A server that can clone the project takes it along, though its own list has no such row.
    let clones = s.browser().is_some_and(|b| {
        let catalog = s.hosts[index].catalog();
        catalog
            .zip(b.editing.as_ref())
            .is_some_and(|(c, target)| s.clone_origin(c, target).is_some())
    });
    let spoken = s
        .browser()
        .and_then(|b| b.editing.as_ref())
        .is_some_and(|target| s.speaks_for(target));
    let Some(panel) = &mut s.panel else { return };
    let PanelKind::Projects(b) = &mut panel.kind else {
        return;
    };
    b.waits = None;
    if b.this_server_only && clones {
        // The next project starts here too, unless it has a server of its own.
        b.this_server_only = false;
        b.default_host = Some(id);
    }
    // Keep a task on its project until the person picks another.
    if b.this_server_only && panel.inputs[1].text.is_empty() && !spoken {
        b.selected = b
            .selected
            .take()
            .filter(|target| s.hosts[index].catalog().is_some_and(|c| c.offers(target)));
    }
    if !b.this_server_only {
        b.selected = b.editing.clone();
    }
    b.host = Some(id);
    panel.error = None;
    s.sync_project();
    s.composing_project();
}

pub(super) fn field_key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.browser().is_none() {
        return false;
    }
    if ev.key == Key::Escape && s.browser_mut().unwrap().menu.take().is_some() {
        return true;
    }
    let free = s.project_launch.is_none() && s.browser().unwrap().menu.is_none();
    if free && spoken::key(s, ev, tx) {
        return true;
    }
    if ev.key == Key::Escape {
        s.cancel_panel(tx);
        return true;
    }
    if keys::window_menu_key(&ev.key, ev.mods) == Some(keys::WindowMenuKey::Close) {
        s.cancel_panel(tx);
        return true;
    }
    if s.project_launch.is_some() {
        return true;
    }
    // Rune handles Ctrl+V. Send the terminal shortcut to the focused field too.
    if ev.is_command('v')
        && keys::control(ev.mods)
        && ev.mods.shift
        && !ev.mods.alt
        && !ev.mods.logo
        && !input::unnamed_chord(tx)
    {
        if !tx.key_repeat() {
            tx.request_paste();
        }
        return true;
    }
    let pressed = bindings::Input::from_tx(ev, tx);
    let reverse = ev.mods.shift;
    if !pressed.alt_graph && !input::unnamed_chord(tx) && choices::shortcut(s, pressed, reverse) {
        return true;
    }
    let Some(b) = s.browser() else { return false };
    let task = tx.focus_within(TASK);
    if ev.key == Key::Tab && !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo) {
        let next = match (task, ev.mods.shift) {
            (false, false) => TASK,
            (true, true) => "project-search",
            _ => return false,
        };
        tx.focus(next, true);
        return true;
    }
    if ev.key == Key::Enter && !ev.mods.shift && !ev.mods.alt {
        if tx.key_repeat() || b.menu.is_some() {
            return true;
        }
        s.start_project(keys::primary(ev.mods), tx);
        return true;
    }
    if !task && (ev.key == Key::Up || ev.key == Key::Down) {
        let rows = s.project_rows();
        if !rows.is_empty() {
            let index = b.index(&rows).unwrap_or(0);
            let i = if ev.key == Key::Up {
                (index + rows.len() - 1) % rows.len()
            } else {
                (index + 1) % rows.len()
            };
            s.pick_project(rows[i].target.clone(), tx);
        }
        return true;
    }
    input::global_key(s, ev, tx)
}

pub(in crate::app) fn control(
    id: impl Into<String>,
    label: impl Into<String>,
    action: impl Fn(&mut Workspace, &mut Tx) + 'static + Clone,
) -> El {
    let press = action.clone();
    let button = row()
        .key(id.into())
        .role("button")
        .label(label.into())
        .center_y()
        .focusable(true)
        .focus_ring(1.5, -1.5, rgb(palette().focus_border))
        .preserve_focus_on_press(true)
        .cursor(Cursor::Pointer)
        .radius(6.)
        .hover(tint(0.07))
        .on_press(move |s: &mut Workspace, tx: &mut Tx| press(s, tx));
    on_return(button, action)
}

fn search(s: &Workspace) -> El {
    let panel = s.panel.as_ref().unwrap();
    let mut input = TextInput::new(&panel.inputs[0])
        .label(panel.fields[0].0.clone())
        .placeholder(panel.fields[0].1.clone())
        .text_style(ui(15.))
        .height(38.)
        .plain()
        .width(None)
        .read_only(s.project_launch.is_some())
        .on_edit(|s: &mut Workspace| s.edit_input(0))
        .on_key(field_key);

    if let Some(browser) = s.browser()
        && browser.this_server_only
        && let Some(index) = browser.host.and_then(|id| s.host_index(id))
    {
        input = input.placeholder(format!(
            "Find a project on {}",
            s.settings.hosts[index].label
        ));
    }
    input
        .autofocus()
        .leading_icon(&SEARCH)
        .leading_icon_size(18.)
        .on_change(|s: &mut Workspace, tx: &mut Tx| {
            let Some(b) = s.browser_mut() else { return };
            b.selected = None;
            b.menu = None;
            s.panel.as_mut().unwrap().error = None;
            s.sync_project();
            if let Some(target) = &s.browser().unwrap().editing {
                tx.scroll_into_view(format!("project:{}", target.session()))
            }
        })
        .build(palette().kit())
        .key("project-search")
        .grow(1.)
        .shrink()
        .min_w(0.)
}

/// The task fills the pane below its project, so a click anywhere there writes in it.
fn task_field(s: &Workspace, speaks: bool, inset: f32, compact: bool) -> El {
    let panel = s.panel.as_ref().unwrap();
    let mut kit = palette().kit().clone();
    kit.metrics.text_area = Some(TextAreaMetrics {
        style: ui(if compact { 15. } else { 16. }),
        padding: inset,
    });
    TextArea::new(&panel.inputs[1])
        .label(panel.fields[1].0.clone())
        .placeholder(if s.records() {
            spoken::STOP_AND_START
        } else if speaks {
            "Add text or press Enter to start the agent"
        } else if s.task_offers_voice() {
            "Type a task or press Space to record"
        } else {
            &panel.fields[1].1
        })
        .width(None)
        .plain()
        // The pane limits its height, not a number of lines.
        .auto_grow(1, usize::from(u16::MAX))
        .scroll_bar(true)
        .read_only(s.project_launch.is_some())
        .on_edit(|s: &mut Workspace| s.edit_input(1))
        .on_key(field_key)
        .on_change(|s: &mut Workspace, _: &mut Tx| s.fetch_ahead())
        .on_focus_change(|s: &mut Workspace, focused, _: &mut Tx| {
            if focused {
                s.composing_project()
            }
        })
        .build(&kit)
        .key(TASK)
        .grow(1.)
        .min_h(0.)
}

pub(super) fn caption(label: &str) -> El {
    text(label.to_owned())
        .font(medium(12.))
        .color(rgb(muted_on_popover()))
        .truncate()
}

const PROJECT_HEIGHT: f32 = 42.;

fn project_item(s: &Workspace, p: &Project, selected: bool) -> El {
    let general = p.target == Target::NoProject;
    let target = p.target.clone();
    let id = p.target.session();
    let mut item = control(format!("project:{id}"), id.to_owned(), move |s, tx| {
        s.pick_project(target.clone(), tx);
        if general {
            tx.focus(TASK, true);
        }
    })
    .tab_index(-1)
    .px(8.)
    .gap(12.)
    .h(PROJECT_HEIGHT);
    if selected {
        item = item
            .fill(selection(false).0)
            .border(1., selection(false).1.alpha(0.55));
    }
    let label = if p.repeated { id } else { p.name() };
    item.child(if general {
        el().size(24., 24.)
            .center()
            .child(glyph(&TERMINAL, 18., rgb(muted_on_rail())))
    } else {
        project_icons::mark(s, id, 24.)
    })
    .child(
        text(label.to_owned())
            .font(medium(13.))
            .color(rgb(list_inks().ink))
            .grow(1.)
            .truncate()
            .shrink()
            .help_when_truncated(id.to_owned()),
    )
}

fn project_list(s: &Workspace, b: &Browser, rows: Arc<Vec<Project>>, width: f32) -> El {
    let selected = b.index(&rows);
    let general = rows.last().filter(|p| p.target == Target::NoProject);
    let count = rows.len() - usize::from(general.is_some());
    let footer = general.map(|p| {
        col()
            .px(8.)
            .pt(6.)
            .gap(6.)
            .child(el().h(1.).fill(rgb(list_inks().line)))
            .child(project_item(s, p, selected == Some(count)))
    });
    let searching = !s.query().is_empty();
    let pins = if searching {
        0
    } else {
        rows[..count].partition_point(|p| p.pinned)
    };
    let recent = pins + rows[pins..count].partition_point(|p| p.recent.is_some());
    let mut list = col()
        .key("project-list")
        .instant_changes()
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(18.)
        .scroll_margin(16.)
        .px(8.)
        .grow(1.);
    let heading = |label: &str, height| {
        row()
            .px(8.)
            .h(height)
            .pt(height - 28.)
            .center_y()
            .child(caption(label))
    };
    // All headings after the first belong in the same virtual stack.
    let mut headings = Vec::new();
    if !searching {
        for (label, range) in [
            ("Pinned", 0..pins),
            ("Recent", pins..recent),
            ("Projects", recent..count),
        ] {
            if range.is_empty() {
                continue;
            }
            if range.start == 0 {
                list = list.child(heading(label, 28.));
            } else {
                headings.push((range.start + headings.len(), label));
            }
        }
    }
    let n = count + headings.len();
    let project_index = move |i: usize| {
        let mut j = i;
        for &(pos, label) in &headings {
            if pos == i {
                return Err(label);
            }
            if pos < i {
                j -= 1;
            }
        }
        Ok(j)
    };
    let ids = Arc::clone(&rows);
    let index = project_index.clone();
    let list = list.child(
        col()
            .key("project-rows")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                n,
                PROJECT_HEIGHT,
                move |_: &Workspace, i| match index(i) {
                    Ok(j) => format!("project:{}", ids[j].target.session()).into(),
                    Err(label) => label.into(),
                },
                move |s, i| match project_index(i) {
                    Ok(j) => project_item(s, &rows[j], selected == Some(j)),
                    Err(label) => heading(label, 36.).key(label),
                },
            )
            .virtual_rows_version((s.project_cache.borrow().revision, searching)),
    );
    col()
        .w(width)
        .fill(rgb(palette().surface_rail))
        .py(12.)
        .child(list)
        .children(footer)
}

/// The project and the task of its new agent.
fn details(s: &Workspace, b: &Browser, p: Option<&Project>, compact: bool) -> El {
    let panel = s.panel.as_ref().unwrap();
    let [inset, height, mark, size, pad] = if compact {
        [12., 40., 32., 18., 8.]
    } else {
        [24., 44., 40., 20., 12.]
    };
    let mut title = row()
        .key("project-title")
        .h(height)
        .mx(inset)
        .mt(inset)
        .gap(pad)
        .center_y();
    if let Some(p) = p {
        let owner = p.target.session().rsplit_once('/').map(|(owner, _)| owner);
        title = title
            .children(owner.map(|_| project_icons::mark(s, p.target.session(), mark)))
            .child(
                rune::col()
                    .grow(1.)
                    .shrink()
                    .min_w(0.)
                    .gap(2.)
                    .child(
                        text(p.name().to_owned())
                            .font(strong(size))
                            .color(rgb(ink()))
                            .truncate()
                            .help_when_truncated(p.target.session().to_owned()),
                    )
                    .children(owner.map(|owner| caption(owner).font(ui(12.)))),
            );
        if let Target::Project(id) = &p.target {
            let pin = if p.pinned {
                "Unpin project"
            } else {
                "Pin project"
            };
            let id = id.clone();
            title = title.child(
                control("project-pin", pin, move |s, tx| {
                    s.toggle_project_pin(id.clone(), tx)
                })
                .size(36., 36.)
                .center()
                .help(pin)
                .child(glyph(
                    &PROJECT_PIN,
                    18.,
                    rgb(if p.pinned {
                        palette().match_ink
                    } else {
                        muted_on_popover()
                    }),
                )),
            );
        }
    } else {
        let mut hosts = s.hosts.iter().filter(|h| b.includes(h.id));
        let message = if hosts.any(|h| matches!(h.project_listing(), Some(Listing::Loading(_)))) {
            "Loading projects…"
        } else if b.selected.is_some() && b.this_server_only && b.catalog(s).is_some() {
            "Choose a project on this server"
        } else if !s.query().is_empty() {
            "No matching projects"
        } else {
            "No projects available"
        };
        title = title.child(caption(message).key("project-empty"));
    }
    let destination = b.destination(s, p);
    let busy = s.project_launch.is_some();
    let waiting = busy && b.sent.is_none();
    let enabled = busy || matches!(destination, Ok(Some(_)));
    let reason = destination.err();
    let error = panel.error.as_ref().or(reason.as_ref()).map(|error| {
        text(error.clone())
            .key("project-error")
            .max_lines(2)
            .help_when_truncated(error.clone())
            .font(ui(12.))
            .color(rgb(warning_on_tint()))
            .wrap()
            .mx(inset)
            .mt(8.)
    });
    let clones = enabled
        && b.catalog(s)
            .zip(p)
            .is_some_and(|(c, p)| s.clone_origin(c, &p.target).is_some());
    let note = (clones && error.is_none()).then(|| {
        let host = b.host.and_then(|id| s.host_index(id)).unwrap();
        let label = &s.settings.hosts[host].label;
        text(format!("We’ll clone this project on {label} first."))
            .key("project-clones")
            .font(ui(12.))
            .color(rgb(muted_on_popover()))
            .wrap()
            .mx(inset)
            .mt(8.)
    });
    let start = if waiting {
        row()
            .key("project-starting")
            .center_y()
            .gap(8.)
            .pr(6.)
            .h(32.)
            .child(caption("Starting…"))
            .child(
                Spinner::new()
                    .size(20.)
                    .color(rgb(palette().accent_on_list))
                    .build(palette().kit()),
            )
    } else {
        let button = control("project-start", "New agent", |s, tx| {
            s.start_project(false, tx)
        })
        .tab_index(-1)
        .size(36., 36.)
        .center()
        .radius(18.)
        .fill(rgb(accent()))
        .focus_ring(2., 2., rgb(palette().focus_border))
        .help("Start agent")
        .child(glyph(&PROJECT_SEND, 20., rgb(on_accent())));
        if enabled {
            button
        } else {
            button.opacity(0.45).inert()
        }
    };
    let spoken::Controls {
        kept,
        level,
        time,
        button: microphone,
    } = s
        .about_task()
        .map(|about| spoken::controls(s, &about, "task-voice", true))
        .unwrap_or_default();
    let speaks = !kept.is_empty();
    // The time counts here, so the controls below keep their places while he speaks.
    let notes = (speaks || time.is_some()).then(|| {
        let notes = row().key("task-voice-notes").flex_wrap().gap(8.);
        notes
            .mx(inset)
            .mb(pad)
            .children(kept)
            .children(time.map(|time| match level {
                Some(level) => voice_level::strip(s, level, time),
                None => spoken::chip().fill(rgb(accent()).alpha(0.28)).child(time),
            }))
    });
    rune::col()
        .key("project-details")
        .instant_changes()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .child(title)
        .children(error)
        .children(note)
        .child(task_field(s, speaks, inset, compact))
        .children(notes)
        .child(
            choices::controls(s, b, microphone, start, compact)
                .mx(inset)
                .mb(inset),
        )
}

pub fn dialog(s: &Workspace, viewport: [f32; 2]) -> El {
    let b = s.browser().unwrap();
    let rows = s.project_rows();
    let width = (viewport[0] - 32.).min(912.);
    let height = (viewport[1] - 36.).min(540.);
    let left = (156. + (width - 608.).max(0.) / 3.).round().min(256.);
    let compact = width < 840. || height < 540.;
    let header_height = if compact { 54. } else { 64. };
    let header = row()
        .pl(12.)
        .pr(16.)
        .gap(8.)
        .h(header_height)
        .center_y()
        .child(search(s))
        .children(
            (!s.background_projects.is_empty())
                .then(|| caption("Starting…").key("background-starting")),
        )
        .child(
            control("project-close", "Close", |s, tx| s.cancel_panel(tx))
                .size(30., 30.)
                .center()
                .child(glyph(&CLOSE, 16., rgb(muted_on_popover()))),
        );
    let p = b.selected(&rows);
    let room = height - header_height - 3.;
    let detail = details(s, b, p, compact);
    let menu = choices::popover(s, b, p, room, compact);
    let body = row()
        .key("project-body")
        .grow(1.)
        .min_h(0.)
        .child(project_list(s, b, rows, left))
        .child(el().w(1.).fill(border_subtle()))
        .child(detail);
    dialogs::modal_frame(
        s,
        col()
            .size(width, height)
            .padding(1.)
            .child(
                col()
                    .grow(1.)
                    .min_h(0.)
                    .clip_rounded(11.)
                    .continuous_corners()
                    .child(header)
                    .child(el().h(1.).fill(border_subtle()))
                    .child(if s.project_launch.is_some() {
                        body.inert()
                    } else {
                        body
                    }),
            )
            .children(menu),
    )
}
