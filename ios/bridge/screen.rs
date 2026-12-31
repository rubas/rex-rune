//! What the phone draws of a terminal: its cells, the links in them and the files behind those.
use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use rex_rune::{
    connection::{Command, HostConnection, titles::Place},
    links::{LinkOptions, Target},
    terminal::Frame,
};
use serde::Serialize;
use serde_json::json;
use std::io::Read;

/// In base64 with the rest of its line it stays below the phone's 8 MiB.
const MAX_FILE: u64 = 5 << 20;

#[derive(Serialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Run {
    text: String,
    fg: u32,
    bg: u32,
    bold: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    link: Option<String>,
}

#[cfg(test)]
impl Run {
    pub fn plain(text: &str) -> Self {
        Self {
            text: text.into(),
            fg: 0,
            bg: 0,
            bold: false,
            link: None,
        }
    }
}

/// Web addresses, and paths of files that are here.
fn openable(target: Target) -> Option<String> {
    match target {
        Target::Url(url) => Some(url),
        Target::Page(path) | Target::LocalPath(path) => here(&path),
        Target::RemotePath(path) => path.names().iter().find_map(|name| here(name)),
        Target::App(_) => None,
    }
}

/// The link of each cell.
fn links(frame: &Frame, place: &Place) -> Vec<Option<String>> {
    let cols = usize::from(frame.cols);
    let mut links = vec![None; frame.cells.len() * cols];
    // Unlike the other, it joins a path that the program broke at the edge, but it refuses an
    // address that names a machine, also this one.
    let broken = LinkOptions {
        pages: true,
        remote: true,
        ..Default::default()
    };
    let local = LinkOptions {
        pages: true,
        files: true,
        ..Default::default()
    };
    for (y, cells) in frame.cells.iter().enumerate() {
        let mut x = 0;
        while x < cells.len().min(cols) {
            let word = x;
            let blank = |x: usize| cells[x].text.trim().is_empty() && !cells[x].spacer_tail;
            while x < cells.len().min(cols) && !blank(x) {
                x += 1;
            }
            // Most words are none, and to look at each cell of them takes long.
            let named = cells[word..x]
                .iter()
                .any(|c| c.link.is_some() || c.text.contains(['/', ':', '.']));
            let mut at = word;
            while named && at < x {
                let index = y * cols + at;
                let found = (links[index].is_none())
                    .then(|| {
                        frame
                            .link_in(index, broken, place)
                            .or_else(|| frame.link_in(index, local, place))
                    })
                    .flatten();
                at += 1;
                let Some(found) = found else { continue };
                if let Some(target) = openable(found.target) {
                    let end = found.end.min(links.len() - 1);
                    links[found.start..=end].fill(Some(target));
                }
                at = at.max((found.end + 1).saturating_sub(y * cols));
            }
            x += 1;
        }
    }
    join(frame, &mut links);
    links
}

/// A path that the program broke between two rows, at a slash or a hyphen, as Codex does. Only a
/// file that is there counts, so other words can't make one.
fn join(frame: &Frame, links: &mut [Option<String>]) {
    let cols = usize::from(frame.cols);
    let blank = |y: usize, x: usize| {
        let cell = &frame.cells[y][x];
        cell.text.trim().is_empty() && !cell.spacer_tail
    };
    let text = |y: usize, cells: std::ops::Range<usize>| -> String {
        frame.cells[y][cells]
            .iter()
            .map(|c| c.text.as_str())
            .collect()
    };
    for y in 0..frame.cells.len() {
        let Some(last) = (0..frame.cells[y].len()).rfind(|x| !blank(y, *x)) else {
            continue;
        };
        let start = (0..last).rfind(|x| blank(y, *x)).map_or(0, |x| x + 1);
        let word = text(y, start..last + 1);
        let mut path = word.trim_start_matches(['(', '"', '\'', '`']).to_owned();
        let start = start + word.len() - path.len();
        if !path.starts_with(['/', '~']) || links[y * cols + start].is_some() {
            continue;
        }
        let mut parts = Vec::new();
        parts.push(y * cols + start..y * cols + last + 1);
        for (next, row) in frame.cells.iter().enumerate().skip(y + 1).take(4) {
            let width = row.len();
            let Some(first) = (0..width).find(|x| !blank(next, *x)) else {
                break;
            };
            let end = (first..width).find(|x| blank(next, *x)).unwrap_or(width);
            path.push_str(&text(next, first..end));
            parts.push(next * cols + first..next * cols + end);
            let named = path.trim_end_matches(['.', ',', ';', ':', ')', '"', '\'', '`']);
            if let Some(file) = here(named) {
                parts.last_mut().unwrap().end -= path.len() - named.len();
                for part in parts {
                    links[part].fill(Some(file.clone()));
                }
                break;
            }
            // It goes on only where nothing else follows on this row.
            if (end..width).any(|x| !blank(next, x)) {
                break;
            }
        }
    }
}

/// A file of this machine, also below `~`.
fn here(path: &str) -> Option<String> {
    let path = match path.strip_prefix("~/") {
        Some(rest) => std::env::home_dir()?.join(rest),
        None => path.into(),
    };
    path.is_file().then(|| path.to_str().map(str::to_owned))?
}

pub fn rows(frame: &Frame, place: &Place) -> Vec<Vec<Run>> {
    let mut links = links(frame, place).into_iter();
    frame
        .cells
        .iter()
        .enumerate()
        .map(|(y, cells)| {
            let mut line: Vec<Run> = Vec::new();
            for (x, c) in cells.iter().enumerate() {
                let link = links.next().flatten();
                if c.spacer_tail {
                    continue;
                }
                let (fg, bg) = if frame.cursor == Some((x as u16, y as u16)) {
                    (c.bg, frame.cursor_color)
                } else {
                    (c.fg, c.bg)
                };
                if !line.last().is_some_and(|r| {
                    (r.fg, r.bg, r.bold) == (fg, bg, c.style.bold) && r.link == link
                }) {
                    line.push(Run {
                        text: String::new(),
                        fg,
                        bg,
                        bold: c.style.bold,
                        link,
                    });
                }
                line.last_mut()
                    .unwrap()
                    .text
                    .push_str(if c.text.is_empty() { " " } else { &c.text });
            }
            line
        })
        .collect()
}

/// Up is negative. As on the desktop, a program that takes the wheel gets it.
pub fn scroll(host: &HostConnection, id: &str, frame: &Frame, lines: i32) -> Result<()> {
    let m = host.model.lock().expect("host");
    let Some(pane) = m.terminals.get(id) else {
        return Ok(());
    };
    if !frame.mouse_tracking && !(frame.alt_screen && frame.alternate_scroll) {
        pane.commands.try_send(Command::Scroll(lines as isize))?;
        return Ok(());
    }
    let key = |action: &str| {
        let key = if lines < 0 { "arrow_up" } else { "arrow_down" };
        Command::Key(json!({"action": action, "key": key, "text": "", "mods": "",
            "consumed_mods": "", "unshifted_codepoint": 0, "composing": false}))
    };
    for _ in 0..lines.unsigned_abs().min(frame.rows.into()) {
        if frame.mouse_tracking {
            pane.commands.try_send(Command::Wheel(
                json!({"x": frame.cols / 2, "y": frame.rows / 2,
                "delta_x": 0, "delta_y": lines.signum()}),
            ))?;
        } else {
            pane.commands.try_send(key("press"))?;
            pane.commands.try_send(key("release"))?;
        }
    }
    Ok(())
}

/// A page gets only the files of its folder and none through a symbolic link, because a script
/// tag would run what is behind it.
pub fn read(path: &str, folder: Option<&str>) -> Option<String> {
    let read = || -> Result<Vec<u8>> {
        let real = std::fs::canonicalize(path)?;
        if let Some(folder) = folder {
            let below = std::path::Path::new(path).strip_prefix(folder)?;
            let same = real == std::fs::canonicalize(folder)?.join(below);
            anyhow::ensure!(same, "not in its folder");
        }
        // A pipe would never end.
        anyhow::ensure!(std::fs::metadata(&real)?.is_file(), "not a file");
        let mut bytes = vec![];
        let file = std::fs::File::open(real).context("can't open")?;
        file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
        anyhow::ensure!(bytes.len() as u64 <= MAX_FILE, "too large");
        Ok(bytes)
    };
    read().ok().map(|bytes| STANDARD.encode(bytes))
}
