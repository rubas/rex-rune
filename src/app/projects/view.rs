//! A single search field over projects and their agents. The machine belongs
//! to the new-task field; a click on an existing agent never moves it.
use super::*;
use crate::app::{
    bindings, dialogs, input, machine_icons, panel::Intent, platform::keys, program_icons,
    project_icons, settings_kit::on_return, theme::*, widgets, widgets::glyph,
};
use rex_rune::keymap::{self, Chord, Modifiers};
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
        let button = server_usage::watch(button, id);
        if host.model.connected {
            button
        } else {
            button.help(label)
        }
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
        .children(server_usage::card(s))
}

fn choose_server(s: &mut Workspace, id: HostId) {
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

fn choose_agent(s: &mut Workspace, agent: Agent) {
    let Some(b) = s.browser_mut() else { return };
    b.selected = b.editing.clone();
    b.agent = agent;
    b.menu = None;
    s.panel.as_mut().unwrap().error = None;
}

const LEVELS: [Effort; 6] = [
    Effort::Low,
    Effort::Medium,
    Effort::High,
    Effort::XHigh,
    Effort::Max,
    Effort::Ultra,
];

fn effort_name(effort: Effort) -> &'static str {
    match effort {
        Effort::Low => "Low",
        Effort::Medium => "Medium",
        Effort::High => "High",
        Effort::XHigh => "Extra high",
        Effort::Max => "Max",
        Effort::Ultra => "Ultra",
    }
}

fn choose_effort(s: &mut Workspace, level: Effort) {
    let Some(b) = s.browser() else { return };
    let Some(current) = b.effort(s) else { return };
    if current != level {
        let target = b.editing.clone().unwrap();
        s.update_history(|h| h.set_effort(&target, level));
    }
    s.composing_project();
}

fn cycle<T: Copy + Eq>(items: &[T], current: Option<T>, reverse: bool) -> Option<T> {
    let Some(i) = items.iter().position(|item| Some(*item) == current) else {
        return if reverse { items.last() } else { items.first() }.copied();
    };
    let n = items.len();
    let next = if reverse { i + n - 1 } else { i + 1 };
    Some(items[next % n])
}

impl Menu {
    fn shortcut(self, shift: bool) -> Chord {
        // Leave Option available for typing on Mac.
        let mac = keymap::command_key();
        Chord {
            modifiers: Modifiers {
                ctrl: mac,
                alt: !mac,
                shift,
                logo: false,
            },
            key: keymap::Key::Character(match self {
                Menu::Host => 's',
                Menu::Agent if mac => 'g', // Ctrl+A moves to the start of the line.
                Menu::Agent => 'a',
                Menu::Effort => 'l', // Keep Ctrl+E for the end of a line on Mac.
            }),
        }
    }
}

fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(b) = s.browser() else { return false };
    if ev.key == Key::Escape {
        if s.browser_mut().unwrap().menu.take().is_some() {
            return true;
        }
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
    if !pressed.alt_graph
        && !input::unnamed_chord(tx)
        && let Some(choice) = [Menu::Host, Menu::Agent, Menu::Effort]
            .into_iter()
            .find(|choice| bindings::matches(&choice.shortcut(reverse), pressed))
        && (choice != Menu::Effort || b.effort(s).is_some())
    {
        if pressed.repeat {
            return true;
        }
        match choice {
            Menu::Host => {
                // Cycling never reconnects a server or retries a failed read.
                let hosts: Vec<_> = s
                    .hosts
                    .iter()
                    .filter(|h| h.catalog().is_some())
                    .map(|h| h.id)
                    .collect();
                if let Some(id) = cycle(&hosts, b.host, reverse) {
                    choose_server(s, id);
                }
            }
            Menu::Agent => {
                if let Some(c) = b.catalog(s)
                    && let Some(agent) = cycle(&c.agents, Some(b.agent), reverse)
                {
                    choose_agent(s, agent);
                }
            }
            Menu::Effort => {
                if let Some(level) = cycle(&LEVELS, b.effort(s), reverse) {
                    choose_effort(s, level);
                }
            }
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
        .on_key(key);

    if let Some(browser) = s.browser()
        && browser.this_server_only
        && let Some(index) = browser.host.and_then(|id| s.host_index(id))
    {
        input = input.placeholder(format!(
            "Search projects and agents on {}",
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

fn task_field(s: &Workspace, compact: bool) -> El {
    let panel = s.panel.as_ref().unwrap();
    let mut kit = palette().kit().clone();
    kit.metrics.text_area = Some(TextAreaMetrics {
        style: ui(if compact { 15. } else { 16. }),
        padding: if compact { 10. } else { 14. },
    });
    let lines = if compact { 3 } else { 5 };
    TextArea::new(&panel.inputs[1])
        .label(panel.fields[1].0.clone())
        .placeholder(panel.fields[1].1.clone())
        .width(None)
        .plain()
        .auto_grow(lines, lines)
        .scroll_bar(true)
        .read_only(s.project_launch.is_some())
        .on_edit(|s: &mut Workspace| s.edit_input(1))
        .on_key(key)
        .on_focus_change(|s: &mut Workspace, focused, _: &mut Tx| {
            if focused {
                s.composing_project()
            }
        })
        .build(&kit)
        .key("project-task")
}

fn caption(label: &str) -> El {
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
            tx.focus("project-task", true);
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
    .children((!p.tasks.is_empty()).then(|| {
        text(p.tasks.len().to_string())
            .font(mono(11.))
            .color(rgb(muted_on_rail()))
    }))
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

fn tasks(p: &Project, compact: bool) -> El {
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
    list = list.child(
        row()
            .h(32.)
            .center_y()
            .child(text("Open agents").font(strong(15.)).color(rgb(ink()))),
    );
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
            .h(if t.branch.is_none() {
                44.
            } else if compact {
                50.
            } else {
                58.
            })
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

fn agent_icon(agent: Agent) -> El {
    widgets::program_tile(
        program_icons::program_icon(Some(agent_name(agent)), None, None),
        20.,
    )
}

fn menu_button(s: &Workspace, b: &Browser, menu: Menu, compact: bool) -> El {
    let (id, label, icon) = match menu {
        Menu::Host => {
            let host = b
                .host
                .and_then(|id| s.host_index(id))
                .map(|i| &s.settings.hosts[i]);
            (
                "project-host",
                host.map_or("Choose server", |h| h.label.as_str()),
                host.map(|h| {
                    glyph(
                        machine_icons::icon(h.icon.as_deref()),
                        17.,
                        rgb(muted_on_popover()),
                    )
                }),
            )
        }
        Menu::Agent => (
            "project-tool",
            agent_name(b.agent),
            Some(agent_icon(b.agent)),
        ),
        Menu::Effort => (
            "project-effort",
            effort_name(b.effort(s).unwrap()),
            Some(glyph(&PROJECT_EFFORT, 17., rgb(muted_on_popover()))),
        ),
    };
    let name = if menu == Menu::Effort {
        format!("Codex effort, {label}")
    } else {
        label.to_owned()
    };
    control(id, name, move |s, tx| {
        let Some(b) = s.browser() else { return };
        let open = b.menu != Some(menu);
        if open {
            let current = match menu {
                Menu::Host => b.host.map(|id| format!("project-server:{}", id.0)),
                Menu::Agent => b
                    .catalog(s)
                    .filter(|c| c.agents.contains(&b.agent))
                    .map(|_| format!("project-agent:{}", agent_name(b.agent))),
                Menu::Effort => b
                    .effort(s)
                    .map(|e| format!("project-level:{}", effort_name(e))),
            };
            tx.focus(current.unwrap_or_else(|| "project-options".into()), true);
        } else {
            tx.focus(id, true);
        }
        s.browser_mut().unwrap().menu = open.then_some(menu);
    })
    .px(if compact { 7. } else { 9. })
    .gap(if compact { 5. } else { 8. })
    .h(36.)
    .shrink()
    .min_w(0.)
    .fill(if b.menu == Some(menu) {
        selection(false).0
    } else {
        tint(0.04)
    })
    .children(icon.filter(|_| !compact))
    .child(
        text(label.to_owned())
            .font(medium(13.))
            .color(rgb(ink()))
            .shrink()
            .truncate(),
    )
    .child(glyph(&CHEVRON, 14., rgb(muted_on_popover())))
}

fn choices(s: &Workspace, b: &Browser, menu: Menu, p: Option<&Project>) -> El {
    let mut list = col()
        .key("project-options")
        .on_key_preview(move |s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx| {
            let next = match ev.key {
                Key::Escape => match menu {
                    Menu::Host => "project-host",
                    Menu::Agent => "project-tool",
                    Menu::Effort => "project-effort",
                },
                Key::Tab => match (menu, ev.mods.shift) {
                    (Menu::Host, false) => "project-tool",
                    (Menu::Agent, true) => "project-host",
                    (Menu::Agent, false) if s.browser().is_some_and(|b| b.effort(s).is_some()) => {
                        "project-effort"
                    }
                    (Menu::Effort, true) => "project-tool",
                    _ => "project-task",
                },
                Key::Enter if tx.key_repeat() => return true,
                _ => return false,
            };
            s.browser_mut().unwrap().menu = None;
            tx.focus(next, true);
            true
        })
        .focus_group()
        .no_focus_follows()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(18.)
        .scroll_margin(16.);
    let option = |e: El, icon: Option<El>, label: &str, checked: bool, info: &str| {
        e.focus_selected(checked)
            .px(8.)
            .gap(8.)
            .h(if menu == Menu::Effort { 32. } else { 38. })
            .children(icon)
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
                    move |s, tx| {
                        choose_server(s, id);
                        if s.browser().is_some_and(|b| b.menu.is_none()) {
                            tx.focus(
                                if tx.focus_visible() {
                                    "project-tool"
                                } else {
                                    "project-task"
                                },
                                true,
                            );
                        }
                    },
                );
                let icon = glyph(
                    machine_icons::icon(s.settings.hosts[i].icon.as_deref()),
                    16.,
                    rgb(muted_on_popover()),
                );
                list = list.child(option(item, Some(icon), label, b.host == Some(id), status));
            }
        }
        Menu::Agent => {
            list = list.child(row().px(8.).h(28.).center_y().child(caption("Agent")));
            if let Some(c) = b.catalog(s) {
                for &agent in &c.agents {
                    let name = agent_name(agent);
                    let item = control(format!("project-agent:{name}"), name, move |s, tx| {
                        choose_agent(s, agent);
                        let next = if tx.focus_visible()
                            && s.browser().is_some_and(|b| b.effort(s).is_some())
                        {
                            "project-effort"
                        } else {
                            "project-task"
                        };
                        tx.focus(next, true);
                    });
                    list = list.child(option(
                        item,
                        Some(agent_icon(agent)),
                        name,
                        b.agent == agent,
                        "",
                    ));
                }
            }
        }
        Menu::Effort => {
            list = list.child(
                row()
                    .px(8.)
                    .h(28.)
                    .center_y()
                    .child(caption("Codex effort")),
            );
            let current = b.effort(s);
            for level in LEVELS {
                let name = effort_name(level);
                let item = control(format!("project-level:{name}"), name, move |s, tx| {
                    choose_effort(s, level);
                    tx.focus("project-task", true);
                });
                list = list.child(option(item, None, name, current == Some(level), ""));
            }
        }
    }
    list
}

fn details(s: &Workspace, b: &Browser, p: Option<&Project>, compact: bool) -> El {
    let panel = s.panel.as_ref().unwrap();
    let mut col = col()
        .key("project-details")
        .instant_changes()
        .padding(if compact { 14. } else { 26. })
        .gap(if compact { 8. } else { 20. })
        .grow(1.)
        .min_w(0.)
        .shrink();
    if let Some(p) = p {
        let owner = p.target.session().rsplit_once('/').map(|(owner, _)| owner);
        let mut title = row()
            .key("project-title")
            .gap(14.)
            .center_y()
            .children(owner.map(|_| {
                project_icons::mark(s, p.target.session(), if compact { 36. } else { 44. })
            }))
            .child(
                rune::col()
                    .grow(1.)
                    .shrink()
                    .min_w(0.)
                    .gap(3.)
                    .child(
                        text(p.name().to_owned())
                            .font(strong(if compact { 18. } else { 22. }))
                            .color(rgb(ink()))
                            .truncate()
                            .help_when_truncated(p.target.session().to_owned()),
                    )
                    .children(owner.map(caption)),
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
    let open = if let Some(menu) = b.menu {
        choices(s, b, menu, p)
    } else if let Some(p) = p.filter(|p| !p.tasks.is_empty()) {
        tasks(p, compact)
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
    };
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
    let effort = b.effort(s);
    let compact_buttons = compact && effort.is_some();
    let controls = row()
        .center_y()
        .gap(if compact { 6. } else { 10. })
        .px(if compact { 8. } else { 12. })
        .pb(if compact { 8. } else { 12. })
        .child(menu_button(s, b, Menu::Host, compact_buttons))
        .child(menu_button(s, b, Menu::Agent, compact_buttons))
        .children(effort.map(|_| menu_button(s, b, Menu::Effort, compact_buttons)))
        .child(el().grow(1.))
        .child(start);
    let composer = rune::col()
        .key("project-composer")
        .fill(rgb(palette().surface_rail))
        .border(1., border_strong())
        .radius(14.)
        .continuous_corners()
        .focus_within_ring(1.5, -1.5, rgb(palette().focus_border))
        .child(task_field(s, compact))
        .child(controls);
    col.child(composer)
        .child(el().h(1.).fill(border_subtle()))
        .child(open)
}

pub fn dialog(s: &Workspace, viewport: [f32; 2]) -> El {
    let b = s.browser().unwrap();
    let rows = s.project_rows();
    let width = (viewport[0] - 32.).min(944.);
    let height = (viewport[1] - 36.).min(618.);
    let left = (width * 0.31).round();
    let compact = width < 840. || height < 540.;
    let header = row()
        .pl(12.)
        .pr(16.)
        .gap(8.)
        .h(if compact { 54. } else { 64. })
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
    let detail = details(s, b, b.selected(&rows), compact);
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
