//! What a tab's programs say about themselves, for the list by state.
use super::*;
use rex_rune::connection::titles::row_name;

/// The pane a tab goes by, for its name, project, folder and icon: its agent, wherever the
/// focus is, so a shell or a tool beside it never renames the tab. The focused pane comes first
/// among several agents, and speaks for a tab without one. An agent that another agent of the
/// tab opened is that one's helper.
pub fn naming_block<'a>(model: &HostModel, window: &'a session::Window) -> Option<&'a str> {
    let focused = focused_block(window)?;
    if blocks(window).nth(1).is_none() {
        return Some(focused);
    }
    let agents: Vec<_> = blocks(window)
        .map(|block| (block, model.facts(block)))
        .filter(|(_, facts)| is_agent(facts))
        .collect();
    let helper = |facts: &Facts| {
        agents
            .iter()
            .any(|(b, _)| Some(*b) == facts.opener.as_deref())
    };
    let mut leads = agents.iter().filter(|(_, f)| !helper(f)).map(|(b, _)| *b);
    let first = leads.clone().next();
    leads.find(|b| *b == focused).or(first).or(Some(focused))
}

fn is_agent(facts: &Facts) -> bool {
    facts.model.is_some() || facts.repo.is_some()
}

/// What the agent in `block` is called where only its pane shows: as its tab's row, if the tab
/// went by it. None without an agent there, and in a tab that someone named.
pub fn agent_name(
    model: &HostModel,
    session: &str,
    window: &session::Window,
    block: &str,
    generated: bool,
) -> Option<String> {
    let facts = model.facts(block);
    if !default_title(window) || !is_agent(&facts) {
        return None;
    }
    let session = model.sessions.iter().find(|s| s.session_id == session)?;
    let title = model.shown_title(block, generated);
    let title = title.map(|title| sanitize_text(&title, 160));
    Some(row_name(title, true, &facts, &session.label))
}

/// What a tab calls itself: its chosen name, or for a default label, its program's terminal
/// title (or generated program and directory, when preferred). None while it has only
/// a default label.
pub fn own_name(model: &HostModel, window: &session::Window, generated: bool) -> Option<String> {
    let title = if default_title(window) {
        naming_block(model, window).and_then(|b| model.shown_title(b, generated))?
    } else {
        Cow::Borrowed(window.label.as_deref()?)
    };
    // Toolbar, sidebar, menus and close prompts share one display title.
    // Rename still edits the server's original label.
    Some(sanitize_text(&title, 160))
}

/// A sibling pane is not a parent tab, and neither is one that has closed: its tab stands for
/// itself, as no agent is left to hear of it.
pub fn tab_facts(model: &HostModel, window: &session::Window) -> Facts {
    let mut facts = naming_block(model, window)
        .map(|b| model.facts(b))
        .unwrap_or_default();
    if facts
        .opener
        .as_deref()
        .is_some_and(|opener| blocks(window).any(|b| b == opener) || has_closed(model, opener))
    {
        facts.opener = None;
    }
    facts
}

/// Whether no tab of the host has this pane, once all of its layouts are known.
fn has_closed(model: &HostModel, block: &str) -> bool {
    let mut views = model
        .sessions
        .iter()
        .map(|s| model.views.get(&s.session_id));
    views.all(|view| view.is_some_and(|v| !v.windows.iter().flat_map(blocks).any(|b| b == block)))
}

/// When the server got the question that this tab's row shows.
pub fn question_stamp(model: &HostModel, window: &session::Window) -> Option<String> {
    let records = blocks(window).filter_map(|block| model.activity.get(block));
    deciding(records.flat_map(statuses))
        .filter(|r| r.state == ProgramState::Blocked)?
        .stamp
        .clone()
}

/// Whether everything this tab asks comes from agents that go on working meanwhile, such as with
/// subagents after a turn that ended with a question. Such an agent says of itself, in the record
/// without an id, that it works, and asks in one of its own beside it. One that needs a
/// permission or a sign-in says so in the record without an id, and is stuck.
pub fn works_on(model: &HostModel, window: &session::Window) -> bool {
    let mut asking = blocks(window)
        .filter_map(|block| model.activity.get(block))
        .filter(|records| statuses(records).any(|r| r.state == ProgramState::Blocked))
        .peekable();
    asking.peek().is_some()
        && asking.all(|records| {
            let own = records.get("");
            statuses(records).any(|r| {
                r.state == ProgramState::Working && own.is_some_and(|own| std::ptr::eq(own, r))
            })
        })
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
