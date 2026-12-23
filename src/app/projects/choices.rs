//! Where a new agent runs and what it runs with: the server, the model with its agent, and
//! the effort. The server names the models and efforts, so nothing here knows one by name.
use super::view::{caption, choose_server, control, field_key};
use super::*;
use crate::app::{
    bindings::{self, Input},
    machine_icons, program_icons,
    theme::*,
    widgets,
    widgets::glyph,
};
use rex_rune::{
    fuzzy,
    keymap::{self, Chord, Modifiers},
};
use rune::{Align, El, Key, KeyEvent, ScrollSpec, Side, Tx, col, el, row, text};
use rune_kit::TextInput;

/// Beside a server that gets the project once its agent starts there.
const CLONES: &str = "Will clone";

fn agent_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Codex => "Codex",
        Agent::Claude => "Claude Code",
        Agent::Agy => "Antigravity",
    }
}

fn agent_icon(agent: Agent, size: f32) -> El {
    widgets::program_tile(
        program_icons::program_icon(Some(agent_name(agent)), None, None),
        size,
    )
}

fn choose_agent(s: &mut Workspace, agent: Agent) {
    let Some(b) = s.browser_mut() else { return };
    b.selected = b.editing.clone();
    b.agent = agent;
    b.menu = None;
    s.panel.as_mut().unwrap().error = None;
}

// Choosing the default forgets the choice, so the project follows the server's default.
fn choose(s: &mut Workspace, agent: Agent, edit: impl Fn(&mut Pick, &Choices)) {
    let Some(b) = s.browser() else { return };
    let (Some(target), Some(choices)) = (
        b.editing.clone(),
        b.catalog(s).and_then(|c| c.choices(agent)),
    ) else {
        return;
    };
    let old = b.pick(s, agent);
    let mut pick = old.clone();
    edit(&mut pick, choices);
    if pick != old {
        s.update_history(|h| h.set_pick(&target, agent, &pick));
    }
    choose_agent(s, agent);
}

fn choose_model(s: &mut Workspace, agent: Agent, id: &str) {
    choose(s, agent, |pick, c| {
        pick.model = (id != c.model).then(|| id.to_owned())
    });
}

fn choose_effort(s: &mut Workspace, id: &str) {
    let Some(agent) = s.browser().map(|b| b.agent) else {
        return;
    };
    choose(s, agent, |pick, c| {
        pick.effort = (id != c.effort).then(|| id.to_owned())
    });
}

fn efforts(s: &Workspace, b: &Browser) -> Vec<Effort> {
    let pick = b.pick(s, b.agent);
    b.catalog(s)
        .map(|c| c.efforts(b.agent, &pick).cloned().collect())
        .unwrap_or_default()
}

/// None where the server doesn't name them.
fn models<'a>(s: &'a Workspace, b: &Browser, agent: Agent) -> &'a [Model] {
    b.catalog(s)
        .and_then(|c| c.choices(agent))
        .filter(|c| c.names_models())
        .map_or(&[], |c| &c.models)
}

fn agents<'a>(s: &'a Workspace, b: &Browser) -> &'a [Agent] {
    b.catalog(s).map_or(&[], |c| &c.agents)
}

fn cycle<T: PartialEq + Clone>(items: &[T], current: Option<&T>, reverse: bool) -> Option<T> {
    let Some(i) = items.iter().position(|item| Some(item) == current) else {
        return if reverse { items.last() } else { items.first() }.cloned();
    };
    let n = items.len();
    let next = if reverse { i + n - 1 } else { i + 1 };
    Some(items[next % n].clone())
}

/// Alt with a letter steps through a choice without leaving the field.
fn chord(letter: char, mac: char, shift: bool) -> Chord {
    // Leave Option available for typing on Mac.
    let command = keymap::command_key();
    Chord {
        modifiers: Modifiers {
            ctrl: command,
            alt: !command,
            shift,
            logo: false,
        },
        key: keymap::Key::Character(if command { mac } else { letter }),
    }
}

pub(super) fn shortcut(s: &mut Workspace, pressed: Input, reverse: bool) -> bool {
    let Some(b) = s.browser() else { return false };
    let is = |letter, mac| bindings::matches(&chord(letter, mac, reverse), pressed);
    let agent = b.agent;
    if is('s', 's') {
        // Cycling never reconnects a server or retries a failed read.
        let hosts: Vec<_> = s
            .hosts
            .iter()
            .filter(|h| h.catalog().is_some())
            .map(|h| h.id)
            .collect();
        if let Some(id) = cycle(&hosts, b.host.as_ref(), reverse).filter(|_| !pressed.repeat) {
            choose_server(s, id);
        }
    // Ctrl+A moves to the start of the line, and Ctrl+E to its end.
    } else if is('a', 'g') {
        let next = cycle(agents(s, b), Some(&agent), reverse);
        if let Some(agent) = next.filter(|_| !pressed.repeat) {
            choose_agent(s, agent);
        }
    } else if is('m', 'm') {
        let next = cycle(models(s, b, agent), b.model(s, agent), reverse).map(|m| m.id);
        if let Some(id) = next.filter(|_| !pressed.repeat) {
            choose_model(s, agent, &id);
        }
    } else if is('l', 'l') {
        let next = cycle(&efforts(s, b), b.effort(s, agent), reverse).map(|e| e.id);
        if let Some(id) = next.filter(|_| !pressed.repeat) {
            choose_effort(s, &id);
        }
    } else {
        return false;
    }
    true
}

impl Menu {
    /// The control that opens it, which gets the focus back.
    fn trigger(self) -> &'static str {
        match self {
            Menu::Host => "project-host",
            Menu::Model => "project-model",
            Menu::Effort => "project-effort",
        }
    }

    /// The control before or after it, or the task.
    fn neighbour(self, s: &Workspace, back: bool) -> &'static str {
        let effort = s.browser().is_some_and(|b| b.effort(s, b.agent).is_some());
        match (self, back) {
            (Menu::Host, false) | (Menu::Effort, true) => "project-model",
            (Menu::Model, false) if effort => "project-effort",
            (Menu::Model, true) => "project-host",
            _ => "project-task",
        }
    }
}

fn toggle(s: &mut Workspace, menu: Menu, tx: &mut Tx) {
    let Some(b) = s.browser() else { return };
    if b.menu == Some(menu) {
        s.browser_mut().unwrap().menu = None;
        tx.focus(menu.trigger(), true);
        return;
    }
    let current = match menu {
        Menu::Host => b.host.map(|id| format!("project-server:{}", id.0)),
        Menu::Effort => b
            .effort(s, b.agent)
            .map(|e| format!("project-level:{}", e.id)),
        Menu::Model => {
            let row = current_row(s, b);
            tx.scroll_center(format!("project-found:{row}"));
            s.edit_input(2).replace_text(String::new());
            s.browser_mut().unwrap().cursor = row;
            Some("project-find-model".into())
        }
    };
    s.browser_mut().unwrap().menu = Some(menu);
    tx.focus(current.unwrap_or_else(|| "project-options".into()), true);
}

fn value(label: &str) -> El {
    text(label.to_owned())
        .font(medium(13.))
        .color(rgb(ink()))
        .shrink()
        .truncate()
        .help_when_truncated(label.to_owned())
}

/// The line under the task: where the agent runs, what it runs with, and its start.
pub(super) fn controls(s: &Workspace, b: &Browser, start: El, compact: bool) -> El {
    let host = b
        .host
        .and_then(|id| s.host_index(id))
        .map(|i| &s.settings.hosts[i]);
    let host_name = host.map_or("Choose server", |h| h.label.as_str());
    let machine = host.filter(|_| !compact).map(|h| {
        let icon = machine_icons::icon(h.icon.as_deref());
        glyph(icon, 16., rgb(muted_on_popover()))
    });
    let agent = agent_name(b.agent);
    let model = b.model(s, b.agent).map_or(agent, |m| m.name.as_str());
    let [gap, server, effort, size] = if compact {
        [6., 108., 88., 12.]
    } else {
        [8., 144., 112., 13.]
    };
    let button = |menu: Menu, what: &str, label: &str, icon: Option<El>| {
        control(menu.trigger(), format!("{what}, {label}"), move |s, tx| {
            toggle(s, menu, tx)
        })
        .px(if compact { 6. } else { 8. })
        .gap(if compact { 4. } else { 8. })
        .h(36.)
        .radius(8.)
        .fill(if b.menu == Some(menu) {
            selection(false).0
        } else {
            tint(0.04)
        })
        .children(icon)
        .child(value(label).font(medium(size)).grow(1.))
        .child(glyph(
            &CHEVRON,
            if compact { 12. } else { 14. },
            rgb(muted_on_popover()),
        ))
    };
    let icon = agent_icon(b.agent, if compact { 16. } else { 20. });
    row()
        .key("project-controls")
        .center_y()
        .gap(gap)
        .child(button(Menu::Host, "Server", host_name, machine).w(server))
        .child(
            button(Menu::Model, agent, model, Some(icon))
                .grow(1.)
                .shrink()
                .min_w(0.),
        )
        .children(
            b.effort(s, b.agent)
                .map(|e| button(Menu::Effort, "Effort", &e.name, None).w(effort)),
        )
        .child(start)
}

fn option(
    id: String,
    icon: Option<El>,
    name: &str,
    info: &str,
    checked: bool,
    height: f32,
    action: impl Fn(&mut Workspace, &mut Tx) + 'static + Clone,
) -> El {
    let (fill, line) = selection(false);
    control(id, name.to_owned(), action)
        .focus_selected(checked)
        .hover(tint(0.))
        .focus_highlight(fill)
        .focus_ring(1., -1., line)
        .radius(7.)
        .px(8.)
        .gap(8.)
        .h(height)
        .children(icon)
        .child(value(name).grow(1.))
        .children((!info.is_empty()).then(|| caption(info)))
        .child(check(checked))
}

/// Its column stays when nothing is checked, so the words don't move.
fn check(on: bool) -> El {
    el().size(16., 16.)
        .children(on.then(|| glyph(&CHECK, 16., rgb(palette().match_ink))))
}

/// The open list, above the control that opened it.
pub(super) fn popover(
    s: &Workspace,
    b: &Browser,
    p: Option<&Project>,
    room: f32,
    compact: bool,
) -> Option<El> {
    let menu = b.menu?;
    let height = if compact { 32. } else { 36. };
    let (width, align, options) = match menu {
        Menu::Host => (264., Align::Start, server_options(s, b, p, height)),
        Menu::Model => return Some(finder(s, b, room, compact)),
        Menu::Effort => {
            let width = if compact { 184. } else { 200. };
            (width, Align::End, effort_options(s, b, height))
        }
    };
    let list = col()
        .key("project-options")
        .role("menu")
        .on_key_preview(move |s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx| {
            let next = match ev.key {
                Key::Escape => menu.trigger(),
                Key::Tab => menu.neighbour(s, ev.mods.shift),
                Key::Enter if tx.key_repeat() => return true,
                _ => return false,
            };
            s.browser_mut().unwrap().menu = None;
            tx.focus(next, true);
            true
        })
        .focus_group()
        .no_focus_follows()
        .min_h(0.)
        .shrink()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_margin(4.)
        .children(options);
    Some(
        surface(menu)
            .w(width)
            .child(list)
            .anchored_fit(menu.trigger(), Side::Top, align, 4.)
            .anchored_in("project-body")
            .anchored_margin(12.),
    )
}

fn surface(menu: Menu) -> El {
    glass(col().key("project-menu").padding(6.), 12., false)
        .label(match menu {
            Menu::Host => "Server",
            Menu::Model => "Model",
            Menu::Effort => "Effort",
        })
        .fill(rgb(crate::app::theme::popover()))
        .preserve_focus_on_press(true)
        .on_press(|_: &mut Workspace| {})
}

fn effort_options(s: &Workspace, b: &Browser, height: f32) -> Vec<El> {
    let current = b.effort(s, b.agent);
    let default = b.catalog(s).and_then(|c| c.choices(b.agent));
    efforts(s, b)
        .iter()
        .map(|e| {
            let id = e.id.clone();
            let info = if default.is_some_and(|c| c.effort == e.id) {
                "Default"
            } else {
                ""
            };
            option(
                format!("project-level:{id}"),
                None,
                &e.name,
                info,
                current == Some(e),
                height,
                move |s, tx| {
                    choose_effort(s, &id);
                    tx.focus("project-task", true);
                },
            )
        })
        .collect()
}

fn server_options(s: &Workspace, b: &Browser, p: Option<&Project>, height: f32) -> Vec<El> {
    let option = |(i, machine): (usize, &HostState)| {
        let id = machine.id;
        let config = &s.settings.hosts[i];
        let status = if !machine.model.connected {
            "Reconnect"
        } else if let Some(l) = machine.project_listing() {
            match l {
                Listing::Loading(_) => "Loading…",
                Listing::Failed(_) => "Retry",
                Listing::Ready(c, _)
                    if p.is_some_and(|p| s.clone_origin(c, &p.target).is_some()) =>
                {
                    CLONES
                }
                Listing::Ready(c, _) if p.is_some_and(|p| !c.offers(&p.target)) => {
                    if p.is_some_and(|p| p.target == Target::NoProject) {
                        "Project required"
                    } else {
                        "No checkout"
                    }
                }
                _ if s.settings.project_host.as_ref() == Some(&config.label) => "Default",
                _ => "",
            }
        } else {
            "Unavailable"
        };
        let icon = machine_icons::icon(config.icon.as_deref());
        option(
            format!("project-server:{}", id.0),
            Some(glyph(icon, 16., rgb(muted_on_popover()))),
            &config.label,
            status,
            b.host == Some(id),
            height,
            move |s, tx| {
                choose_server(s, id);
                if s.browser().is_some_and(|b| b.menu.is_none()) {
                    let keys = tx.focus_visible();
                    tx.focus(
                        if keys {
                            "project-model"
                        } else {
                            "project-task"
                        },
                        true,
                    );
                }
            },
        )
    };
    s.hosts.iter().enumerate().map(option).collect()
}

type Offer<'a> = (Agent, Option<&'a Model>);

/// The models of every agent that match the search, and an agent whose models the server
/// doesn't name.
fn rows<'a>(s: &'a Workspace, b: &Browser, query: &str) -> Vec<Offer<'a>> {
    let mut rows = Vec::new();
    for &agent in agents(s, b) {
        let models = models(s, b, agent);
        if models.is_empty() {
            rows.push((agent, None));
        }
        rows.extend(models.iter().map(|m| (agent, Some(m))));
    }
    rows.retain(|(agent, model)| {
        let name = model.map_or("", |m| &m.name);
        query.is_empty()
            || fuzzy::match_crisp(query, name).is_some()
            || fuzzy::match_crisp(query, &format!("{} {name}", agent_name(*agent))).is_some()
    });
    rows
}

/// Where the current model is among all of them.
fn current_row(s: &Workspace, b: &Browser) -> usize {
    let current = (b.agent, b.model(s, b.agent));
    let rows = rows(s, b, "");
    rows.iter().position(|r| *r == current).unwrap_or(0)
}

fn found<'a>(s: &'a Workspace, b: &Browser) -> Vec<Offer<'a>> {
    rows(s, b, &s.panel.as_ref().unwrap().inputs[2].text)
}

fn take(s: &mut Workspace, row: usize, tx: &mut Tx) {
    let Some(b) = s.browser() else { return };
    let Some(&(agent, model)) = found(s, b).get(row) else {
        return;
    };
    match model.map(|m| m.id.clone()) {
        Some(id) => choose_model(s, agent, &id),
        None => choose_agent(s, agent),
    }
    tx.focus("project-task", true);
}

fn finder_key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(b) = s.browser() else { return false };
    let rows = found(s, b);
    let back = matches!(ev.key, Key::Up | Key::Left);
    let row = match ev.key {
        Key::Escape | Key::Tab => {
            let next = if ev.key == Key::Tab {
                Menu::Model.neighbour(s, ev.mods.shift)
            } else {
                "project-model"
            };
            s.browser_mut().unwrap().menu = None;
            tx.focus(next, true);
            return true;
        }
        Key::Enter => {
            if !tx.key_repeat() {
                take(s, b.cursor, tx);
            }
            return true;
        }
        Key::Up | Key::Down => cycle(&rows, rows.get(b.cursor), back),
        // Nothing to move the caret over, so they go to the model last used with another agent.
        Key::Left | Key::Right
            if s.panel
                .as_ref()
                .is_some_and(|p| p.inputs[2].text.is_empty()) =>
        {
            let agent = rows.get(b.cursor).map(|(agent, _)| agent);
            cycle(agents(s, b), agent, back).map(|agent| (agent, b.model(s, agent)))
        }
        _ => return field_key(s, ev, tx),
    };
    if let Some(row) = rows.iter().position(|r| Some(*r) == row) {
        s.browser_mut().unwrap().cursor = row;
        tx.scroll_into_view(format!("project-found:{row}"));
        tx.instant();
    }
    true
}

const MODEL_HEIGHT: f32 = 32.;
const AGENT_HEIGHT: f32 = 36.;
/// The search with the line below it, and the padding of the list.
const SEARCH_HEIGHT: f32 = 57.;

/// The models of every agent, side by side where there is room. It covers the project and
/// its task, in a body `room` points high.
fn finder(s: &Workspace, b: &Browser, room: f32, compact: bool) -> El {
    let rows = found(s, b);
    let agents = agents(s, b);
    let width = rune::memo::window_layout("project-controls").map_or(425., |[_, _, w, _]| w);
    let columns = if compact { 1 } else { agents.len().max(1) };
    let column = (width - 12. - 8. * (columns - 1) as f32) / columns as f32;
    // The height of the full list, so the panel stays still while a search narrows it.
    let heights = agents.iter().map(|&agent| match models(s, b, agent).len() {
        0 => AGENT_HEIGHT,
        n => AGENT_HEIGHT + n as f32 * MODEL_HEIGHT,
    });
    let full = if compact {
        heights.sum::<f32>()
    } else {
        heights.fold(0., f32::max)
    };
    // Whole rows, so no heading is cut at the end of the list.
    let shown = ((room - 24. - SEARCH_HEIGHT - AGENT_HEIGHT) / MODEL_HEIGHT).floor();
    let height = SEARCH_HEIGHT + full.min(AGENT_HEIGHT + shown * MODEL_HEIGHT);
    let groups = agents.iter().map(|&agent| {
        let name = agent_name(agent);
        let models = rows.iter().enumerate().filter(|(_, r)| r.0 == agent);
        let named = models.clone().any(|(_, r)| r.1.is_some());
        let heading = row()
            .key(format!("project-group:{name}"))
            .h(AGENT_HEIGHT)
            .px(8.)
            .gap(8.)
            .center_y()
            .fill(rgb(crate::app::theme::popover()))
            .child(agent_icon(agent, 20.))
            .child(value(name).font(strong(13.)))
            .sticky_top(0.);
        col()
            .w(column)
            .children(named.then_some(heading))
            .children(models.map(|(i, r)| model_row(s, b, i, *r)))
    });
    let list = if compact { col() } else { row().gap(8.) };
    let list = if rows.is_empty() {
        list.child(
            row()
                .grow(1.)
                .h(48.)
                .center()
                .child(caption("No matching models")),
        )
    } else {
        list.children(groups)
    };
    let panel = s.panel.as_ref().unwrap();
    let search = TextInput::new(&panel.inputs[2])
        .label(panel.fields[2].0.clone())
        .placeholder(panel.fields[2].1.clone())
        .active_descendant(Some(format!("project-found:{}", b.cursor)))
        .text_style(ui(13.))
        .height(36.)
        .plain()
        .width(None)
        .leading_icon(&SEARCH)
        .leading_icon_size(16.)
        .on_edit(|s: &mut Workspace| s.edit_input(2))
        .on_change(|s: &mut Workspace, tx: &mut Tx| {
            let Some(b) = s.browser() else { return };
            let all = s
                .panel
                .as_ref()
                .is_some_and(|p| p.inputs[2].text.is_empty());
            let row = if all { current_row(s, b) } else { 0 };
            s.browser_mut().unwrap().cursor = row;
            tx.scroll_into_view(format!("project-found:{row}"));
        })
        .on_key(finder_key)
        .build(palette().kit())
        .key("project-find-model");
    surface(Menu::Model)
        .w(width)
        .h(height)
        .anchored("project-controls", Side::Top, Align::Start, 4.)
        .anchored_in("project-body")
        .anchored_margin((room - height) / 2.)
        .child(search)
        .child(el().h(1.).mx(8.).my(4.).fill(border_subtle()))
        .child(
            // The thumb runs in the padding beside the rows.
            col()
                .min_h(0.)
                .shrink()
                .child(
                    col()
                        .key("project-options")
                        .min_h(0.)
                        .shrink()
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .on_scroll_offset(s.switcher_fx.auto_thumb(-4., 3.))
                        .scroll_edge_fade(10.)
                        .scroll_margin(4.)
                        .child(list),
                )
                .child(s.switcher_fx.thumb_el().key("project-models-thumb").inert()),
        )
}

fn model_row(s: &Workspace, b: &Browser, i: usize, (agent, model): Offer) -> El {
    let (fill, line) = selection(false);
    let default = b.catalog(s).and_then(|c| c.choices(agent));
    let default = model.is_some_and(|m| default.is_some_and(|c| c.model == m.id));
    let label = model.map_or(agent_name(agent), |m| &m.name);
    let item = control(format!("project-found:{i}"), label, move |s, tx| {
        take(s, i, tx)
    })
    .tab_index(-1)
    .radius(7.)
    .px(8.)
    .gap(8.)
    .h(if model.is_some() {
        MODEL_HEIGHT
    } else {
        AGENT_HEIGHT
    })
    .children(model.is_none().then(|| agent_icon(agent, 20.)))
    .child(value(label).grow(1.))
    .children(default.then(|| caption("Default")))
    .child(check((agent, model) == (b.agent, b.model(s, b.agent))));
    if i == b.cursor {
        item.fill(fill).border(1., line)
    } else {
        item
    }
}
