//! A single search field over projects and their agents. The machine belongs
//! to the new-task field; a click on an existing agent never moves it.
use super::*;
use crate::app::{
    dialogs, input, machine_icons, panel::Intent, platform::keys, settings_kit::on_return,
    theme::*, widgets::glyph,
};
use rune::{Cursor, El, GrowthSpec, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Spinner, TextInput};
use std::{collections::HashSet, rc::Rc};

pub fn server_buttons(s: &Workspace) -> El {
    let buttons = s.hosts.iter().zip(&s.settings.hosts).map(|(host, config)| {
        let id = host.id;
        let (label, color) = if host.model.connected {
            (
                format!("Open projects on {}", config.label),
                list_inks().ink,
            )
        } else {
            (format!("{} offline", config.label), danger())
        };
        control(
            format!("open-projects:{}", id.0),
            label.clone(),
            move |s, _| s.open_projects_on(Some(id)),
        )
        .tab_index(-1)
        .size(36., 36.)
        .center()
        .help(label)
        .child(glyph(
            machine_icons::icon(config.icon.as_deref()),
            17.,
            rgb(color),
        ))
    });
    col()
        .key("project-servers")
        .mt(6.)
        .px(8.)
        .gap(5.)
        .child(el().h(1.).mx(7.).fill(rgb(list_inks().line)))
        // Let long server lists scroll after two rows, keeping room for terminals.
        .child(
            col()
                .max_h(76.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(row().flex_wrap().justify_center().gap(4.).children(buttons)),
        )
}

fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(b) = s.browser() else { return false };
    if ev.key == Key::Escape {
        if b.menu.is_some() {
            s.browser_mut().unwrap().menu = None
        } else {
            s.cancel_panel(tx)
        }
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
    let task = tx.focus_within("project-task");
    if ev.key == Key::Tab && !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo) {
        let next = match (task, ev.mods.shift) {
            (false, false) => "project-task",
            (true, true) => "project-search",
            (false, true)
                if b.selected(&s.project_rows())
                    .is_some_and(|p| !p.tasks.is_empty()) =>
            {
                "project-agents"
            }
            _ => return false,
        };
        tx.focus(next, true);
        return true;
    }
    if ev.key == Key::Enter && !ev.mods.shift && !ev.mods.alt {
        if tx.key_repeat() || b.menu.is_some() {
            return true;
        }
        s.start_project();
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

fn control(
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

fn field(s: &Workspace, i: usize) -> El {
    let panel = s.panel.as_ref().unwrap();
    let mut input = TextInput::new(&panel.inputs[i])
        .label(panel.fields[i].0.clone())
        .placeholder(panel.fields[i].1.clone())
        .text_style(ui(if i == 0 { 15. } else { 14. }))
        .height(38.)
        .plain()
        .width(None)
        .read_only(s.project_launch.is_some())
        .on_edit(move |s: &mut Workspace| s.edit_input(i))
        .on_key(key);
    if i == 0 {
        if let Some(browser) = s.browser()
            && browser.this_server_only
            && let Some(index) = browser.host.and_then(|id| s.host_index(id))
        {
            input = input.placeholder(format!(
                "Search projects and agents on {}",
                s.settings.hosts[index].label
            ));
        }
        input = input
            .autofocus()
            .leading_icon(&SEARCH)
            .leading_icon_size(18.)
            .on_change(|s: &mut Workspace, tx: &mut Tx| {
                let Some(b) = s.browser_mut() else { return };
                b.menu = None;
                b.selected = None;
                s.panel.as_mut().unwrap().error = None;
                if let Some(p) = s.project_rows().first() {
                    tx.scroll_into_view(format!("project:{}", p.target.session()))
                }
            })
    } else {
        input = input
            .on_input_paste(|s: &mut Workspace, content, _| {
                // A single-line editor drops line breaks, joining adjacent words.
                let breaks = ['\r', '\n', '\u{2028}', '\u{2029}'];
                let text = content.text().trim_matches(breaks);
                if !text.contains(breaks) {
                    return false;
                }
                s.edit_input(1)
                    .paste(&text.replace("\r\n", "\n").replace(breaks, " "));
                true
            })
            .on_focus_change(|s: &mut Workspace, focused, _: &mut Tx| {
                if focused {
                    s.composing_project()
                }
            });
    }
    let input = input.build(palette().kit()).grow(1.).shrink().min_w(0.);
    if i == 0 {
        input.key("project-search")
    } else {
        input.key("project-task")
    }
}

fn caption(label: &str) -> El {
    text(label.to_owned())
        .font(medium(12.))
        .color(rgb(muted_on_popover()))
        .truncate()
}

const PROJECT_HEIGHT: f32 = 34.;

fn project_item(p: &Project, selected: bool, repeated: bool) -> El {
    let general = p.target == Target::NoProject;
    let target = p.target.clone();
    let id = p.target.session();
    let mut item = control(format!("project:{id}"), id.to_owned(), move |s, tx| {
        s.pick_project(target.clone(), tx);
        if general {
            tx.focus("project-task", true);
        }
    })
    .tab_index(-1)
    .px(8.)
    .gap(10.)
    .h(PROJECT_HEIGHT);
    if selected {
        item = item.fill(selection(false).0);
    }
    let color = if selected {
        palette().accent_on_list
    } else {
        muted_on_rail()
    };
    let label = if repeated { id } else { p.name() };
    item.child(glyph(
        if general { &TERMINAL } else { &FOLDER },
        16.,
        rgb(color),
    ))
    .child(
        text(label.to_owned())
            .font(medium(13.))
            .color(rgb(list_inks().ink))
            .grow(1.)
            .truncate()
            .shrink()
            .help_when_truncated(id.to_owned()),
    )
    .children((!p.tasks.is_empty()).then(|| {
        text(p.tasks.len().to_string())
            .font(mono(11.))
            .color(rgb(muted_on_rail()))
    }))
}

fn project_list(s: &Workspace, b: &Browser, mut rows: Vec<Project>, width: f32) -> El {
    let selected = b.index(&rows);
    let general = rows.pop_if(|p| p.target == Target::NoProject);
    let footer = general.map(|p| {
        col()
            .px(8.)
            .pt(6.)
            .gap(6.)
            .child(el().h(1.).fill(rgb(list_inks().line)))
            .child(project_item(&p, selected == Some(rows.len()), false))
    });
    let mut seen = HashSet::new();
    let repeated: HashSet<_> = rows
        .iter()
        .map(Project::name)
        .filter(|name| !seen.insert(*name))
        .map(str::to_owned)
        .collect();
    let repeated = Rc::new(repeated);
    let searching = !s.query().is_empty();
    let pins = if searching {
        0
    } else {
        rows.partition_point(|p| p.pinned)
    };
    let rows = Rc::new(rows);
    let mut list = col()
        .key("project-list")
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(18.)
        .scroll_margin(16.)
        .px(8.)
        .grow(1.);
    for (section, range) in [("Pinned", 0..pins), ("Projects", pins..rows.len())] {
        if range.is_empty() {
            continue;
        }
        let start = range.start;
        if !searching {
            list = list.child(
                row()
                    .px(8.)
                    .h(28.)
                    .mt(if start == 0 { 0. } else { 8. })
                    .center_y()
                    .child(caption(section)),
            );
        }
        // Keep the full list searchable but only build the visible controls.
        let ids = Rc::clone(&rows);
        let items = Rc::clone(&rows);
        let repeated = Rc::clone(&repeated);
        list = list.child(
            col()
                .key(section)
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    range.len(),
                    PROJECT_HEIGHT,
                    move |_: &Workspace, i| {
                        format!("project:{}", ids[start + i].target.session()).into()
                    },
                    move |_, i| {
                        let p = &items[start + i];
                        project_item(p, selected == Some(start + i), repeated.contains(p.name()))
                    },
                ),
        );
    }
    col()
        .w(width)
        .fill(rgb(palette().surface_rail))
        .py(8.)
        .child(list)
        .children(footer)
}

fn tasks(p: &Project) -> El {
    let mut list = col()
        .key("project-agents")
        .focus_group()
        .no_focus_follows()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(18.)
        .scroll_margin(16.);
    list = list.child(row().px(8.).h(26.).center_y().child(caption("Open agents")));
    for t in &p.tasks {
        let target = t.target.clone();
        let mut name = col().grow(1.).shrink().min_w(0.).gap(3.).child(
            text(t.title.clone())
                .font(medium(13.))
                .color(rgb(ink()))
                .truncate()
                .help_when_truncated(t.title.clone()),
        );
        if let Some(branch) = &t.branch {
            name = name.child(
                text(branch.clone())
                    .font(mono(11.))
                    .color(rgb(muted_on_popover()))
                    .truncate()
                    .help_when_truncated(branch.clone()),
            );
        }
        let (icon, tone) = match t.section {
            Section::NeedsYou => (&WAITING, warning_on_tint()),
            Section::Running => (&PROJECT_CLOCK, palette().live),
            _ => (&CHECK, muted_on_popover()),
        };
        list = list.child(
            control(
                format!(
                    "agent:{}:{}",
                    t.target.host.0,
                    t.target.window.as_deref().unwrap()
                ),
                format!("Resume {} on {}", t.title, t.host),
                move |s, tx| s.perform(Intent::ActivityTab(target.clone()), tx),
            )
            .gap(10.)
            .px(8.)
            .h(if t.branch.is_some() { 52. } else { 38. })
            .child(glyph(icon, 16., rgb(tone)).help(t.section.label().to_owned()))
            .child(name)
            .child(
                text(t.host.clone())
                    .font(mono(11.))
                    .color(rgb(muted_on_popover()))
                    .max_w(128.)
                    .truncate(),
            ),
        );
    }
    list
}

fn agent_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Codex => "Codex",
        Agent::Claude => "Claude Code",
        Agent::Agy => "Antigravity",
    }
}

fn menu_button(s: &Workspace, b: &Browser, menu: Menu) -> El {
    let (id, label, icon) = match menu {
        Menu::Host => {
            let host = b
                .host
                .and_then(|id| s.host_index(id))
                .map(|i| &s.settings.hosts[i]);
            (
                "project-host",
                host.map_or("Choose server", |h| h.label.as_str()),
                host.map(|h| machine_icons::icon(h.icon.as_deref())),
            )
        }
        Menu::Agent => ("project-tool", agent_name(b.agent), None),
    };
    control(id, label.to_owned(), move |s, tx| {
        let Some(b) = s.browser() else { return };
        let open = b.menu != Some(menu);
        if open && tx.focus_visible() {
            let current = match menu {
                Menu::Host => b.host.map(|id| format!("project-server:{}", id.0)),
                Menu::Agent => b
                    .catalog(s)
                    .filter(|c| c.agents.contains(&b.agent))
                    .map(|_| format!("project-agent:{}", agent_name(b.agent))),
            };
            tx.focus(current.unwrap_or_else(|| "project-options".into()), true);
        }
        s.browser_mut().unwrap().menu = open.then_some(menu);
    })
    .px(7.)
    .gap(4.)
    .h(32.)
    .shrink()
    .min_w(0.)
    .children(icon.map(|i| glyph(i, 13., rgb(muted_on_popover()))))
    .child(
        text(label.to_owned())
            .font(medium(12.))
            .color(rgb(ink()))
            .shrink()
            .truncate(),
    )
    .child(glyph(&CHEVRON, 14., rgb(muted_on_popover())))
}

fn choices(s: &Workspace, b: &Browser, menu: Menu, p: Option<&Project>) -> El {
    let mut list = col()
        .key("project-options")
        .focus_group()
        .no_focus_follows()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(18.)
        .scroll_margin(16.);
    let option = |e: El, label: &str, checked: bool, info: &str| {
        e.focus_selected(checked)
            .px(8.)
            .gap(8.)
            .h(34.)
            .child(
                text(label.to_owned())
                    .font(medium(13.))
                    .color(rgb(ink()))
                    .truncate()
                    .grow(1.)
                    .shrink(),
            )
            .children((!info.is_empty()).then(|| caption(info)))
            .children(checked.then(|| glyph(&CHECK, 16., rgb(palette().match_ink))))
    };
    match menu {
        Menu::Host => {
            list = list.child(
                row()
                    .px(8.)
                    .h(28.)
                    .center_y()
                    .child(caption("Server for the new agent")),
            );
            for (i, machine) in s.hosts.iter().enumerate() {
                let id = machine.id;
                let label = &s.settings.hosts[i].label;
                let status = if !machine.model.connected {
                    "Reconnect"
                } else if let Some(l) = machine.project_listing() {
                    match l {
                        Listing::Loading(_) => "Loading…",
                        Listing::Failed(_) => "Retry",
                        Listing::Ready(c, _) if p.is_some_and(|p| !c.offers(&p.target)) => {
                            if p.is_some_and(|p| p.target == Target::NoProject) {
                                "Project required"
                            } else {
                                "No checkout"
                            }
                        }
                        _ if s.settings.project_host.as_ref() == Some(label) => "Default",
                        _ => "",
                    }
                } else {
                    "Unavailable"
                };
                let item = control(
                    format!("project-server:{}", id.0),
                    label.clone(),
                    move |s, _| {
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
                        let Some(panel) = &mut s.panel else { return };
                        let PanelKind::Projects(b) = &mut panel.kind else {
                            return;
                        };
                        // Keep a typed task on its project until the person picks another.
                        if b.this_server_only && panel.inputs[1].text.is_empty() {
                            b.selected = b.selected.take().filter(|target| {
                                s.hosts[index].catalog().is_some_and(|c| c.offers(target))
                            });
                        }
                        b.host = Some(id);
                        b.menu = None;
                        panel.error = None;
                    },
                );
                list = list.child(option(item, label, b.host == Some(id), status));
            }
        }
        Menu::Agent => {
            list = list.child(row().px(8.).h(28.).center_y().child(caption("Agent")));
            if let Some(c) = b.catalog(s) {
                for &agent in &c.agents {
                    let name = agent_name(agent);
                    let item = control(format!("project-agent:{name}"), name, move |s, _| {
                        let Some(b) = s.browser_mut() else { return };
                        b.agent = agent;
                        b.menu = None;
                        s.panel.as_mut().unwrap().error = None;
                    });
                    list = list.child(option(item, name, b.agent == agent, ""));
                }
            }
        }
    }
    list
}

fn details(s: &Workspace, b: &Browser, p: Option<&Project>) -> El {
    let panel = s.panel.as_ref().unwrap();
    let mut col = col()
        .key("project-details")
        .padding(16.)
        .gap(8.)
        .grow(1.)
        .min_w(0.)
        .shrink();
    if let Some(p) = p {
        let owner = p.target.session().rsplit_once('/').map(|(owner, _)| owner);
        let mut title = row()
            .key("project-title")
            .h(36.)
            .gap(5.)
            .pl(8.)
            .center_y()
            .children(owner.map(|owner| {
                text(format!("{owner} /"))
                    .font(ui(15.))
                    .color(rgb(muted_on_popover()))
                    .truncate()
                    .shrink()
            }))
            .child(
                text(p.name().to_owned())
                    .font(strong(16.))
                    .color(rgb(ink()))
                    .truncate()
                    .shrink(),
            )
            .child(el().grow(1.));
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
                .size(32., 32.)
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
        col = col.child(title);
    }
    col = col.child(if let Some(menu) = b.menu {
        choices(s, b, menu, p)
    } else if let Some(p) = p.filter(|p| !p.tasks.is_empty()) {
        tasks(p)
    } else {
        let message = if p.is_some() {
            "No open agents"
        } else if s
            .hosts
            .iter()
            .filter(|h| b.includes(h.id))
            .any(|h| matches!(h.project_listing(), Some(Listing::Loading(_))))
        {
            "Loading projects…"
        } else if b.selected.is_some() && b.this_server_only && b.catalog(s).is_some() {
            "Choose a project on this server"
        } else if !s.query().is_empty() {
            "No matching projects or agents"
        } else {
            "No projects available"
        };
        row()
            .key("project-empty")
            .grow(1.)
            .center()
            .child(caption(message))
    });
    let destination = b.destination(s, p);
    let busy = s.project_launch.is_some();
    let enabled = matches!(destination, Ok(Some(_)));
    let reason = destination.err();
    if let Some(error) = panel.error.as_ref().or(reason.as_ref()) {
        col = col.child(
            text(error.clone())
                .key("project-error")
                .max_lines(2)
                .help_when_truncated(error.clone())
                .font(ui(12.))
                .color(rgb(warning_on_tint()))
                .mx(8.)
                .wrap(),
        );
    }
    let start = if busy {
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
        let button = control("project-start", "New agent", |s, _| s.start_project())
            .size(32., 32.)
            .center()
            .radius(16.)
            .fill(rgb(accent()))
            .focus_ring(2., 2., rgb(palette().focus_border))
            .help("Start agent · Enter")
            .child(glyph(&PROJECT_SEND, 20., rgb(on_accent())));
        if enabled {
            button
        } else {
            button.opacity(0.45).inert()
        }
    };
    let actions = row()
        .pl(8.)
        .pr(9.)
        .pb(8.)
        .gap(2.)
        .center_y()
        .child(menu_button(s, b, Menu::Host))
        .children(
            b.catalog(s)
                .filter(|c| !c.agents.is_empty())
                .map(|_| menu_button(s, b, Menu::Agent)),
        )
        .child(el().grow(1.))
        .child(start);
    let composer = rune::col()
        .key("project-composer")
        .fill(rgb(palette().surface_rail))
        .border(1., border_strong())
        .radius(9.)
        .continuous_corners()
        .focus_within_ring(1.5, -1.5, rgb(palette().focus_border))
        .child(row().h(46.).px(7.).center_y().child(field(s, 1)))
        .child(actions);
    col.child(composer)
}

pub fn dialog(s: &Workspace, viewport: [f32; 2]) -> El {
    let b = s.browser().unwrap();
    let rows = s.project_rows();
    let width = (viewport[0] - 32.).min(780.);
    let height = (viewport[1] - 36.).min(480.);
    let left = (width * 0.35).round();
    let header = row()
        .pl(7.)
        .pr(12.)
        .gap(8.)
        .h(54.)
        .center_y()
        .child(field(s, 0))
        .child(
            control("project-close", "Close", |s, tx| s.cancel_panel(tx))
                .size(30., 30.)
                .center()
                .child(glyph(&CLOSE, 16., rgb(muted_on_popover()))),
        );
    let detail = details(s, b, b.selected(&rows));
    let body = row()
        .grow(1.)
        .min_h(0.)
        .child(project_list(s, b, rows, left))
        .child(el().w(1.).fill(border_subtle()))
        .child(detail);
    dialogs::modal_frame(
        s,
        col().size(width, height).padding(1.).child(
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
        ),
    )
}
