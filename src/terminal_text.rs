//! What a terminal shows, as text, for Find a terminal: read with `terminal.format` as plain
//! text, trailing spaces trimmed and wrapped lines joined, and searched here. A search matches
//! as the find bar's (Ghostty's search) does: byte for byte, except that ASCII letters match in
//! either case, so the find bar a match opens finds the same text.
//!
//! While a full-screen program runs (an editor, an agent's full-screen interface), a terminal
//! is on its alternate screen and Rex returns only that screen, so only what it shows is found.
use icu_properties::{CodePointMapData, props::EastAsianWidth};
use std::{
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
};
use unicode_segmentation::GraphemeCursor;

/// The most of one terminal's text a read keeps: its newest 512 KiB, some 6,000 lines of
/// output. A terminal can hold about 64 MiB, and one search reads every terminal of every
/// machine, so an old corner of a huge one is left out to keep a search quick.
pub const MAX_BYTES: usize = 512 * 1024;

/// How many cells of a long line a hit keeps before its match: enough to say what the match
/// is part of, while the match stays near the start of a row that a long name leaves short.
const BEFORE: usize = 12;
/// About how many cells of its line the narrowest row shows, next to the widest name. A line
/// whose match ends within them isn't cut.
const FIT: usize = 32;
/// How much a hit keeps from its match on, more than the widest row shows.
const AFTER: usize = 160;

/// One terminal's text as one read found it.
#[derive(Debug)]
pub struct Text {
    /// Tells this read from every other one, for what a search remembers of it.
    pub serial: u64,
    text: String,
    /// `text` with its ASCII letters in lower case: the same bytes at the same offsets.
    folded: String,
}

impl Text {
    pub fn new(text: String) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(1);
        let folded = text.to_ascii_lowercase();
        Self {
            serial: SERIAL.fetch_add(1, Ordering::Relaxed),
            text,
            folded,
        }
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The newest line that holds `needle`, as a row shows it ([`Line`]).
    pub fn find(&self, needle: &str) -> Option<Line> {
        if needle.is_empty() {
            return None;
        }
        let folded = needle.to_ascii_lowercase();
        let at = self.folded.rfind(&folded)?;
        let start = self.text[..at].rfind('\n').map_or(0, |i| i + 1);
        let end = self.text[at..]
            .find('\n')
            .map_or(self.text.len(), |i| at + i);
        Some(Line::new(&self.text[start..end], at - start, &folded))
    }
}

/// A line that holds a match, as a row shows it: control characters as spaces, without its
/// indent, and, when the match ends past what a narrow row shows, cut with an ellipsis to
/// start shortly before it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// Where `text` holds the needle, in bytes, in order and apart.
    pub marks: Vec<Range<usize>>,
}

impl Line {
    /// `line`, which holds `needle` (folded) at byte `at`.
    fn new(line: &str, at: usize, needle: &str) -> Self {
        let chars: Vec<(usize, char)> = line.char_indices().collect();
        let match_char = chars.partition_point(|(i, _)| *i < at);
        let indent = chars
            .iter()
            .take_while(|(_, c)| c.is_whitespace() || c.is_control())
            .count()
            .min(match_char);
        let match_end = chars.partition_point(|(i, _)| *i < at + needle.len());
        let widths = CodePointMapData::<EastAsianWidth>::new();
        let cells = |c: char| match widths.get(c) {
            EastAsianWidth::Wide | EastAsianWidth::Fullwidth => 2,
            _ => 1,
        };
        // Where the characters before `end` that fit in `budget` cells start.
        let back = |end: usize, budget: usize| {
            let (mut start, mut used) = (end, 0);
            while start > 0 && used + cells(chars[start - 1].1) <= budget {
                used += cells(chars[start - 1].1);
                start -= 1;
            }
            start
        };
        let mut first = if back(match_end, FIT) <= indent {
            indent
        } else {
            // BEFORE cells before the match, fewer where the match needs them, more where the
            // line ends sooner; the ellipsis takes the last cell.
            let matched: usize = chars[match_char..match_end]
                .iter()
                .map(|&(_, c)| cells(c))
                .sum();
            let before = BEFORE.min((FIT - 1).saturating_sub(matched));
            back(match_char, before)
                .min(back(chars.len(), FIT - 1))
                .max(indent)
        };
        // A cut starts on a whole character as a person sees one (not inside an emoji
        // sequence), and not on a blank.
        let whole = |i: usize| {
            GraphemeCursor::new(chars[i].0, line.len(), true)
                .is_boundary(line, 0)
                .unwrap_or(true)
        };
        while first > indent
            && first < match_char
            && (chars[first].1.is_whitespace() || !whole(first))
        {
            first += 1;
        }
        let cut = first > indent;
        let last = (match_char + AFTER).min(chars.len());
        let mut text = String::with_capacity(line.len().min(4 * (last - first)) + 3);
        if cut {
            text.push('…');
        }
        text.extend(
            chars[first..last]
                .iter()
                .map(|&(_, c)| if c.is_control() { ' ' } else { c }),
        );
        let folded = text.to_ascii_lowercase();
        let marks = folded
            .match_indices(needle)
            .map(|(i, m)| i..i + m.len())
            .collect();
        Self { text, marks }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, needle: &str) -> Option<(String, Vec<String>)> {
        let line = Text::new(text.into()).find(needle)?;
        let marks = line
            .marks
            .iter()
            .map(|r| line.text[r.clone()].to_owned())
            .collect();
        Some((line.text, marks))
    }

    #[test]
    fn the_newest_line_with_the_needle_is_found_in_either_case() {
        let text = "build ok\nError: disk full\n$ make\nerror: no rule\n$ ";
        assert_eq!(
            found(text, "ERROR"),
            Some(("error: no rule".into(), vec!["error".into()]))
        );
        assert_eq!(
            found(text, "disk"),
            Some(("Error: disk full".into(), vec!["disk".into()]))
        );
        assert_eq!(found(text, "missing"), None);
        assert_eq!(found(text, ""), None);
    }

    #[test]
    fn letters_outside_ascii_match_only_as_they_are() {
        // Ghostty's search folds ASCII letters only, and so does this one.
        let text = "Grüße aus Zürich\nÉTÉ";
        assert!(found(text, "zürich").is_some());
        assert!(found(text, "ZÜRICH").is_none());
        assert!(found(text, "été").is_none());
        assert_eq!(found(text, "ÉtÉ").unwrap().0, "ÉTÉ");
    }

    #[test]
    fn every_match_in_the_line_is_marked() {
        let (line, marks) = found("one two\nab Ab aB", "ab").unwrap();
        assert_eq!(line, "ab Ab aB");
        assert_eq!(marks, ["ab", "Ab", "aB"]);
    }

    #[test]
    fn a_long_line_starts_shortly_before_its_match() {
        let text = format!("{}needle and the rest", "x".repeat(300));
        let line = Text::new(text).find("needle").unwrap();
        assert!(line.text.starts_with('…'));
        assert_eq!(&line.text[line.marks[0].clone()], "needle");
        assert_eq!(
            line.text.chars().count(),
            1 + BEFORE + "needle and the rest".len()
        );
        let near = Text::new("    a needle near the start".into())
            .find("needle")
            .unwrap();
        assert_eq!(near.text, "a needle near the start", "the indent goes");
    }

    #[test]
    fn a_line_a_narrow_row_shows_is_not_cut_and_a_cut_skips_blanks() {
        let fits = "built /guide/deploy-117.html";
        assert_eq!(found(fits, "deploy").unwrap().0, fits);
        // The line ends soon after its match: the row fills with what comes before it.
        let ends = "2025-06-01 12:00:03 GET /api/upstream timeout";
        let line = found(ends, "timeout").unwrap().0;
        assert_eq!(line.chars().count(), FIT);
        assert!(line.starts_with('…') && line.ends_with("upstream timeout"));
        let blank = format!("{}           Add deploy timeout handling", "y".repeat(40));
        let line = found(&blank, "timeout").unwrap().0;
        assert!(line.starts_with("…Add"), "{line}");
        // Wide characters take two cells: 26 of them don't fit.
        let wide = format!("{}needle", "日".repeat(20));
        let line = found(&wide, "needle").unwrap().0;
        assert_eq!(line, format!("…{}needle", "日".repeat(12)));
        // A wide match keeps less before it, so it shows whole.
        let needle = "接続タイムアウト待機中";
        let line = found(&format!("{}{needle}", "日".repeat(30)), needle)
            .unwrap()
            .0;
        assert_eq!(line, format!("…{}{needle}", "日".repeat(4)));
        // A cut doesn't split an emoji sequence.
        let emoji = format!(
            "{}👩\u{200D}💻 checks: timeout on every retry",
            "x".repeat(40)
        );
        let line = found(&emoji, "timeout").unwrap().0;
        assert_eq!(line, "…checks: timeout on every retry");
        // Accented letters take one cell, so this line fits.
        let accents = "WARN café café café café needle";
        assert_eq!(found(accents, "needle").unwrap().0, accents);
    }

    #[test]
    fn a_line_far_longer_than_a_row_is_cut_after_its_match() {
        let text = format!("needle{}", "é".repeat(1000));
        let line = Text::new(text).find("NEEDLE").unwrap();
        assert_eq!(line.text.chars().count(), AFTER);
        assert_eq!((line.marks.len(), line.marks[0].clone()), (1, 0..6));
    }

    #[test]
    fn control_characters_show_as_spaces_and_offsets_stay_whole() {
        let line = Text::new("a\tb 日本 needle".into()).find("needle").unwrap();
        assert_eq!(line.text, "a b 日本 needle");
        assert_eq!(&line.text[line.marks[0].clone()], "needle");
    }
}
