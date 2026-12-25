//! What a terminal is called in the list by state.
use crate::connection::{DEFAULT_TAB_LABEL, activity::Facts};
use rexrs::api::session;

/// Whether a tab still has a default label, so it shows its program's title: no label, the
/// label this client gives new tabs, or the one the server makes from the window's ID.
pub fn default_title(window: &session::Window) -> bool {
    let label = window.label.as_deref().filter(|l| !l.is_empty());
    // The server's default uses the last eight ID characters. Match this window's
    // own ID so an explicitly named "Window ..." on another window stays intact.
    let generated = label
        .and_then(|l| l.strip_prefix("Window "))
        .is_some_and(|suffix| {
            suffix.len() == 8
                && window
                    .window_id
                    .as_deref()
                    .is_some_and(|id| id.ends_with(suffix))
        });
    generated || label.is_none_or(|l| l == DEFAULT_TAB_LABEL)
}

/// Whether a tab's name only stands in for a title: the name of the model its agent runs on,
/// or, while the name is its pane's terminal title (`titled`) and not a label someone chose, a
/// shell's title, which says who runs it where (`me@pc:~/src`).
pub fn stands_in(name: &str, titled: bool, model: Option<&str>) -> bool {
    let shell = titled
        && name.split_once('@').is_some_and(|(user, place)| {
            !user.is_empty()
                && !user.contains(char::is_whitespace)
                && place.split_once(':').is_some_and(|(host, _)| {
                    !host.is_empty() && !host.contains(char::is_whitespace)
                })
        });
    shell || model.is_some_and(|m| name.eq_ignore_ascii_case(m))
}

/// What a terminal's row is called: the tab's own name (`own`, a name someone chose or, under
/// a default label, its program's terminal title: `titled`), unless that only stands in for a
/// title ([`stands_in`]) and its agent gave one; while the tab has nothing but a default
/// label, its agent's title, else its session's name. A default label, such as the "Window
/// 6ec4a0f6" the server makes from the window's ID, never names a row: it tells terminals
/// apart by nothing a person knows them by.
pub fn row_name(own: Option<String>, titled: bool, facts: &Facts, session: &str) -> String {
    match (own, &facts.title) {
        (Some(own), Some(title)) if stands_in(&own, titled, facts.model.as_deref()) => {
            title.clone()
        }
        (Some(own), _) => own,
        (None, Some(title)) => title.clone(),
        (None, None) if !session.is_empty() => session.to_owned(),
        (None, None) => "Terminal".to_owned(),
    }
}

/// A program's title without the spinner that it turns in front of it while it works.
pub fn without_spinner(title: &str) -> Option<&str> {
    title
        .strip_prefix(['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'])
        .and_then(|s| s.strip_prefix(' '))
}
