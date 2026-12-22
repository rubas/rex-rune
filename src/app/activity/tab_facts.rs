//! What a tab's programs say about themselves, for the list by state.
use super::*;

/// What a tab calls itself: its chosen name, or for a default label, its focused program's
/// terminal title (or generated program and directory, when preferred). None while it has only
/// a default label.
pub fn own_name(model: &HostModel, window: &session::Window, generated: bool) -> Option<String> {
    let title = if default_title(window) {
        focused_block(window).and_then(|b| model.shown_title(b, generated))?
    } else {
        Cow::Borrowed(window.label.as_deref()?)
    };
    // Toolbar, sidebar, menus and close prompts share one display title.
    // Rename still edits the server's original label.
    Some(sanitize_text(&title, 160))
}

/// A sibling pane is not a parent tab.
pub fn tab_facts(model: &HostModel, window: &session::Window) -> Facts {
    let mut facts = focused_block(window)
        .map(|b| model.facts(b))
        .unwrap_or_default();
    if facts
        .opener
        .as_deref()
        .is_some_and(|opener| blocks(window).any(|b| b == opener))
    {
        facts.opener = None;
    }
    facts
}

/// The pane of `window` whose program waits for the person: the pane of the record that
/// speaks for the tab ([`tab_activity`]), so it is the question the tab's row shows.
pub fn waiting_block(model: &HostModel, window: &session::Window) -> Option<String> {
    let records = |block: &str| model.activity.get(block).into_iter().flat_map(statuses);
    let top =
        deciding(blocks(window).flat_map(records)).filter(|r| r.state == ProgramState::Blocked)?;
    blocks(window)
        .find(|block| records(block).any(|r| std::ptr::eq(r, top)))
        .map(str::to_owned)
}
