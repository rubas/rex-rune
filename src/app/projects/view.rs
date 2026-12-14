//! A single search field over projects and their agents. The machine belongs
//! to the new-task field; a click on an existing agent never moves it.
use super::*;
use crate::app::{
    dialogs, input, keycaps::keycap, machine_icons, panel::Intent, platform::keys,
    settings_kit::on_return, theme::*, widgets::glyph,
};
use rune::{Cursor, El, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text};
use rune_kit::TextInput;
use std::collections::HashSet;

pub fn button(s: &Workspace, width: f32) -> El {
    let inks = list_inks();
    let label = "Open project";
    let shortcut = s.shortcut_detail(ACTION, &serde_json::Value::Null);
    // As in session search, drop the hint before the label would be cut off.
    let fit = !shortcut.is_empty()
        && 2. * (7. + 8. + 8.)
            + 17.
            + rune::text::measure(label, &[], ui(13.), None).0
            + rune::text::measure(&shortcut, &[], mono(11.), None).0
            <= width;
    row()
        .key("open-project")
        .h(36.)
        .mt(6.)
        .mx(7.)
        .px(8.)
        .center_y()
        .gap(8.)
        .radius(6.)
        .fill(tint(0.045))
        .hover(tint(0.07))
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label)
        .help(s.shortcut_help(label, ACTION))
        .on_press(|s: &mut Workspace| s.open_projects())
        .child(glyph(&FOLDER, 17., rgb(palette().accent_on_list)))
        .child(
            text(label)
                .font(ui(13.))
                .color(rgb(inks.ink))
                .grow(1.)
                .truncate()
                .shrink(),
        )
        .children(fit.then(|| text(shortcut).font(mono(11.)).color(rgb(inks.muted))))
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
    let task = tx.focus_within("project-task");
    if ev.key == Key::Tab && !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo) {
        let next = match (task, ev.mods.shift) {
            (false, false) => "project-task",
            (true, true) => "project-search",
            (false, true)
                if b.selected(&b.projects(s))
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
        if tx.key_repeat() || s.project_launch.is_some() || b.menu.is_some() {
            return true;
        }
        if task || keys::primary(ev.mods) {
            s.start_project();
        } else {
            let rows = b.projects(s);
            if let Some(p) = b.selected(&rows) {
                if let Some(t) = p.tasks.first() {
                    s.perform(Intent::ActivityTab(t.target.clone()), tx)
                } else if !b.loading() {
                    s.start_project()
                }
            }
        }
        return true;
    }
    if !task && (ev.key == Key::Up || ev.key == Key::Down) {
        let rows = b.projects(s);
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
        input = input
            .autofocus()
            .leading_icon(&SEARCH)
            .leading_icon_size(18.)
            .on_change(|s: &mut Workspace, tx: &mut Tx| {
                let Some(b) = s.browser_mut() else { return };
                b.menu = None;
                b.selected = None;
                s.panel.as_mut().unwrap().error = None;
                let b = s.browser().unwrap();
                if let Some(p) = b.projects(s).first() {
                    tx.scroll_into_view(format!("project:{}", p.target.session()))
                }
            })
    } else {
        input = input.on_focus_change(|s: &mut Workspace, focused, _: &mut Tx| {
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

fn project_list(s: &Workspace, b: &Browser, rows: &[Project], width: f32) -> El {
    let mut seen = HashSet::new();
    let repeated: HashSet<_> = rows
        .iter()
        .filter_map(|p| (!seen.insert(p.name())).then_some(p.name()))
        .collect();
    let selected = b.index(rows);
    let searching = !s.query().is_empty();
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
    let mut previous = "";
    let mut footer = None;
    for (i, p) in rows.iter().enumerate() {
        let general = p.target == Target::NoProject;
        let section = if searching || general {
            ""
        } else if p.pinned {
            "Pinned"
        } else {
            "Projects"
        };
        if !section.is_empty() && section != previous {
            list = list.child(
                row()
                    .px(8.)
                    .h(28.)
                    .mt(if i == 0 { 0. } else { 8. })
                    .center_y()
                    .child(caption(section)),
            );
            previous = section;
        }
        let selected = selected == Some(i);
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
        .h(36.);
        if selected {
            item = item.fill(selection(false).0);
        }
        let color = if selected {
            palette().accent_on_list
        } else {
            muted_on_rail()
        };
        let label = if repeated.contains(p.name()) {
            id
        } else {
            p.name()
        };
        let item = item
            .child(glyph(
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
            }));
        if general {
            footer = Some(
                col()
                    .px(8.)
                    .pt(6.)
                    .gap(6.)
                    .child(el().h(1.).fill(border_subtle()))
                    .child(item),
            );
        } else {
            list = list.child(item);
        }
    }
    col()
        .w(width)
        .fill(rgb(palette().surface_rail))
        .py(8.)
        .child(list)
        .children(footer)
}

fn tasks(p: &Project, suggest: bool) -> El {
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
    for (i, t) in p.tasks.iter().enumerate() {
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
            )
            .child(
                if suggest && i == 0 {
                    keycap("Enter", false)
                        .key("project-resume-hint")
                        .help("Resume this agent")
                } else {
                    el()
                }
                .w(38.),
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
        if let Some(b) = s.browser_mut() {
            b.menu = (b.menu != Some(menu)).then_some(menu);
            if b.menu.is_some() && tx.focus_visible() {
                let current = match menu {
                    Menu::Host => b.host.map(|id| format!("project-server:{}", id.0)),
                    Menu::Agent => b
                        .host
                        .and_then(|host| b.catalog(host))
                        .filter(|c| c.agents.contains(&b.agent))
                        .map(|_| format!("project-agent:{}", agent_name(b.agent))),
                };
                tx.focus(current.unwrap_or_else(|| "project-options".into()), true);
            }
        }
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
                } else if let Some((_, l)) = b.listings.get(&id) {
                    match l {
                        Listing::Loading(_) => "Loading…",
                        Listing::Failed(_) => "Retry",
                        Listing::Ready(c) if p.is_some_and(|p| !c.offers(&p.target)) => {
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
                        let Some(b) = s.browser_mut() else { return };
                        if matches!(b.listings.get(&id), Some((_, Listing::Failed(_)))) {
                            b.listings.remove(&id);
                            s.read_projects();
                            return;
                        }
                        b.host = Some(id);
                        b.menu = None;
                        s.panel.as_mut().unwrap().error = None;
                    },
                );
                list = list.child(option(item, label, b.host == Some(id), status));
            }
        }
        Menu::Agent => {
            list = list.child(row().px(8.).h(28.).center_y().child(caption("Agent")));
            if let Some(c) = b.host.and_then(|id| b.catalog(id)) {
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
        tasks(p, panel.inputs[0].focused && s.project_launch.is_none())
    } else {
        let message = if p.is_some_and(|p| p.target == Target::NoProject) {
            "Start in ~/Work"
        } else if p.is_some() {
            "No open agents"
        } else if b.loading() {
            "Loading projects…"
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
    let start = control(
        "project-start",
        if busy { "Starting…" } else { "New agent" },
        |s, _| s.start_project(),
    )
    .size(32., 32.)
    .center()
    .radius(16.)
    .fill(rgb(accent()))
    .focus_ring(2., 2., rgb(palette().focus_border))
    .help(format!("Start agent · {} Enter", keys::primary_name()))
    .child(glyph(
        if busy { &PROJECT_CLOCK } else { &PROJECT_SEND },
        20.,
        rgb(on_accent()),
    ));
    let actions = row()
        .pl(6.)
        .pr(9.)
        .pb(8.)
        .gap(2.)
        .center_y()
        .child(menu_button(s, b, Menu::Host))
        .children(
            b.host
                .and_then(|host| b.catalog(host))
                .filter(|c| !c.agents.is_empty())
                .map(|_| menu_button(s, b, Menu::Agent)),
        )
        .child(el().grow(1.))
        .child(if enabled {
            start
        } else {
            start.opacity(0.45).inert()
        });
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
    let rows = b.projects(s);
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
    let body = row()
        .grow(1.)
        .min_h(0.)
        .child(project_list(s, b, &rows, left))
        .child(el().w(1.).fill(border_subtle()))
        .child(details(s, b, b.selected(&rows)));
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
