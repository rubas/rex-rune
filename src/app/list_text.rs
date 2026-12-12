//! The list by state's titles, broken into even lines as CSS's `text-wrap: balance` sets a
//! heading.
use rune::{Span, TextStyle};

/// The narrowest width, to a quarter point and no narrower than `floor`, at which a text keeps
/// the `lines` it takes at `width`: wrapped there, its lines come out as even as that many
/// lines allow. `lines_at` is how many lines the text takes at a width.
pub fn balanced_width(
    floor: f32,
    width: f32,
    lines: usize,
    lines_at: impl Fn(f32) -> usize,
) -> f32 {
    if lines < 2 {
        return width;
    }
    if lines_at(floor) <= lines {
        return floor;
    }
    let (mut short, mut wide) = (floor, width);
    while wide - short > 0.25 {
        let mid = (short + wide) / 2.;
        if lines_at(mid) > lines {
            short = mid;
        } else {
            wide = mid;
        }
    }
    wide
}

/// The width `text` (with `spans`) wraps at in `style`, in a box `width` wide, for even lines,
/// and the lines it takes there. It breaks only between words, so never narrower than its
/// longest word; a word wider than the box breaks where it must instead, at the box's width.
pub fn balanced(text: &str, spans: &[Span], style: TextStyle, width: f32) -> (f32, usize) {
    use rune::text::{RichLayoutOptions, measure, measure_with};
    let anywhere = RichLayoutOptions::new().wrap_anywhere();
    let lines_at = |w: f32| {
        let (_, h) = measure_with(text, spans, style, Some(w), anywhere);
        (h / style.line_height).round().max(1.) as usize
    };
    let lines = lines_at(width);
    if lines < 2 {
        return (width, lines);
    }
    let longest_word = measure(text, spans, style, Some(0.)).0.min(width);
    (balanced_width(longest_word, width, lines, lines_at), lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many lines `words` of these widths take at `width`, greedily, a space being 1
    /// wide: as a text box wraps them.
    fn greedy(words: &[f32], width: f32) -> Vec<f32> {
        let mut lines: Vec<f32> = Vec::new();
        for &w in words {
            match lines.last_mut() {
                Some(line) if *line + 1. + w <= width => *line += 1. + w,
                _ => lines.push(w),
            }
        }
        lines
    }

    /// The narrowest widest line of any split of `words` into `n` lines in order.
    fn best(words: &[f32], n: usize) -> f32 {
        if n == 1 {
            return words.iter().sum::<f32>() + (words.len() - 1) as f32;
        }
        (1..=words.len() - n + 1)
            .map(|k| best(&words[..k], 1).max(best(&words[k..], n - 1)))
            .fold(f32::INFINITY, f32::min)
    }

    #[test]
    fn a_balanced_wrap_keeps_its_lines_and_evens_them_out() {
        for (words, width) in [
            // "Turn on the new filter for every mailbox?", a character a point.
            (&[4., 2., 3., 3., 6., 3., 5., 8.][..], 30.),
            (&[4., 2., 3., 3., 6., 3., 5., 8.][..], 20.),
            // A short word left alone on the last line.
            (&[8., 7., 9., 2.][..], 27.),
            // Two words, one a line.
            (&[12., 14.][..], 20.),
        ] {
            let lines = greedy(words, width).len();
            let longest = words.iter().copied().fold(0., f32::max);
            let at = balanced_width(longest, width, lines, |w| greedy(words, w).len());
            let even = greedy(words, at);
            assert_eq!(even.len(), lines, "{words:?} at {width}");
            let widest = even.iter().copied().fold(0., f32::max);
            assert!(
                widest <= best(words, lines) + 0.25 && at <= width,
                "{words:?} at {width}: {even:?} at {at}, best {}",
                best(words, lines)
            );
        }
        // One line stays as wide as its box.
        assert_eq!(
            balanced_width(5., 40., 1, |w| greedy(&[4., 5.], w).len()),
            40.
        );
        // A long first word keeps its line: narrower, it would split though the lines still
        // count two (the fake wrap, like a box, lets a word too wide for its line run over).
        let words = [12., 3., 3.];
        assert_eq!(greedy(&words, 8.).len(), 2);
        assert_eq!(
            balanced_width(12., 17., 2, |w| greedy(&words, w).len()),
            12.
        );
    }
}
