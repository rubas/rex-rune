//! Bottom-rail host details. The session count is the live list, even if
//! this host does not publish its memory and load counters.
use super::{
    machine_icons,
    theme::*,
    widgets::glyph,
    workspace::{HostId, Workspace},
};
use rex_rune::connection::{
    HostCommand,
    server_usage::{self, Usage},
};
use rune::{El, Span, col, el, row, text};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Preview {
    hover: Option<(HostId, Instant)>,
    focus: Option<(HostId, Instant)>,
}

fn show(s: &mut Workspace, id: HostId, inside: bool, keyboard: bool) {
    let Some(index) = s.host_index(id) else {
        return;
    };
    let target = if keyboard {
        &mut s.usage_preview.focus
    } else {
        &mut s.usage_preview.hover
    };
    if !inside || !s.hosts[index].model.connected {
        if target.is_some_and(|(host, _)| host == id) {
            *target = None;
        }
        return;
    }
    let model = &s.hosts[index].model;
    let now = Instant::now();
    *target = Some((id, now));
    if model.offers_lua_action(server_usage::ACTION) && Usage::current(model, now).is_none() {
        s.send(
            index,
            HostCommand::ReadServerUsage {
                epoch: model.connection_epoch,
            },
        );
    }
}

pub(super) fn watch(button: El, id: HostId) -> El {
    button
        .on_hover_change(move |s: &mut Workspace, entered, _| show(s, id, entered, false))
        .hover_delays(Duration::from_millis(250), Duration::ZERO)
        .on_focus_change(move |s: &mut Workspace, focused, _| show(s, id, focused, true))
}

fn field(name: &'static str, value: String) -> El {
    let capacity = value
        .find('/')
        .map(|i| Span::new(i, value.len()).color(rgb(muted_on_popover())));
    row()
        .h(18.)
        .center_y()
        .gap(4.)
        .child(text(name).font(ui(12.)).color(rgb(muted_on_popover())))
        .child(el().grow(1.))
        .child(
            text(value)
                .font(medium(12.))
                .color(rgb(ink()))
                .spans(capacity.into_iter().collect::<Vec<_>>())
                .truncate(),
        )
}

fn meter(name: &'static str, value: String, ratio: f64) -> El {
    let fill = ratio.min(1.) as f32;
    col().gap(4.).child(field(name, value)).child(
        row()
            .h(4.)
            .radius(2.)
            .fill(tint(0.1))
            .child(el().grow(fill).h_full().radius(2.).fill(rgb(accent())))
            .child(el().grow(1. - fill)),
    )
}

pub(super) fn card(s: &Workspace) -> Option<El> {
    let (id, since) = s.usage_preview.hover.or(s.usage_preview.focus)?;
    let index = s.host_index(id)?;
    let host = &s.hosts[index].model;
    if s.panel.is_some() || !host.connected {
        return None;
    }
    let config = &s.settings.hosts[index];
    let sample = Usage::current(host, since);
    let height = if sample.is_some() { 144. } else { 74. };
    let mut card = col()
        .key("server-usage")
        .transition(no_presence())
        .instant_changes()
        .motion(STILL)
        .pin(Some(9.), Some(-height - 9.), Some(9.), None)
        .h(height)
        .px(13.)
        .py(13.)
        .gap(9.)
        .fill(rgb(popover()))
        .radius(10.)
        .border(1., border_strong())
        .box_shadow(shadow(0., 4., 16., drop_shadow(0.45)))
        .inert()
        .child(
            row()
                .h(20.)
                .center_y()
                .gap(7.)
                .child(glyph(
                    machine_icons::icon(config.icon.as_deref()),
                    16.,
                    rgb(ink()),
                ))
                .child(
                    text(config.label.clone())
                        .font(medium(14.))
                        .color(rgb(ink()))
                        .truncate(),
                ),
        )
        .child(field("Sessions", host.sessions.len().to_string()));
    if let Some(u) = sample {
        const GIB: f64 = 1_073_741_824.;
        let cpus = u.cpus;
        let load = format!(
            "{:.2} / {cpus} {}",
            u.load,
            if cpus == 1 { "CPU" } else { "CPUs" }
        );
        let memory = format!(
            "{:.1} / {:.1} GiB",
            u.used as f64 / GIB,
            u.total as f64 / GIB
        );
        card = card
            .child(meter("1m load", load, u.load / f64::from(cpus)))
            .child(meter("RAM", memory, u.used as f64 / u.total as f64));
    }
    Some(card)
}
