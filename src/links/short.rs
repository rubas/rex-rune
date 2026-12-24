//! Paths that a program prints from its own folder (`docs/report.html`) or from the home folder
//! (`~/report.html`). The server says where the program is, so the tooltip can name the whole path.
use super::*;
use crate::connection::titles::Place;

#[cfg(test)]
#[path = "short_tests.rs"]
mod tests;

/// Whether the text says by itself where the path starts, so that no other word can be part of it.
pub(super) fn anchored(raw: &str) -> bool {
    raw.starts_with('/') || raw.starts_with("~/")
}

/// The whole path that `raw` names for a program at `place`.
pub(super) fn resolve(raw: &str, place: &Place) -> Option<String> {
    let path = if raw.starts_with('/') {
        raw.to_owned()
    } else if let Some(name) = raw.strip_prefix("~/") {
        format!("{}/{name}", place.home.as_deref()?.trim_end_matches('/'))
    } else {
        relative(raw, place.cwd.as_deref()?)?
    };
    valid_path(&path).then_some(path)
}

/// Most words with a slash are no files (`and/or`, `origin/main`), so the name needs an extension.
/// Without a slash (`report.html`) it has to be a page or media.
fn relative(raw: &str, cwd: &str) -> Option<String> {
    let mut folder = cwd.trim_end_matches('/');
    let mut name = remote::without_line(raw);
    name = name.strip_prefix("./").unwrap_or(name);
    while let Some(rest) = name.strip_prefix("../") {
        folder = folder.rsplit_once('/')?.0;
        name = rest;
    }
    // `main:docs/a.html` is a file in a commit, and `--out=docs/a.html` an option.
    if !name.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '.' | '_'))
        || name.contains([':', '=', ',', '*', '$', '{', '|', ';'])
    {
        return None;
    }
    let (stem, extension) = name.rsplit('/').next()?.rsplit_once('.')?;
    if stem.is_empty()
        || !extension.starts_with(|c: char| c.is_ascii_alphabetic())
        || !extension.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return None;
    }
    let path = format!("{folder}/{name}");
    (raw.contains('/') || is_page(&path) || Media::of_name(&path).is_some()).then_some(path)
}

/// Whether the cells from `start` to `end` meet the edge of the pane where the text can go on in
/// another row. A name there can be the rest of a longer path, or miss its own end.
pub(super) fn at_break(frame: &Frame, start: usize, end: usize) -> bool {
    let cols = frame.cols as usize;
    let words = |cell: Option<&Cell>| {
        cell.and_then(|cell| cell.text.chars().next())
            .is_some_and(|c| !stops(c))
    };
    let first = |r: usize| {
        let cells = frame.cells.get(r)?;
        cells.iter().position(|cell| !cell.text.trim().is_empty())
    };
    let (row, last) = (start / cols, end / cols);
    let before = row > 0 && first(row) == Some(start % cols) && {
        let above = &frame.cells[row - 1];
        words(above.iter().rev().find(|cell| !cell.spacer_tail))
    };
    let after = end % cols == cols - 1
        && first(last + 1).is_some_and(|c| words(frame.cells[last + 1].get(c)));
    before || after
}
