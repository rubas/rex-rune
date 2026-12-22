//! Panes that Rex's file tools and Lua plugins draw, and the notes in the place of a pane we
//! can't draw. Which blocks those are is `rex_rune::connection::blocks`.
use super::{activity::default_pane_label, splits::SplitWay, theme::*, workspace::Workspace};
use rex_rune::connection::{
    HostModel,
    blocks::{FILE_BROWSER, FILE_VIEWER, draws_terminal, is_foreign, kinds},
    perform::sanitize_text,
};
use rexrs::api::session::{LayerBlock, Window};
use rune::{Align, El, col, text};
use serde_json::json;
use std::borrow::Cow;

/// The icon of a pane no program runs in: Rex draws it, itself or for a plugin.
pub(super) fn icon_name(model: &HostModel, block: &str) -> Option<String> {
    let block = model.block(block)?;
    is_foreign(block).then(|| "rex".into())
}

/// A tab without a single terminal: nothing in it can work, wait or finish.
pub(super) fn only_tools(window: &Window) -> bool {
    let mut blocks = window.layers.iter().flat_map(|l| &l.blocks).peekable();
    blocks.peek().is_some() && blocks.all(is_foreign)
}

/// Why a connected server's pane shows no screen; none when its terminal is on the way.
pub(super) fn problem(model: &HostModel, block: &LayerBlock) -> Option<(String, String)> {
    let id = block.block_id.as_deref()?;
    let down = block.availability.as_ref();
    let down = down.filter(|a| a.state != "starting");
    if down.is_none() && (draws_terminal(block) || !is_foreign(block)) {
        return None;
    }
    let label = block
        .label
        .as_deref()
        .filter(|_| !default_pane_label(block));
    let title = model.tool_title(id).or(label.map(Into::into));
    let name = title.map(|title| sanitize_text(&title, 60));
    if let Some(down) = down {
        let why = sanitize_text(down.message.as_deref().unwrap_or(&down.reason), 160);
        let mut letters = why.chars();
        let first = letters.next().map(|c| c.to_uppercase().to_string());
        let why = first.unwrap_or_default() + letters.as_str().trim_end_matches('.');
        return Some((
            format!("{} isn't running", name.as_deref().unwrap_or("This pane")),
            format!("{why}. We'll show it here as soon as it's back."),
        ));
    }
    let why = if model
        .protocol
        .api_revision_at_least(kinds::MIN_API_REVISION)
    {
        "It has no terminal view. You can still move or close this pane."
    } else {
        "This server's Rex can't tell us how to draw it. Updating Rex there may help."
    };
    let name = name.as_deref().unwrap_or("this pane");
    Some((format!("We can't show {name} here"), why.into()))
}

/// What stands in a pane instead of a terminal.
pub(super) fn note(model: &HostModel, block: &str, width: f32) -> Option<El> {
    let (title, why) = problem(model, model.block(block).filter(|_| model.connected)?)?;
    let room = (width - 32.).clamp(0., 320.);
    let line = |words: String, font, ink| {
        text(words)
            .font(font)
            .color(rgb(ink))
            .align(Align::Center)
            .max_w(room)
    };
    Some(
        col()
            .key(format!("pane-note:{block}"))
            .grow(1.)
            .center()
            .gap(6.)
            .child(line(title, medium(13.), ink()))
            .child(line(why, ui(12.), muted())),
    )
}

/// The row that opens a kind of pane.
pub(super) fn open_label(kind: &kinds::Kind) -> Cow<'static, str> {
    match kind.flavor.as_str() {
        FILE_BROWSER => "Open file browser".into(),
        FILE_VIEWER => "Open file viewer".into(),
        _ => format!("Open {}", kind.title).into(),
    }
}

impl Workspace {
    /// Open a block of `flavor` beside the focused pane, or in a tab of its own when there is
    /// none. The file tools start in that pane's folder.
    pub(super) fn open_kind(&mut self, flavor: &str) {
        if self.input_waits_for_pane() {
            return;
        }
        self.exit_copy_mode();
        let Some(session) = self.model().selected.clone() else {
            return;
        };
        let from = self.input_block();
        let layout = json!({"block":{"flavor":flavor}});
        let (method, payload) = match from.as_deref() {
            Some(block) => (
                "session.new_split",
                self.split_payload(self.active, block, SplitWay::BestFit, layout),
            ),
            None => ("session.new_window", json!({"layout":layout,"focus":true})),
        };
        // A plugin has no option for a folder.
        let folder_of = from.filter(|_| [FILE_BROWSER, FILE_VIEWER].contains(&flavor));
        self.open_terminal(self.active, method, payload, &session, folder_of.as_deref());
    }
}
