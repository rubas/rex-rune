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
        let home = place.home.as_deref()?.trim_end_matches('/');
        format!("{home}/{}", remote::without_line(name))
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
    // `main:docs/a.html` is a file in a commit, `--out=docs/a.html` an option, and Git cuts a
    // long path down to `.../a.html`.
    if !name.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '.' | '_'))
        || name.starts_with("...")
        || name.matches('(').count() != name.matches(')').count()
        || name.contains([':', '=', ',', '*', '$', '{', '}', '|', ';'])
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

/// Where the path starts in `Write(docs/a.html)`, as Claude Code names the file that it works on.
pub(super) fn in_call(token: &str) -> Option<usize> {
    let (tool, rest) = token.split_once('(')?;
    let named = tool.starts_with(|c: char| c.is_ascii_uppercase())
        && tool.bytes().all(|b| b.is_ascii_alphabetic());
    // The call goes on after a space in `Read(docs/a.html, lines 1-50)`.
    let inner = &rest[..trim(rest, 0, rest.len())];
    let whole = inner.matches(')').count() <= inner.matches('(').count();
    (named && whole && !rest.contains("://")).then_some(tool.len() + 1)
}

/// Whether the cells from `start` to `end` meet the edge of the pane where the text can go on in
/// another row, also one that isn't shown. A name there can be the rest of a longer path, or miss
/// its own end.
pub(super) fn at_break(frame: &Frame, start: usize, end: usize) -> bool {
    let cols = frame.cols as usize;
    let words = |cell: &Cell| cell.text.chars().next().is_some_and(|c| !stops(c));
    let (row, last) = (start / cols, end / cols);
    // The terminal's own breaks are known, so a name goes on over them.
    let wrapped = |r: usize| frame.wrapped.get(r).copied().unwrap_or(false);
    let mut ahead = frame.cells[row][..start % cols].iter();
    let before = (row == 0 && frame.continues && ahead.all(|cell| cell.spacer_tail || words(cell)))
        || row > 0 && !wrapped(row - 1) && remote::indent(frame, row) == Some(start % cols) && {
            let mut above = frame.cells[row - 1].iter().rev();
            above.find(|cell| !cell.spacer_tail).is_some_and(words)
        };
    // What follows the name up to the edge can be part of it, such as the dot of `a.test.`.
    let mut rest = frame.cells[last][end % cols + 1..].iter();
    let after = rest.all(|cell| cell.spacer_tail || words(cell))
        && if wrapped(last) {
            last + 1 == frame.cells.len()
        } else {
            remote::indent(frame, last + 1).is_some_and(|c| words(&frame.cells[last + 1][c]))
        };
    before || after
}
