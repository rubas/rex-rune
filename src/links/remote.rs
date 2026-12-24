//! A path in a pane of another machine. Its text can name more than one file there, and only
//! that machine knows which of them exists.
use super::*;
use crate::connection::titles::Place;

#[cfg(test)]
#[path = "remote_tests.rs"]
mod tests;

/// What a file is that opens without a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Picture,
    /// Video or sound: many a container can hold either.
    Playable,
    Pdf,
}

impl Media {
    /// What the name says. An SVG is a page with scripts to a browser, so it is none of these.
    pub fn of_name(path: &str) -> Option<Self> {
        let name = path.rsplit('/').next()?;
        // `.pdf` is a hidden file without an ending.
        let (_, ending) = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty())?;
        match ending.to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" | "heif"
            | "avif" | "jxl" | "ico" => Some(Self::Picture),
            "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "mpg" | "mpeg" | "ogv" | "wmv"
            | "flv" | "3gp" | "mp3" | "m4a" | "aac" | "wav" | "flac" | "ogg" | "oga" | "opus"
            | "aif" | "aiff" | "wma" => Some(Self::Playable),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }

    /// What the desktop's type for the content says. A drawing that is a page or a program, and a
    /// list of addresses to play, are none of these.
    pub fn of_type(mime: &str) -> Option<Self> {
        if ["svg", "eps", "mvg", "mpegurl", "scpls", "asx"]
            .iter()
            .any(|not| mime.contains(not))
        {
            return None;
        }
        match mime.split_once('/')? {
            ("image", _) => Some(Self::Picture),
            ("audio" | "video", _) | ("application", "ogg") => Some(Self::Playable),
            ("application", "pdf") => Some(Self::Pdf),
            _ => None,
        }
    }
}

/// A file on the pane's own machine, never one on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemotePath(Vec<String>);

impl RemotePath {
    /// The paths that the text can mean, likeliest first.
    pub fn names(&self) -> &[String] {
        &self.0
    }

    /// The one path that the text can only mean.
    pub fn exact(path: impl Into<String>) -> Self {
        Self(vec![path.into()])
    }

    /// The names after that one, for when it is not there.
    pub fn after(&self, tried: usize) -> Option<Self> {
        let names = self.0.get(tried + 1..)?;
        (!names.is_empty()).then(|| Self(names.to_vec()))
    }

    /// The path of an address, whose `:2` is more likely part of the name.
    pub(super) fn of_address(mut self) -> Self {
        self.0.reverse();
        self
    }

    /// `/src/main.rs:12:5` names a place in `/src/main.rs`.
    pub(super) fn new(path: String) -> Self {
        let file = without_line(&path);
        let file = (file != path && valid_path(file)).then(|| file.to_owned());
        Self(file.into_iter().chain([path]).collect())
    }
}

/// `main.rs` of `main.rs:12:5`.
pub(super) fn without_line(path: &str) -> &str {
    let mut file = path;
    while let Some((rest, number)) = file.rsplit_once(':')
        && !number.is_empty()
        && number.bytes().all(|b| b.is_ascii_digit())
    {
        file = rest;
    }
    file
}

/// Whether a `file:` address names a machine. The pane's own name for itself isn't known here,
/// and this computer's name means another one.
pub(super) fn names_machine(uri: &str) -> bool {
    uri.split_once("//").is_some_and(|(_, rest)| {
        !rest.starts_with('/') && !rest.to_ascii_lowercase().starts_with("localhost/")
    })
}

fn blank(cell: &Cell) -> bool {
    cell.text.trim().is_empty()
}

/// Where the text of a row starts.
pub(super) fn indent(frame: &Frame, row: usize) -> Option<usize> {
    let cells = frame.cells.get(row)?;
    cells.iter().position(|cell| !blank(cell))
}

/// The path at `index`, if the program itself broke it at the right edge and went on in the next
/// row, below its indent, as Claude Code does. The same rows can also be a path that ends at the
/// edge and another word, so the names after the first are what the text means then.
pub(super) fn broken(
    frame: &Frame,
    index: usize,
    options: LinkOptions,
    place: &Place,
) -> Option<Link> {
    let cols = frame.cols as usize;
    let row = index / cols;
    let wrapped = |r: usize| frame.wrapped.get(r).copied().unwrap_or(false);
    let indent = |r: usize| indent(frame, r);
    let filled = |r: usize| {
        let last = frame.cells[r].last();
        last.is_some_and(|cell| cell.spacer_tail || !blank(cell))
    };
    let goes_on = |r: usize| wrapped(r) || (filled(r) && indent(r + 1).is_some());
    let mut first = row;
    while first > 0 && goes_on(first - 1) {
        first -= 1;
    }

    let mut cells: Vec<(usize, &Cell)> = Vec::new();
    let mut text = String::new();
    let mut offsets = Vec::new();
    // Where in the text a row starts that the program began itself.
    let mut breaks = Vec::new();
    for (r, line) in frame.cells.iter().enumerate().skip(first) {
        let skip = if r == first || wrapped(r - 1) {
            0
        } else {
            breaks.push(text.len());
            indent(r)?
        };
        for (c, cell) in line.iter().enumerate().skip(skip) {
            if cell.spacer_tail {
                continue;
            }
            cells.push((r * cols + c, cell));
            offsets.push(text.len());
            text.push_str(if cell.text.is_empty() {
                " "
            } else {
                &cell.text
            });
        }
        if !goes_on(r) {
            break;
        }
    }

    let at = cells.iter().rposition(|&(i, _)| i <= index)?;
    // The pointer can be in the indent.
    if cells[at].0 / cols != row {
        return None;
    }
    let byte = offsets[at];
    let found = token_range(&text, byte)?;
    breaks.retain(|b| found.start < *b && *b < found.end);
    if breaks.is_empty() {
        return None;
    }
    // A short name is not put together from rows: any two words could make one.
    let path = |raw: &str| short::resolve(raw, place).filter(|_| short::anchored(raw));
    let whole = path(&text[found.clone()])?;
    let range =
        offsets.partition_point(|&o| o < found.start)..offsets.partition_point(|&o| o < found.end);
    if cells[range.clone()].iter().any(|(_, c)| c.link.is_some()) {
        return None;
    }

    let shorter = breaks.iter().rev().filter(|b| **b > byte);
    let shorter = shorter.map(|b| found.start..trim(&text, found.start, *b));
    let later = breaks.iter().rev().filter(|b| **b <= byte);
    let later = later.map(|b| *b..found.end);
    let own = breaks.iter().rposition(|b| *b <= byte);
    let own = own.and_then(|i| Some(breaks[i]..trim(&text, breaks[i], *breaks.get(i + 1)?)));
    let others: Vec<_> = shorter
        .chain(later)
        .chain(own)
        .filter_map(|r| path(&text[r]))
        .collect();
    let target = if options.pages && others.iter().any(|path| is_page(path)) {
        return None;
    } else if options.pages && is_page(&whole) {
        Target::Page(whole)
    } else {
        let mut names: Vec<String> = Vec::new();
        for path in [whole].into_iter().chain(others) {
            for name in RemotePath::new(path).0 {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        // A path that ends as a picture at the edge is more likely one than `a.pngthen` is.
        names.sort_by_key(|name| Media::of_name(name).is_none());
        Target::RemotePath(RemotePath(names))
    };
    let end = cells[range.end - 1].0;
    let wide = frame.cells[end / cols].get(end % cols + 1);
    Some(Link {
        target,
        start: cells[range.start].0,
        end: end + usize::from(wide.is_some_and(|cell| cell.spacer_tail)),
    })
}
