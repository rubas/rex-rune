//! The comments that wait for the answer they go along with. The settings hold them, so a restart
//! loses none, and here is what may happen to them, with no window, clock or server.
use rex_rune::settings::PageComment;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// How long a question may be gone before its comments go with it: a program that reports
/// again clears its records first.
const GONE: Duration = Duration::from_secs(10);

/// One page: the endpoint of its host, the pane that asked, and the file.
type Of = [String; 3];

fn of(comment: &PageComment) -> Of {
    [&comment.endpoint, &comment.block, &comment.page].map(String::clone)
}

/// Since when the question of a page with comments is gone.
#[derive(Default)]
pub(super) struct Gone(HashMap<Of, Instant>);

impl Gone {
    /// Drops the comments whose question has been gone too long, and says when to look again.
    pub(super) fn sweep(
        &mut self,
        kept: &mut Vec<PageComment>,
        asks: impl Fn(&PageComment) -> bool,
        now: Instant,
    ) -> Option<Duration> {
        let gone: Vec<Of> = kept.iter().filter(|c| !asks(c)).map(of).collect();
        self.0.retain(|page, _| gone.contains(page));
        for page in gone {
            self.0.entry(page).or_insert(now);
        }
        self.0.retain(|page, since| {
            let waits = now.duration_since(*since) < GONE;
            if !waits {
                kept.retain(|c| of(c) != *page);
            }
            waits
        });
        let first = self.0.values().min()?;
        Some(*first + GONE - now)
    }
}

/// Keeps a comment as it now is, or no longer once it is blank, and says whether that changed
/// anything.
pub(super) fn keep(kept: &mut Vec<PageComment>, comment: PageComment) -> bool {
    let same = |c: &PageComment| of(c) == of(&comment) && c.quote == comment.quote;
    let blank = comment.text.trim().is_empty();
    match kept.iter().position(same) {
        Some(at) if blank => drop(kept.remove(at)),
        Some(at) if kept[at].text != comment.text => kept[at] = comment,
        None if !blank => kept.push(comment),
        _ => return false,
    }
    true
}

/// Takes these out: the ones that arrived out of all, and the ones under way with an earlier
/// answer out of what the next one takes along.
pub(super) fn drop_all<'a>(
    from: &mut Vec<PageComment>,
    these: impl IntoIterator<Item = &'a PageComment>,
) {
    let these: Vec<&PageComment> = these.into_iter().collect();
    from.retain(|comment| !these.contains(&comment));
}

/// The comments as the program reads them behind the answer, in the order they were written.
pub(in crate::app) fn behind(comments: &[PageComment]) -> String {
    if comments.is_empty() {
        return String::new();
    }
    let line = |comment: &PageComment| {
        let text = comment.text.trim().replace('\n', "\n  ");
        match comment.spot {
            Some([x, y, width, height]) => format!(
                "- On {} at x {x}, y {y} of {width} x {height} px: {text}",
                comment.page
            ),
            None => format!("- On \"{}\": {text}", comment.quote),
        }
    };
    let part = |title: &str, on_picture: bool| {
        let these = comments.iter().filter(|c| c.spot.is_some() == on_picture);
        let lines: Vec<String> = these.map(line).collect();
        match lines.is_empty() {
            true => String::new(),
            false => format!("\n\n{title}:\n{}", lines.join("\n")),
        }
    };
    part("My comments on the page", false)
        + &part(
            "My comments on the pictures, each at the spot I clicked",
            true,
        )
}

#[cfg(test)]
#[path = "comments_tests.rs"]
mod tests;
