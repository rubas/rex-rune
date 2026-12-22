//! Auto Grid in the toolbar: the Ready pill and how many slots to show.
use super::*;

/// Clean `Ready` pill shown on `<= 1440pt` Auto-Grid viewports where the sidebar rail is
/// auto-collapsed; clicking temporarily reveals/hides the rail without mutating settings.
pub fn ready_rail_pill(s: &Workspace) -> Option<El> {
    if !s.rail_auto_collapsed() {
        return None;
    }
    let p = palette();
    let active = s.slots.rail_peek;
    let folded = s.slots.folded.len();
    let help = if folded > 0 {
        format!("Show ready sessions rail ({folded} folded)")
    } else {
        "Show ready sessions rail".to_owned()
    };
    let mut pill = row()
        .key("ready-rail-pill")
        .role("button")
        .label(if folded > 0 {
            format!("Ready · {folded} folded")
        } else {
            "Ready".to_owned()
        })
        .h(28.)
        .px(10.)
        .gap(5.)
        .center_y()
        .radius(8.)
        .help(help)
        .on_press(|s: &mut Workspace, tx: &mut Tx| {
            s.toggle_rail_peek(tx);
            tx.blur();
        })
        .child(text("Ready").font(medium(11.5)).color(rgb(if active {
            ink()
        } else {
            p.muted_on_track
        })));
    if folded > 0 {
        pill = pill.child(
            text(format!("+{folded}"))
                .key("ready-folded-count")
                .font(medium(10.5))
                .color(rgb(p.warning_on_chip)),
        );
    }
    let pill = if active {
        pill.fill(rgb(p.surface_active_tab))
            .border(1., border_strong())
    } else {
        pill.hover(tint(0.08))
    };
    Some(chip_press(chip(pill)))
}

/// Compact `2 | 4 | 6` Auto-Grid cap switcher in the toolbar on wide viewports.
pub fn autogrid_cap_switcher(s: &Workspace) -> Option<El> {
    let current = s.slots.auto_grid_cap()?;
    if s.rail_auto_collapsed() {
        return None;
    }
    let p = palette();
    let mut track = row()
        .key("autogrid-cap-switcher")
        .h(28.)
        .px(2.)
        .gap(2.)
        .center_y()
        .radius(8.)
        .fill(rgb(p.surface_track));
    for cap in [
        rex_rune::slots::AutoGridCap::Two,
        rex_rune::slots::AutoGridCap::Four,
        rex_rune::slots::AutoGridCap::Six,
    ] {
        let active = current == cap;
        let label = cap.as_u8().to_string();
        let mut item = row()
            .key(format!("autogrid-cap:{}", cap.as_u8()))
            .role("button")
            .label(format!("Auto-grid {label} slots"))
            .help(format!("Show up to {label} slots in auto-grid"))
            .h(24.)
            .px(8.)
            .center()
            .radius(6.)
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                s.set_auto_grid_cap(cap, tx);
                tx.blur();
            })
            .child(text(label).font(medium(11.5)).color(rgb(if active {
                ink()
            } else {
                p.muted_on_track
            })));
        if active {
            item = item
                .fill(rgb(p.surface_active_tab))
                .border(1., border_strong());
        } else {
            item = item.hover(tint(0.08));
        }
        track = track.child(item);
    }
    Some(chip_press(track))
}
