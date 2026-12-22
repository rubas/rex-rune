//! The comments that wait for the answer they go along with. The settings hold them, so a restart
//! loses none, and here is what may happen to them, with no window, clock or server.
use rex_rune::{connection::questions::review::Change, settings::ReviewComment};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// How long a question may be gone before its comments go with it: a program that reports
/// again clears its records first.
const GONE: Duration = Duration::from_secs(10);

/// One review: the endpoint of its host, the pane that asked, and the file.
type Of = [String; 3];

fn of(comment: &ReviewComment) -> Of {
    [&comment.endpoint, &comment.block, &comment.review].map(String::clone)
}

/// Since when the question of a review with comments is gone.
#[derive(Default)]
pub(super) struct Gone(HashMap<Of, Instant>);

impl Gone {
    /// Drops the comments whose question has been gone too long, and says when to look again.
    pub(super) fn sweep(
        &mut self,
        kept: &mut Vec<ReviewComment>,
        asks: impl Fn(&ReviewComment) -> bool,
        now: Instant,
    ) -> Option<Duration> {
        let gone: Vec<Of> = kept.iter().filter(|c| !asks(c)).map(of).collect();
        self.0.retain(|review, _| gone.contains(review));
        for review in gone {
            self.0.entry(review).or_insert(now);
        }
        self.0.retain(|review, since| {
            let waits = now.duration_since(*since) < GONE;
            if !waits {
                kept.retain(|c| of(c) != *review);
            }
            waits
        });
        let first = self.0.values().min()?;
        Some(*first + GONE - now)
    }
}

/// Keeps a comment as it now is, or no longer once it is blank, and says whether that changed
/// anything.
pub(super) fn keep(kept: &mut Vec<ReviewComment>, comment: ReviewComment) -> bool {
    let same = |c: &ReviewComment| of(c) == of(&comment) && c.change == comment.change;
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
    from: &mut Vec<ReviewComment>,
    these: impl IntoIterator<Item = &'a ReviewComment>,
) {
    let these: Vec<&ReviewComment> = these.into_iter().collect();
    from.retain(|comment| !these.contains(&comment));
}

/// The comments as the program reads them behind the answer, in the order of the changes. One
/// on a change that a newer file dropped comes last: it was still said.
pub(super) fn behind(comments: &mut [ReviewComment], changes: &[Change]) -> String {
    if comments.is_empty() {
        return String::new();
    }
    let place = |c: &ReviewComment| changes.iter().position(|change| change.title == c.change);
    comments.sort_by_key(|c| place(c).unwrap_or(changes.len()));
    let line = |comment: &ReviewComment| {
        let number = place(comment).and_then(|at| changes[at].number());
        let number = number.map_or(String::new(), |n| n + " ");
        let text = comment.text.trim().replace('\n', "\n  ");
        format!("- {number}{}: {text}", comment.change)
    };
    let lines: Vec<String> = comments.iter().map(line).collect();
    format!("\n\nMy comments on the review:\n{}", lines.join("\n"))
}

#[cfg(test)]
#[path = "comments_tests.rs"]
mod tests;
