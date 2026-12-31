//! The card over the dimmed window: the text, the pictures and the recording below it, then where it
//! runs and Send.
use super::choice::{Offer, agents};
use super::images::{HEIGHT, is_image};
use super::*;
use crate::app::{
    input, machine_icons,
    platform::keys,
    popups::overlay,
    projects::{agent_icon, agent_name},
};
use rex_rune::connection::projects::{Agent, Effort};
use rune::{Align, Icon, Key, KeyEvent, ScrollSpec, Side, col, el, row, text};
use rune_kit::{TextArea, TextAreaMetrics};

const WIDTH: f32 = 680.;
/// Around the text and the recording.
const INSET: f32 = 24.;
/// Around the row of buttons, whose ink then stands below the text.
const EDGE: f32 = 12.;
const LINE: f32 = 27.;
const RECORDING: f32 = 52.;
const ROW: f32 = 34.;
/// How many models show before the list scrolls.
const ROWS: f32 = 6.;
/// What the menu of agents has around its models.
const MENU: f32 = 140.;

const AUTO_SERVER: &str = "Auto server";

pub(super) fn row_key(row: usize) -> String {
    format!("task-row:{row}")
}

fn soft() -> rune::Color {
    rgb(muted_on_popover())
}

fn key(s: &mut Workspace, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.task_menu_key(ev, tx) {
        return true;
    }
    if ev.key == Key::Escape
        || keys::window_menu_key(&ev.key, ev.mods) == Some(keys::WindowMenuKey::Close)
    {
        // Held, the key that closed a menu doesn't take the task as well.
        if !tx.key_repeat() {
            s.close_task(tx);
        }
        return true;
    }
    // The field's own keys. The shortcut for Paste gets there through the window.
    if ev.edit_command() == Some('v') {
        input::consume_key(s, ev, tx);
        if !tx.key_repeat() {
            s.paste_into_task(tx);
        }
        return true;
    }
    if ev.key == Key::Enter && !ev.mods.shift && !ev.mods.alt {
        if !tx.key_repeat() {
            s.send_task(tx);
        }
        return true;
    }
    input::global_key(s, ev, tx)
}

fn close_menu(s: &mut Workspace, tx: &mut Tx) {
    s.open_task_menu(None, tx);
}

fn field(s: &Workspace, c: &Composer, height: f32) -> El {
    let panel = s.panel.as_ref().unwrap();
    let mut kit = palette().kit().clone();
    let padding = 8.;
    kit.metrics.text_area = Some(TextAreaMetrics {
        style: ui(18.).lh(LINE),
        padding,
    });
    // At most a third of the window, in whole lines.
    let lines = ((height * 0.34 - 28.) / LINE).floor().max(2.);
    let input = TextArea::new(&panel.inputs[0])
        .label(panel.fields[0].0.clone())
        .placeholder(match (&c.listens, &c.recording) {
            (Some(_), _) => "Listening… or just type",
            (None, Some(_)) => "Add to your note",
            (None, None) => "What’s the task?",
        })
        .width(None)
        .plain()
        .auto_grow(2, lines as usize)
        .scroll_bar(true)
        .on_edit(|s: &mut Workspace| s.edit_input(0))
        .on_change(|s: &mut Workspace, _: &mut Tx| s.typed_into_task())
        .on_key(key)
        .build(&kit)
        .key(TEXT);
    col()
        .pt(20. - padding)
        .px(INSET - padding)
        .child(input)
        .on_any_press(|s: &mut Workspace, _, at: rune::PointerEvent, tx| {
            if (0. ..at.w).contains(&at.x) && (0. ..at.h).contains(&at.y) {
                close_menu(s, tx);
            }
        })
}

fn figures(length: Duration) -> El {
    text(voice_level::clock(length)).font_features([look::TABULAR])
}

fn image(image: &Image) -> El {
    let (id, width) = (image.id, image.width());
    let remove = control(
        format!("task-image-remove:{id}"),
        "Remove picture",
        move |s, _| s.remove_task_image(id),
    )
    .tab_index(-1)
    .absolute(width - 24., 4.)
    .size(20., 20.)
    .center()
    .radius(10.)
    .fill(rgb(popover()))
    .hover(rgb(mix(ink(), popover(), 0.15)))
    .help("Remove picture")
    .child(glyph(&look::REMOVE, 11., rgb(ink())));
    el().key(format!("task-image:{id}"))
        .role("img")
        .label("Picture")
        .size(width, HEIGHT)
        .radius(10.)
        .border(1., border_strong())
        .pixels(&image.small)
        .child(remove)
}

fn images(c: &Composer) -> Option<El> {
    let images = row().key("task-images").flex_wrap().gap(8.);
    (!c.images.is_empty()).then(|| {
        images
            .px(INSET)
            .pt(4.)
            .pb(8.)
            .children(c.images.iter().map(image))
    })
}

/// The recording that goes along.
fn kept(recording: &Recording) -> El {
    let remove = control("task-remove", "Remove recording", |s, _| {
        if let Some(c) = &mut s.voice_task.composer {
            c.recording = None;
        }
    })
    .tab_index(-1)
    .size(22., 22.)
    .center()
    .radius(11.)
    .help("Remove recording")
    .child(glyph(&look::REMOVE, 12., rgb(ink())));
    row()
        .key("task-kept")
        .h(28.)
        .pl(10.)
        .pr(4.)
        .gap(8.)
        .center_y()
        .radius(14.)
        .fill(rgb(accent()).alpha(0.2))
        .child(
            figures(recording.length)
                .font(medium(14.))
                .color(rgb(ink())),
        )
        .child(remove)
}

fn error(s: &Workspace) -> Option<El> {
    let error = s.panel.as_ref()?.error.as_ref()?;
    let error = text(error.clone())
        .key("task-error")
        .role("alert")
        .font(medium(13.).lh(18.))
        .color(rgb(danger()))
        .wrap()
        .shrink()
        .min_w(0.);
    Some(error)
}

fn recording(s: &Workspace, c: &Composer) -> El {
    let line = row()
        .key("task-recording")
        .h(RECORDING)
        .px(INSET)
        .gap(14.)
        .center_y();
    if let Some(Listens { level, .. }) = &c.listens {
        let time = figures(level.length())
            .key("task-time")
            .font(strong(14.))
            .color(rgb(ink()));
        return line.child(voice_level::wide(s, level)).child(time);
    }
    let again = control("task-record", "Record", |s, _| s.listen_to_task())
        .tab_index(-1)
        .size(SIZE, SIZE)
        .center()
        .radius(SIZE / 2.)
        // Its ink stands below the text.
        .ml(-12.)
        .help("Record")
        .child(glyph(&look::MIC, 17., soft()));
    let kept = c.recording.as_ref().map(kept);
    line.child(again).children(kept).children(error(s))
}

/// A button that opens the menu below it.
fn chip(c: &Composer, id: &'static str, label: String, help: &str, menu: Menu) -> El {
    let open = c.menu == Some(menu);
    let chip = control(id, label, move |s, tx| {
        s.open_task_menu((!open).then_some(menu), tx)
    })
    .tab_index(-1)
    .expanded(open)
    .h(SIZE)
    .pl(12.)
    .pr(10.)
    .gap(8.)
    .radius(SIZE / 2.)
    .shrink()
    .min_w(0.);
    if open {
        chip.fill(tint(0.08))
    } else {
        // Over an open menu it would hide the first row.
        chip.help(help.to_owned())
    }
}

fn chevron() -> El {
    glyph(&CHEVRON, 14., soft())
}

fn server_icon(s: &Workspace, index: Option<usize>) -> &'static Icon {
    index.map_or(&look::SPARKLE, |i| {
        machine_icons::icon(s.settings.hosts[i].icon.as_deref())
    })
}

fn server_name(s: &Workspace, index: Option<usize>) -> String {
    index.map_or(AUTO_SERVER.into(), |i| s.settings.hosts[i].label.clone())
}

fn server_chip(s: &Workspace, c: &Composer) -> Option<El> {
    s.task_servers().next()?;
    let server = s.task_server(&c.choice);
    let name = server_name(s, server);
    let label = format!("Server: {name}");
    let chip = chip(c, "task-server", label, "Server · Tab", Menu::Server)
        .max_w(200.)
        .child(glyph(server_icon(s, server), 17., rgb(ink())))
        .child(text(name).font(medium(14.)).color(rgb(ink())).truncate())
        .child(chevron());
    Some(chip)
}

fn agent_chip(c: &Composer, offer: &Offer) -> El {
    let name = agent_name(offer.agent);
    let effort = offer.effort.map(|e| e.name.clone());
    let label = format!(
        "Agent: {name}, {} {}",
        offer.model.name,
        effort.as_deref().unwrap_or_default()
    );
    let help = "Agent and model · Tab twice";
    chip(c, "task-agent", label, help, Menu::Agent)
        .child(agent_icon(offer.agent, 20.))
        .child(
            text(offer.model.name.clone())
                .font(medium(14.))
                .color(rgb(ink()))
                .truncate(),
        )
        .children(effort.map(|e| text(e).font(medium(14.)).color(soft())))
        .child(chevron())
}

fn send(s: &Workspace, c: &Composer) -> El {
    let ready = c.listens.is_some() || s.has_task(c);
    let keys = s.shortcut_help("Enter", ACTION).replace(" · ", " or ");
    let send = control("task-send", "Send", |s, tx| s.send_task(tx))
        .tab_index(-1)
        .h(SIZE)
        .px(16.)
        .radius(SIZE / 2.)
        .fill(rgb(accent()))
        .hover(rgb(mix(popover(), accent(), 0.12)))
        .help(format!("Send · {keys}"))
        .child(text("Send").font(medium(14.)).color(rgb(on_accent())));
    if ready {
        send
    } else {
        send.opacity(0.45).disabled(true)
    }
}

fn line() -> El {
    el().h(1.).fill(border_subtle())
}

fn menu(id: &'static str, label: &str, width: f32) -> El {
    // On the dark card a shadow alone hardly shows its edge.
    let raised = if palette().dark {
        mix(ink(), popover(), 0.04)
    } else {
        popover()
    };
    glass(col().key("task-menu").padding(6.), 14., false)
        .label(label.to_owned())
        .fill(rgb(raised))
        .w(width)
        .preserve_focus_on_press(true)
        .on_press(|_: &mut Workspace| {})
        .anchored_fit(id, Side::Bottom, Align::Start, 6.)
}

fn menu_row(i: usize, at: usize, name: &str, icon: Option<&'static Icon>, chosen: bool) -> El {
    let color = rgb(if chosen { palette().match_ink } else { ink() });
    let row = control(row_key(i), name.to_owned(), move |s, tx| {
        s.click_task_row(i, tx)
    })
    .tab_index(-1)
    .a11y_selected(chosen)
    .h(ROW)
    .px(12.)
    .gap(10.)
    .radius(8.)
    .children(icon.map(|icon| glyph(icon, 17., color)))
    .child(
        text(name.to_owned())
            .font(if chosen { medium(14.) } else { ui(14.) })
            .color(color)
            .truncate(),
    );
    if i == at { row.fill(tint(0.08)) } else { row }
}

/// Scrolls where the window is too low for all rows.
fn list(s: &Workspace, rows: impl IntoIterator<Item = El>) -> El {
    let rows = col()
        .key("task-rows")
        .min_h(0.)
        .shrink()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_scroll_offset(s.switcher_fx.auto_thumb(-4., 3.))
        .child(col().children(rows));
    col()
        .min_h(0.)
        .max_h(ROWS * ROW)
        .shrink()
        .child(rows)
        .child(s.switcher_fx.thumb_el().key("task-rows-thumb").inert())
}

fn server_menu(s: &Workspace, c: &Composer) -> El {
    let chosen = s.task_server(&c.choice);
    let servers = std::iter::once(None).chain(s.task_servers().map(Some));
    let rows = servers.enumerate().map(|(i, server)| {
        let icon = server_icon(s, server);
        menu_row(
            i,
            c.row,
            &server_name(s, server),
            Some(icon),
            server == chosen,
        )
    });
    menu("task-server", "Server", 220.).child(list(s, rows))
}

fn agent_tab(agent: Agent, chosen: bool) -> El {
    let name = agent_name(agent);
    let tab = control(format!("task-agent:{name}"), name, move |s, tx| {
        s.choose_task_agent(agent, tx)
    })
    .tab_index(-1)
    .a11y_selected(chosen)
    .h(36.)
    .px(6.)
    .gap(7.)
    .grow(1.)
    .center()
    .radius(8.)
    .child(agent_icon(agent, 20.))
    .child(
        text(name)
            .font(medium(13.))
            .color(if chosen { rgb(ink()) } else { soft() }),
    );
    if chosen { tab.fill(tint(0.11)) } else { tab }
}

fn effort_tab(effort: &Effort, chosen: bool) -> El {
    let id = effort.id.clone();
    let tab = control(
        format!("task-effort:{id}"),
        effort.name.clone(),
        move |s, _| s.choose_task_effort(id.clone()),
    )
    .tab_index(-1)
    .a11y_selected(chosen)
    .h(30.)
    .px(5.)
    .grow(1.)
    .center()
    .radius(8.)
    .child(
        text(effort.name.clone())
            .font(medium(12.))
            .color(if chosen { rgb(on_accent()) } else { soft() }),
    );
    if chosen {
        tab.fill(rgb(accent())).hover(rgb(accent()))
    } else {
        tab
    }
}

fn agent_menu(s: &Workspace, c: &Composer, offer: &Offer) -> El {
    let tabs = agents(offer.catalog).map(|agent| agent_tab(agent, agent == offer.agent));
    let models = offer.models.iter().enumerate();
    let rows = models.map(|(i, m)| menu_row(i, c.row, &m.name, None, m == offer.model));
    let (efforts, effort) = offer.efforts(c.row);
    let menu = menu("task-agent", "Agent and model", 372.)
        .child(row().gap(2.).children(tabs))
        .child(line().my(6.))
        .child(list(s, rows));
    if efforts.is_empty() {
        return menu;
    }
    let caption = text("Effort").font(medium(12.).lh(16.)).color(soft());
    let efforts = efforts
        .into_iter()
        .map(|e| effort_tab(e, Some(e) == effort));
    menu.child(line().mt(6.))
        .child(row().px(12.).pt(10.).pb(6.).child(caption))
        .child(row().gap(2.).children(efforts))
}

pub fn view(s: &Workspace, [width, height]: [f32; 2]) -> El {
    let Some(c) = &s.voice_task.composer else {
        return overlay();
    };
    let offer = s.task_offer(&c.choice);
    let buttons = row()
        .key("task-buttons")
        .pt(10.)
        .pb(EDGE)
        .px(EDGE)
        .gap(4.)
        .center_y()
        .children(server_chip(s, c))
        .children(offer.as_ref().map(|offer| agent_chip(c, offer)))
        .child(el().grow(1.))
        .child(send(s, c));
    // A bit above the middle, but the higher of the menus has to fit below.
    let images = images(c);
    let shown = images.as_ref().map_or(0., |_| 4. + HEIGHT + 8.);
    let card = 20. + 2. * LINE + 8. + shown + RECORDING + 8. + 10. + SIZE + EDGE;
    let top = (height - card - MENU - ROWS * ROW - 16.)
        .min(height * 0.17)
        .max(16.);
    let card = col()
        .key("dialog")
        .role("dialog")
        .label(NAME)
        .absolute(((width - WIDTH) / 2.).max(16.), top)
        .w(WIDTH.min(width - 32.))
        .fill(rgb(popover()))
        .border(1., border_strong())
        .radius(20.)
        .continuous_corners()
        .box_shadow(shadow(0., 24., 70., drop_shadow(0.6)))
        .transition(pop_in())
        .preserve_focus_on_press(true)
        .on_press(close_menu)
        .on_drop_files(|s: &mut Workspace, files, _| s.drop_on_task(files))
        .accepts_files(is_image)
        .child(field(s, c, height))
        .children(images)
        // The wave of a recording leaves no room for it.
        .children(
            c.listens
                .as_ref()
                .and(error(s))
                .map(|e| row().px(INSET).child(e)),
        )
        .child(recording(s, c))
        .child(line().mt(8.))
        .child(buttons);
    let scrim = el()
        .key("scrim")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .fill(scrim())
        .preserve_focus_on_press(true)
        .on_press(close_menu);
    let menu = match c.menu {
        Some(Menu::Server) => Some(server_menu(s, c)),
        Some(Menu::Agent) => offer.map(|offer| agent_menu(s, c, &offer)),
        None => None,
    };
    overlay()
        .modal(false, |s: &mut Workspace| s.cancel_panel_quiet())
        .child(scrim)
        .child(card)
        .children(menu)
}
