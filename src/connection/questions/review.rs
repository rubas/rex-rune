//! The review behind a question: one file its program wrote, with what changed, a picture of
//! each change before and after, and what each choice does. The web page is made from the same
//! file.
use super::{MAX_CHOICES, picture, plain};
use anyhow::{Result, anyhow, ensure};
use serde::Deserialize;

const MAX_CHANGES: usize = 24;
const MAX_FACTS: usize = 4;
const MAX_TITLE: usize = 120;
const MAX_LINE: usize = 400;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Review {
    pub title: String,
    #[serde(default)]
    pub summary: String,
    pub changes: Vec<Change>,
    /// What the choices of the question do.
    #[serde(default)]
    pub choices: Vec<Outcome>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Change {
    pub title: String,
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub before: Option<Side>,
    pub after: Side,
    #[serde(default)]
    pub proof: Vec<String>,
    #[serde(default)]
    pub risk: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Side {
    /// Beside the review's file, or an absolute path.
    pub picture: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Outcome {
    pub label: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub pick: bool,
}

impl Change {
    /// The number of its pull request or issue, as "#72".
    pub fn number(&self) -> Option<String> {
        let last = self.link.as_deref()?.rsplit('/').next()?;
        let digits = !last.is_empty() && last.len() < 8 && last.chars().all(|c| c.is_ascii_digit());
        digits.then(|| format!("#{last}"))
    }
}

/// The name of a file on another machine.
pub fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Reads the file at `path`. Its words are a program's: plain, one line and bounded.
pub fn parse(bytes: &[u8], path: &str) -> Result<Review> {
    let name = name(path);
    let folder = &path[..path.len() - name.len()];
    let mut review: Review = serde_json::from_slice(bytes)
        .map_err(|why| anyhow!("{name} has a mistake in line {}.", why.line()))?;
    let count = review.changes.len();
    ensure!(count > 0, "{name} has no changes.");
    ensure!(
        count <= MAX_CHANGES,
        "{name} has {count} changes, and a review shows {MAX_CHANGES}."
    );
    let line = |text: &mut String, limit| *text = plain(text, limit).unwrap_or_default();
    line(&mut review.title, MAX_TITLE);
    line(&mut review.summary, MAX_LINE);
    for change in &mut review.changes {
        line(&mut change.title, MAX_TITLE);
        change.link.take_if(|link| !link.starts_with("https://"));
        for facts in [&mut change.proof, &mut change.risk] {
            facts.truncate(MAX_FACTS);
            facts.iter_mut().for_each(|fact| line(fact, MAX_LINE));
        }
        for side in change.before.iter_mut().chain([&mut change.after]) {
            line(&mut side.text, MAX_LINE);
            if !side.picture.starts_with('/') {
                side.picture = format!("{folder}{}", side.picture);
            }
            // A path that isn't one shows as a missing picture.
            side.picture = picture(&side.picture).unwrap_or_default();
        }
    }
    // A comment names its change by the title.
    for (at, change) in review.changes.iter().enumerate() {
        let title = &change.title;
        ensure!(
            !title.is_empty(),
            "Change {} in {name} has no title.",
            at + 1
        );
        ensure!(
            !review.changes[..at].iter().any(|c| c.title == *title),
            "Two changes in {name} have the title \"{title}\"."
        );
    }
    review.choices.truncate(MAX_CHOICES);
    for choice in &mut review.choices {
        line(&mut choice.label, MAX_TITLE);
        line(&mut choice.text, MAX_LINE);
    }
    Ok(review)
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod tests;
