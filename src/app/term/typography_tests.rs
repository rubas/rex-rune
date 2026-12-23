//! The cell and the text style under the typography settings: line height, character
//! spacing, the face ordinary text is drawn in, and whether bold and italic are drawn.
use super::*;
use crate::app::sprites::{Branch, Commit, Fade, Weight};
use rex_rune::settings::typography::{BoldItalic, FontStyle, SpacingUnit, Typography};
use rune::{Color, Cx, Env};

fn font(edit: impl FnOnce(&mut Typography)) -> Typography {
    let mut font = Typography::default();
    edit(&mut font);
    font
}

#[test]
fn the_default_typography_is_the_cell_it_always_was() {
    let _fonts = rune::text::with_fonts(rune_theme_opencode::FONTS, ("Inter", "Inter"));
    for size in [8., 13., 15., 22.5, 48.] {
        let m = metrics_for(size, &Typography::default());
        let plain = metrics(size);
        let advance = rune::text::advance("M", m.style);
        // The test helper takes points and converts like `Workspace::metrics` does.
        assert!(
            plain
                == metrics_for(
                    size * crate::app::platform::fonts::PT_TO_PX,
                    &Typography::default()
                )
        );
        let previous = TextStyle::new(size, 400.)
            .lh((size * 1.4).ceil())
            .features(FEATURES)
            .mono();
        assert_eq!(m.style, previous, "the pre-M2.6 style is unchanged");
        assert_eq!(m.cell.1, (size * 1.4_f32).ceil());
        assert_eq!(m.cell.0, advance.max(1.));
        assert_eq!((m.style.weight, m.style.italic), (400., false));
        assert_eq!(m.style.tracking, 0.);
        assert_eq!(m.style.line_height, m.cell.1);
        assert!(m.bold && m.italic);
        assert_eq!((m.inset, m.leading), (0., 0.));
    }
}

#[test]
fn line_height_scales_the_rows_and_keeps_the_text_in_the_middle_of_them() {
    let _fonts = rune::text::with_fonts(rune_theme_opencode::FONTS, ("Inter", "Inter"));
    let (plain, tall, short, most) = (
        metrics_for(15., &Typography::default()),
        metrics_for(15., &font(|f| f.line_height = 20)),
        metrics_for(15., &font(|f| f.line_height = -20)),
        metrics_for(15., &font(|f| f.line_height = 5000)),
    );
    // 15 pt gives 21 pt rows; a fifth more is 25.2, in whole points.
    assert_eq!((plain.cell.1, tall.cell.1), (21., 26.));
    assert_eq!(tall.cell.0, plain.cell.0, "columns are as wide as before");
    assert_eq!(tall.style.line_height, 26.);
    // The text's own line box sits 2 pt down the row (half of the 5 pt added, in whole
    // points), which is where underlines and overlines are drawn from.
    assert_eq!(tall.leading, 2.);
    assert_eq!(short.cell.1, 17.);
    assert_eq!(short.leading, -2.);
    // A value past the range, which a file can't be kept from holding, is read within it.
    assert_eq!(most.cell.1, 42.);
}

#[test]
fn character_spacing_widens_the_cell_and_the_text_runs_alike() {
    let _fonts = rune::text::with_fonts(rune_theme_opencode::FONTS, ("Inter", "Inter"));
    // One character repeated: a headless runtime sets the grid in a proportional font.
    const RUNS: [(&str, f32); 3] = [("M", 1.), ("MMMM", 4.), ("MMMMMMMMMMMMMMMMMMMMMMMMM", 25.)];
    let plain = metrics_for(15., &Typography::default());
    let wide = metrics_for(15., &font(|f| f.spacing = 2));
    let tight = metrics_for(15., &font(|f| f.spacing = -1));
    let tenth = metrics_for(
        15.,
        &font(|f| {
            f.spacing = 10;
            f.spacing_unit = SpacingUnit::Percent;
        }),
    );
    let runs = RUNS.map(|(text, _)| rune::text::advance(text, wide.style));
    // Absolute spacing is in points, converted to pixels like the font size.
    let pt_to_px = crate::app::platform::fonts::PT_TO_PX;
    assert!((wide.cell.0 - plain.cell.0 - 2. * pt_to_px).abs() < 1e-4);
    assert_eq!(wide.cell.1, plain.cell.1, "rows are as tall as before");
    assert_eq!(wide.inset, pt_to_px, "half before the glyph, half after");
    // A run of characters advances exactly one cell each, so one text element can hold a
    // whole row and its last character is still in its own cell.
    for ((text, cells), run) in RUNS.into_iter().zip(runs) {
        assert!(
            (run - cells * wide.cell.0).abs() < 0.02,
            "{text:?} is {run} wide, not {cells} cells of {}",
            wide.cell.0
        );
    }
    assert!((tight.cell.0 - plain.cell.0 + pt_to_px).abs() < 1e-4);
    assert_eq!(tight.inset, -0.5 * pt_to_px);
    // In percent, of the font's own character width.
    assert!((tenth.cell.0 - plain.cell.0 * 1.1).abs() < 1e-3);
    // The memoized rows and the fit cache follow the spacing: the style differs.
    assert!(wide.style != plain.style && wide != plain);
}

#[test]
fn the_font_style_is_the_face_of_ordinary_text_and_bold_and_italic_can_be_left_undrawn() {
    let bold = metrics_for(15., &font(|f| f.style = FontStyle::Bold));
    assert_eq!((bold.style.weight, bold.style.italic), (700., false));
    let slanted = metrics_for(15., &font(|f| f.style = FontStyle::BoldItalic));
    assert_eq!((slanted.style.weight, slanted.style.italic), (700., true));
    let italic = metrics_for(15., &font(|f| f.style = FontStyle::Italic));
    assert_eq!((italic.style.weight, italic.style.italic), (400., true));

    let drawn = |choice: BoldItalic| {
        let m = metrics_for(15., &font(|f| f.bold_italic = choice));
        let face = face(&m, true, true);
        (face.weight == 700., face.italic)
    };
    assert_eq!(drawn(BoldItalic::Both), (true, true));
    assert_eq!(drawn(BoldItalic::BoldOnly), (true, false));
    assert_eq!(drawn(BoldItalic::ItalicOnly), (false, true));
    assert_eq!(drawn(BoldItalic::Neither), (false, false));
    // Text that isn't marked is the ordinary face whatever is drawn.
    let m = metrics_for(15., &font(|f| f.bold_italic = BoldItalic::Neither));
    assert!(face(&m, false, false) == m.style);
    for style in FontStyle::ALL {
        for drawing in BoldItalic::ALL {
            let m = metrics_for(
                15.,
                &font(|f| {
                    f.style = style;
                    f.bold_italic = drawing;
                }),
            );
            for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
                let actual = face(&m, bold, italic);
                // A saved Bold style is ordinary text at 700; its bold is 300 heavier, or
                // as heavy as weights go.
                let ordinary = if style.bold() { 700. } else { 400. };
                let heavier = if style.bold() { 900. } else { 700. };
                assert_eq!(
                    actual.weight,
                    if bold && drawing.bold() {
                        heavier
                    } else {
                        ordinary
                    }
                );
                assert_eq!(actual.italic, style.italic() || italic && drawing.italic());
            }
        }
    }
}

#[test]
fn ordinary_and_bold_text_are_drawn_in_the_chosen_weights() {
    // A weight of its own for ordinary text, slanted or not.
    let medium = metrics_in(15., &font(|f| f.set_weight(500)), &[400, 500, 700, 800]);
    assert_eq!((medium.style.weight, medium.style.italic), (500., false));
    let slanted = metrics_for(
        15.,
        &font(|f| {
            f.set_weight(300);
            f.set_italic(true);
        }),
    );
    assert_eq!((slanted.style.weight, slanted.style.italic), (300., true));

    // Automatic bold is 300 heavier, at the nearest heavier weight the family has.
    assert_eq!(medium.bold_weight, 800.);
    assert_eq!(face(&medium, true, false).weight, 800.);
    assert_eq!(face(&medium, false, false).weight, 500.);
    let two = metrics_in(15., &font(|f| f.set_weight(500)), &[400, 700]);
    assert_eq!(two.bold_weight, 700.);
    // A family with one weight, or one whose weights aren't known: the request itself.
    for weights in [&[400][..], &[]] {
        assert_eq!(
            metrics_in(15., &Typography::default(), weights).bold_weight,
            700.
        );
    }
    // A chosen bold weight is used as given, lighter than Automatic's or heavier.
    let chosen = metrics_in(
        15.,
        &font(|f| f.set_bold_weight(Some(600))),
        &[400, 600, 700],
    );
    assert_eq!(face(&chosen, true, true).weight, 600.);
    assert!(face(&chosen, true, true).italic);
    // Bold that isn't drawn stays in the ordinary weight whatever is chosen.
    let undrawn = metrics_for(
        15.,
        &font(|f| {
            f.set_bold_weight(Some(900));
            f.bold_italic = BoldItalic::ItalicOnly;
        }),
    );
    assert_eq!(face(&undrawn, true, false).weight, 400.);
}

#[test]
fn the_fit_cache_measures_a_bold_character_again_in_another_bold_weight() {
    // Variable Inter: its M is wider at 900 than at 400, and the cell is its M at 400.
    let _fonts = rune::text::with_fonts(rune_theme_opencode::FONTS, ("Inter", "Inter"));
    let same = metrics_in(15., &font(|f| f.set_bold_weight(Some(400))), &[]);
    let heavy = Metrics {
        bold_weight: 900.,
        ..same
    };
    // Bold weight is all that differs. A cache keyed without it would answer the second
    // question with the first one's answer.
    assert!(fits_cell('M', true, false, &same), "M at 400 is the cell");
    assert!(!fits_cell('M', true, false, &heavy), "M at 900 is wider");
    assert!(fits_cell('M', true, false, &same));
    // Text that isn't bold is the same question whatever the bold weight.
    assert!(fits_cell('M', false, false, &heavy));
}

#[test]
fn a_bold_run_carries_the_bold_weight_in_its_row() {
    let run = |bold: bool| RunStyle {
        fg: 0xffffff,
        bold,
        italic: false,
        faint: false,
        underline: Underline::None,
        underline_color: None,
        overline: false,
        strike: false,
    };
    for (font, weight) in [
        (Typography::default(), 700.),
        (font(|f| f.set_bold_weight(Some(500))), 500.),
        (font(|f| f.set_weight(500)), 800.),
    ] {
        let m = metrics_in(15., &font, &[400, 500, 700, 800]);
        let mut segment = Segment::new(0, false, m.bold_weight);
        segment.push("ab", run(false));
        segment.push("cd", run(true));
        segment.close_span();
        let weights: Vec<Option<f32>> = segment.spans.iter().map(|span| span.weight).collect();
        assert_eq!(
            weights,
            [None, Some(weight)],
            "the bold span alone, in the bold weight"
        );
    }
}

struct Rows {
    rows: Vec<Vec<Cell>>,
    metrics: Metrics,
}

fn rows_view(s: &Rows, _: &mut Cx<Rows>) -> El {
    let mut grid = el().w_full().h_full();
    for (y, cells) in s.rows.iter().enumerate() {
        grid = grid.child(row_el(
            cells,
            y as f32 * s.metrics.cell.1,
            0,
            None,
            &s.metrics,
        ));
    }
    grid
}

/// Every rectangle two rows of `text` draw, in device pixels.
fn drawn(text: &str, metrics: Metrics) -> Vec<[f32; 4]> {
    let cells: Vec<Cell> = text
        .chars()
        .map(|ch| Cell {
            explicit_bg: false,
            text: ch.to_string(),
            spacer_tail: false,
            fg: 0xffffff,
            bg: 0,
            underline_color: None,
            style: Default::default(),
            link: None,
        })
        .collect();
    let mut rt = crate::app::fonts::test_runtime(
        Rows {
            rows: vec![cells.clone(), cells],
            metrics,
        },
        rows_view,
        (600., 200.),
        Env::new(true, metrics.px),
    );
    rt.frame(1. / 60.);
    rt.instances
        .iter()
        .filter(|q| q.params[1] == rune::render::KIND_RECT)
        .map(|q| q.rect)
        .collect()
}

#[test]
fn adjusted_full_blocks_have_no_seams_at_fractional_display_scales() {
    let _fonts = rune::text::with_fonts(rune_theme_opencode::FONTS, ("Inter", "ui-monospace"));
    let m = metrics_for(
        15.,
        &font(|f| {
            f.line_height = 20;
            f.spacing = 20;
            f.spacing_unit = SpacingUnit::Percent;
        }),
    );
    for px in [1., 1.25, 1.5, 2.] {
        let mut rects = drawn("████", Metrics { px, ..m });
        rects.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
        assert_eq!(rects.len(), 8);
        for row in rects.chunks(4) {
            for pair in row.windows(2) {
                assert!(
                    pair[0][0] + pair[0][2] >= pair[1][0] - 0.01,
                    "{px}: {rects:?}"
                );
            }
        }
        assert!(
            rects[0][1] + rects[0][3] >= rects[4][1] - 0.01,
            "{px}: {rects:?}"
        );
    }
}

#[test]
fn box_lines_and_blocks_fill_a_taller_and_wider_cell_edge_to_edge() {
    let _fonts = rune::text::with_fonts(rune_theme_opencode::FONTS, ("Inter", "ui-monospace"));
    let m = metrics_for(
        15.,
        &font(|f| {
            f.line_height = 20;
            f.spacing = 2;
        }),
    );
    for cw in [m.cell.0, 10.875, 11.25] {
        assert_sprite_edges(Metrics {
            cell: (cw, m.cell.1),
            px: 2.,
            ..m
        });
    }
}

fn assert_sprite_edges(m: Metrics) {
    let ch = m.cell.1 * m.px;
    assert_eq!(ch, 52.);
    let edge = |column: f32| (column * m.cell.0 * m.px).round();
    let rects = drawn("██──│", m);
    // Full blocks: each is its whole cell, so two columns and two rows of them are one
    // rectangle with no seam, however wide and tall the settings make the cell.
    let mut blocks: Vec<_> = rects.iter().filter(|r| r[3] == ch).collect();
    blocks.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
    assert_eq!(blocks.len(), 4, "{rects:?}");
    for (block, (col, row)) in blocks.iter().zip([(0., 0.), (1., 0.), (0., 1.), (1., 1.)]) {
        assert_eq!(
            (block[0], block[0] + block[2], block[1]),
            (edge(col), edge(col + 1.), row * ch),
            "{block:?} fills its cell"
        );
    }

    // Each horizontal sprite joins two overlapping strokes at its centre. The two
    // sprites must meet exactly at the independently snapped cell boundary.
    let mut dashes: Vec<_> = rects
        .iter()
        .filter(|r| r[3] <= 4. && r[1] < ch && r[2] > 4.)
        .collect();
    dashes.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(dashes.len(), 4, "{dashes:?}");
    for (pair, col) in dashes.as_chunks::<2>().0.iter().zip([2., 3.]) {
        assert_eq!(pair[0][0], edge(col), "{pair:?}");
        assert!(pair[0][0] + pair[0][2] >= pair[1][0], "{pair:?}");
        assert_eq!(pair[1][0] + pair[1][2], edge(col + 1.), "{pair:?}");
    }

    // The vertical line is one unbroken stroke from the top of the first row to the foot
    // of the second.
    let mut lines: Vec<_> = rects
        .iter()
        .filter(|r| r[2] <= 4. && r[0] > edge(4.))
        .collect();
    lines.sort_by(|a, b| a[1].total_cmp(&b[1]));
    assert!(lines.iter().all(|r| r[0] == lines[0][0]), "one column");
    let mut reach = 0.;
    for line in &lines {
        assert!(line[1] <= reach, "a gap before {line:?} in {lines:?}");
        reach = f32::max(reach, line[1] + line[3]);
    }
    assert_eq!((lines[0][1], reach), (0., 2. * ch), "{lines:?}");
}

#[test]
fn an_underline_stays_with_its_text_in_a_taller_row() {
    let underline = |font: &Typography| {
        let m = metrics_for(15., font);
        let style = RunStyle {
            fg: 0xffffff,
            bold: false,
            italic: false,
            faint: false,
            underline: Underline::Single,
            underline_color: None,
            overline: false,
            strike: false,
        };
        // Where `row_pass` draws it: in the text's line box, `leading` down the row.
        let line = m.cell.1 - 2. * m.leading;
        assert!(!decoration_shape(&style, 40., line, 1.).is_empty());
        (m.leading + line_centre(line - 2., 1.), m.cell.1)
    };
    let (plain, row) = underline(&Typography::default());
    let (tall, tall_row) = underline(&font(|f| f.line_height = 40));
    // 21 pt rows become 30 pt: the text moves down half of the 9 pt added, and its
    // underline with it (on a whole point) instead of dropping to the foot of the row.
    assert_eq!((row, tall_row), (21., 30.));
    assert!((tall - plain - 4.5).abs() <= 0.5, "{plain} then {tall}");
    assert!(tall < tall_row - 4., "not at the row's foot: {tall}");
}

fn render_rows(rows: Vec<Vec<Cell>>, metrics: Metrics, size: (f32, f32)) -> (Vec<u8>, u32, u32) {
    let mut rt = crate::app::fonts::test_runtime(
        Rows { rows, metrics },
        rows_view,
        size,
        Env::new(true, metrics.px),
    );
    rt.frame(1. / 60.);
    let dw = (size.0 * metrics.px).round() as u32;
    let dh = (size.1 * metrics.px).round() as u32;
    let mut buf = vec![0u8; (dw * dh * 4) as usize];
    let scene = rune::render::cpu_boot::Scene::new(
        &rt.instances,
        &rt.text.atlas,
        &rt.images,
        (dw, dh),
        [0.0; 4],
    );
    rune::render::cpu_boot::paint(
        &scene,
        &mut rune::render::cpu_boot::Target::new(&mut buf, dw, dh),
        1,
    )
    .expect("cpu_boot paints terminal rows");
    (buf, dw, dh)
}

fn ink_y_bounds(buf: &[u8], dw: u32, dh: u32, x0: u32, x1: u32) -> Option<(u32, u32)> {
    let (mut top, mut bot) = (u32::MAX, 0u32);
    for y in 0..dh {
        for x in x0..x1.min(dw) {
            let a = buf[((y * dw + x) * 4 + 3) as usize];
            if a > 0 {
                top = top.min(y);
                bot = bot.max(y);
            }
        }
    }
    (top <= bot).then_some((top, bot))
}

#[test]
fn powerline_range_is_covered_by_sprites() {
    for cp in 0xe0b0..=0xe0bf {
        let ch = char::from_u32(cp).unwrap();
        assert!(
            Sprite::of(ch).is_some(),
            "U+{cp:04X} should be drawn as a sprite"
        );
    }
    for ch in ['\u{e0a0}', '\u{e0af}', '\u{e0c0}'] {
        assert!(
            Sprite::of(ch).is_none(),
            "U+{:04X} should stay a font glyph",
            ch as u32
        );
    }
    // The line dividers keep Ghostty's directions: the lower-left and upper-right
    // triangles' lines fall, the lower-right and upper-left ones rise.
    for ch in ['\u{e0b9}', '\u{e0bf}'] {
        assert!(
            matches!(
                Sprite::of(ch),
                Some(Sprite::Diagonal {
                    rising: false,
                    falling: true
                })
            ),
            "U+{:04X} should fall",
            ch as u32
        );
    }
    for ch in ['\u{e0bb}', '\u{e0bd}'] {
        assert!(
            matches!(
                Sprite::of(ch),
                Some(Sprite::Diagonal {
                    rising: true,
                    falling: false
                })
            ),
            "U+{:04X} should rise",
            ch as u32
        );
    }
}

#[test]
fn git_branch_range_is_covered_by_sprites() {
    for cp in 0xf5d0..=0xf60d {
        let ch = char::from_u32(cp).unwrap();
        assert!(
            Sprite::of(ch).is_some(),
            "U+{cp:04X} should be drawn as a sprite"
        );
    }
    for ch in ['\u{f5cf}', '\u{f60e}'] {
        assert!(
            Sprite::of(ch).is_none(),
            "U+{:04X} should stay a font glyph",
            ch as u32
        );
    }
}

#[test]
fn git_branch_symbols_match_kitty_form_and_direction() {
    assert_eq!(
        Sprite::of('\u{f5d0}'),
        Some(Sprite::Lines([
            Weight::None,
            Weight::Light,
            Weight::None,
            Weight::Light
        ]))
    );
    assert_eq!(
        Sprite::of('\u{f5d1}'),
        Some(Sprite::Lines([
            Weight::Light,
            Weight::None,
            Weight::Light,
            Weight::None
        ]))
    );
    for (ch, fade) in [
        ('\u{f5d2}', Fade::Right),
        ('\u{f5d3}', Fade::Left),
        ('\u{f5d4}', Fade::Down),
        ('\u{f5d5}', Fade::Up),
    ] {
        assert_eq!(Sprite::of(ch), Some(Sprite::Branch(Branch::Fade(fade))));
    }
    for (ch, dx, dy) in [
        ('\u{f5d6}', 1., 1.),
        ('\u{f5d7}', -1., 1.),
        ('\u{f5d8}', 1., -1.),
        ('\u{f5d9}', -1., -1.),
    ] {
        assert_eq!(
            Sprite::of(ch),
            Some(Sprite::Arc { dx, dy }),
            "U+{:04X} rounded corner",
            ch as u32
        );
    }
    type Arcs = &'static [(f32, f32)];
    let junctions: [(char, bool, bool, Arcs); 20] = [
        ('\u{f5da}', false, true, &[(1., -1.)]),
        ('\u{f5db}', false, true, &[(1., 1.)]),
        ('\u{f5dc}', false, false, &[(1., -1.), (1., 1.)]),
        ('\u{f5dd}', false, true, &[(-1., -1.)]),
        ('\u{f5de}', false, true, &[(-1., 1.)]),
        ('\u{f5df}', false, false, &[(-1., -1.), (-1., 1.)]),
        ('\u{f5e0}', true, false, &[(-1., 1.)]),
        ('\u{f5e1}', true, false, &[(1., 1.)]),
        ('\u{f5e2}', false, false, &[(1., 1.), (-1., 1.)]),
        ('\u{f5e3}', true, false, &[(-1., -1.)]),
        ('\u{f5e4}', true, false, &[(1., -1.)]),
        ('\u{f5e5}', false, false, &[(1., -1.), (-1., -1.)]),
        ('\u{f5e6}', false, true, &[(-1., -1.), (1., -1.)]),
        ('\u{f5e7}', false, true, &[(1., 1.), (-1., 1.)]),
        ('\u{f5e8}', true, false, &[(-1., 1.), (-1., -1.)]),
        ('\u{f5e9}', true, false, &[(1., -1.), (1., 1.)]),
        ('\u{f5ea}', false, true, &[(-1., -1.), (1., 1.)]),
        ('\u{f5eb}', false, true, &[(1., -1.), (-1., 1.)]),
        ('\u{f5ec}', true, false, &[(-1., -1.), (1., 1.)]),
        ('\u{f5ed}', true, false, &[(1., -1.), (-1., 1.)]),
    ];
    for (ch, horizontal, vertical, arcs) in junctions {
        assert_eq!(
            Sprite::of(ch),
            Some(Sprite::Branch(Branch::Junction {
                horizontal,
                vertical,
                arcs,
            })),
            "U+{:04X} junction",
            ch as u32
        );
    }
    let commit = |up: bool, right: bool, down: bool, left: bool, filled: bool| {
        Some(Sprite::Branch(Branch::Commit(Commit {
            up,
            right,
            down,
            left,
            filled,
        })))
    };
    for (cp, up, right, down, left, filled) in [
        (0xf5ee, false, false, false, false, true),
        (0xf5ef, false, false, false, false, false),
        (0xf5f0, false, true, false, false, true),
        (0xf5f1, false, true, false, false, false),
        (0xf5f2, false, false, false, true, true),
        (0xf5f3, false, false, false, true, false),
        (0xf5f4, false, true, false, true, true),
        (0xf5f5, false, true, false, true, false),
        (0xf5f6, false, false, true, false, true),
        (0xf5f7, false, false, true, false, false),
        (0xf5f8, true, false, false, false, true),
        (0xf5f9, true, false, false, false, false),
        (0xf5fa, true, false, true, false, true),
        (0xf5fb, true, false, true, false, false),
        (0xf5fc, false, true, true, false, true),
        (0xf5fd, false, true, true, false, false),
        (0xf5fe, false, false, true, true, true),
        (0xf5ff, false, false, true, true, false),
        (0xf600, true, true, false, false, true),
        (0xf601, true, true, false, false, false),
        (0xf602, true, false, false, true, true),
        (0xf603, true, false, false, true, false),
        (0xf604, true, true, true, false, true),
        (0xf605, true, true, true, false, false),
        (0xf606, true, false, true, true, true),
        (0xf607, true, false, true, true, false),
        (0xf608, false, true, true, true, true),
        (0xf609, false, true, true, true, false),
        (0xf60a, true, true, false, true, true),
        (0xf60b, true, true, false, true, false),
        (0xf60c, true, true, true, true, true),
        (0xf60d, true, true, true, true, false),
    ] {
        let ch = char::from_u32(cp).unwrap();
        assert_eq!(
            Sprite::of(ch),
            commit(up, right, down, left, filled),
            "U+{cp:04X} commit"
        );
    }
}

fn render_sprite_metrics(ch: char, m: Metrics) -> (Vec<u8>, u32, u32, u32) {
    let _fonts = rune::text::with_fonts(rune_theme_opencode::FONTS, ("Inter", "ui-monospace"));
    let cell = Cell {
        text: ch.to_string(),
        ..blank_cell()
    };
    let (buf, dw, _) = render_rows(vec![vec![cell]], m, (160., 120.));
    let cw = (m.cell.0 * m.px).round() as u32;
    let ch_px = (m.cell.1 * m.px).round() as u32;
    (buf, dw, cw, ch_px)
}

fn render_sprite(ch: char, px: f32) -> (Vec<u8>, u32, u32, u32) {
    let _fonts = rune::text::with_fonts(rune_theme_opencode::FONTS, ("Inter", "ui-monospace"));
    let m = Metrics {
        cell: (10., 20.),
        px,
        ..metrics_for(15., &font(|f| f.line_height = 20))
    };
    render_sprite_metrics(ch, m)
}

fn alpha_at(buf: &[u8], dw: u32, x: u32, y: u32) -> u8 {
    buf[((y * dw + x) * 4 + 3) as usize]
}

#[test]
fn git_branch_sprites_draw_without_panicking_in_zero_size_cells() {
    for cp in 0xf5d0..=0xf60d {
        let glyph = char::from_u32(cp).unwrap();
        let sprite = Sprite::of(glyph).unwrap();
        for size in [(0., 0.), (0., 20.), (10., 0.), (1., 1.), (10., 20.)] {
            let _ = sprite.draw(el(), 0., size, 2., Color::WHITE);
        }
    }
}

#[test]
fn git_branch_ink_meets_edges_and_fades_and_commits_stay_distinct() {
    let (buf, dw, cw, ch) = render_sprite('\u{f5d0}', 2.);
    let (mid_x, mid_y) = (cw / 2, ch / 2);
    assert!(
        alpha_at(&buf, dw, 0, mid_y) > 128,
        "horizontal line reaches left"
    );
    assert!(
        alpha_at(&buf, dw, cw - 1, mid_y) > 128,
        "horizontal line reaches right"
    );
    assert_eq!(
        alpha_at(&buf, dw, mid_x, 0),
        0,
        "horizontal line stays centred"
    );

    let (buf, dw, cw, ch) = render_sprite('\u{f5d1}', 2.);
    let (mid_x, mid_y) = (cw / 2, ch / 2);
    assert!(
        alpha_at(&buf, dw, mid_x, 0) > 128,
        "vertical line reaches top"
    );
    assert!(
        alpha_at(&buf, dw, mid_x, ch - 1) > 128,
        "vertical line reaches bottom"
    );
    assert_eq!(
        alpha_at(&buf, dw, 0, mid_y),
        0,
        "vertical line stays centred"
    );

    let (buf, dw, cw, ch) = render_sprite('\u{f5d6}', 2.);
    let (mid_x, mid_y) = (cw / 2, ch / 2);
    assert!(alpha_at(&buf, dw, cw - 1, mid_y) > 128, "arc reaches right");
    assert!(
        alpha_at(&buf, dw, mid_x, ch - 1) > 128,
        "arc reaches bottom"
    );
    assert_eq!(alpha_at(&buf, dw, mid_x, 0), 0, "arc leaves top clear");
    assert_eq!(alpha_at(&buf, dw, 0, mid_y), 0, "arc leaves left clear");

    let (buf, dw, cw, ch) = render_sprite('\u{f5e6}', 2.);
    let (mid_x, mid_y) = (cw / 2, ch / 2);
    assert!(
        alpha_at(&buf, dw, mid_x, 0) > 128,
        "compound junction joins top"
    );
    assert!(
        alpha_at(&buf, dw, mid_x, ch - 1) > 128,
        "compound junction joins bottom"
    );
    assert!(
        alpha_at(&buf, dw, 0, mid_y) > 128,
        "compound junction joins left"
    );
    assert!(
        alpha_at(&buf, dw, cw - 1, mid_y) > 128,
        "compound junction joins right"
    );

    let (buf, dw, cw, ch) = render_sprite('\u{f5d2}', 2.);
    let y = ch / 2;
    let left = alpha_at(&buf, dw, 0, y);
    let right = alpha_at(&buf, dw, cw - 1, y);
    assert!(
        left > 200 && left > right + 100 && right <= 16,
        "fade right: {left} then {right}"
    );
    let (buf, dw, cw, ch) = render_sprite('\u{f5d3}', 2.);
    let y = ch / 2;
    let left = alpha_at(&buf, dw, 0, y);
    let right = alpha_at(&buf, dw, cw - 1, y);
    assert!(
        right > 200 && right > left + 100 && left <= 16,
        "fade left: {left} then {right}"
    );
    let (buf, dw, cw, ch) = render_sprite('\u{f5d4}', 2.);
    let x = cw / 2;
    let top = alpha_at(&buf, dw, x, 0);
    let bottom = alpha_at(&buf, dw, x, ch - 1);
    assert!(
        top > 200 && top > bottom + 100 && bottom <= 16,
        "fade down: {top} then {bottom}"
    );
    let (buf, dw, cw, ch) = render_sprite('\u{f5d5}', 2.);
    let x = cw / 2;
    let top = alpha_at(&buf, dw, x, 0);
    let bottom = alpha_at(&buf, dw, x, ch - 1);
    assert!(
        bottom > 200 && bottom > top + 100 && top <= 16,
        "fade up: {top} then {bottom}"
    );

    let (filled, dw, cw, ch) = render_sprite('\u{f5ee}', 2.);
    let (hollow, _, _, _) = render_sprite('\u{f5ef}', 2.);
    assert!(
        alpha_at(&filled, dw, cw / 2, ch / 2) > 200,
        "filled commit has ink at centre"
    );
    assert_eq!(
        alpha_at(&hollow, dw, cw / 2, ch / 2),
        0,
        "hollow commit has no ink at centre"
    );
    let ink = |buf: &[u8]| {
        (0..ch)
            .flat_map(|y| (0..cw).map(move |x| (x, y)))
            .filter(|&(x, y)| alpha_at(buf, dw, x, y) > 0)
            .count()
    };
    assert!(ink(&hollow) > 0, "hollow commit draws a ring");
    assert!(
        ink(&filled) > ink(&hollow),
        "filled commit draws more ink than a ring"
    );

    let (buf, dw, cw, ch) = render_sprite('\u{f5f0}', 2.);
    let (right_arm, left_edge) = (
        alpha_at(&buf, dw, cw - 1, ch / 2),
        alpha_at(&buf, dw, 0, ch / 2),
    );
    assert!(
        right_arm > 200 && right_arm > left_edge + 100,
        "right arm joins the right edge: {left_edge} then {right_arm}"
    );
    let (buf, dw, cw, ch) = render_sprite('\u{f5f2}', 2.);
    let (left_arm, right_edge) = (
        alpha_at(&buf, dw, 0, ch / 2),
        alpha_at(&buf, dw, cw - 1, ch / 2),
    );
    assert!(
        left_arm > 200 && left_arm > right_edge + 100,
        "left arm joins the left edge: {right_edge} then {left_arm}"
    );
}

#[test]
fn hollow_commit_arms_stay_out_of_the_hole_at_one_pixel_scale() {
    let _fonts = rune::text::with_fonts(rune_theme_opencode::FONTS, ("Inter", "ui-monospace"));
    let m = Metrics {
        cell: (11., 21.),
        px: 1.,
        ..metrics_for(15., &font(|f| f.line_height = 20))
    };
    let render = |ch| render_sprite_metrics(ch, m);
    let (hollow, dw, cw, ch) = render('\u{f5ef}');
    assert_eq!((cw, ch), (11, 21));
    let (right, _, _, _) = render('\u{f5f1}');
    let (left, _, _, _) = render('\u{f5f3}');
    let (vertical, _, _, _) = render('\u{f5fb}');
    assert_eq!(alpha_at(&right, dw, 5, 10), 0, "hollow centre clear");
    assert_eq!(
        alpha_at(&right, dw, 9, 10),
        alpha_at(&hollow, dw, 9, 10),
        "right arm does not bleed into the hole"
    );
    assert!(
        alpha_at(&right, dw, 10, 10) > 200,
        "right arm reaches cell edge"
    );
    assert_eq!(
        alpha_at(&left, dw, 1, 10),
        alpha_at(&hollow, dw, 1, 10),
        "left arm does not bleed into the hole"
    );
    assert!(
        alpha_at(&left, dw, 0, 10) > 200,
        "left arm reaches cell edge"
    );
    assert_eq!(
        alpha_at(&vertical, dw, 5, 6),
        alpha_at(&hollow, dw, 5, 6),
        "up arm does not bleed into the hole"
    );
    assert_eq!(
        alpha_at(&vertical, dw, 5, 14),
        alpha_at(&hollow, dw, 5, 14),
        "down arm does not bleed into the hole"
    );
    assert!(
        alpha_at(&vertical, dw, 5, 0) > 200,
        "up arm reaches cell edge"
    );
    assert!(
        alpha_at(&vertical, dw, 5, 20) > 200,
        "down arm reaches cell edge"
    );
}

fn blank_cell() -> Cell {
    Cell {
        explicit_bg: false,
        text: " ".into(),
        spacer_tail: false,
        fg: 0xffffff,
        bg: 0,
        underline_color: None,
        style: Default::default(),
        link: None,
    }
}

// Plex has the check mark. Symbols Nerd Font supplies the two-cell trigram
// and Inter the one-cell star, so this needs no system CJK font.
fn fallback_row(
    cells: &[Cell],
    spacing: i16,
    unit: SpacingUnit,
    scale: f32,
) -> rune::Runtime<Rows> {
    let fonts = crate::app::fonts::load("IBM Plex Mono", &["Inter".into()]);
    let _fonts = rune::text::with_fonts(fonts.files, fonts.families);
    let mut metrics = metrics_for(
        15.,
        &font(|f| {
            f.spacing = spacing;
            f.spacing_unit = unit;
        }),
    );
    metrics.px = scale;
    let mut rt = rune::Runtime::with_text(
        Rows {
            rows: vec![cells.to_vec()],
            metrics,
        },
        rows_view,
        (200., 50.),
        Env::new(true, scale),
        rune::text::TextSystem::new(fonts.files, fonts.families),
    );
    rt.frame(1. / 60.);
    rt
}

#[test]
fn fallback_glyphs_stay_centred_in_their_columns_with_spacing() {
    let glyphs = [('M', 1), ('☰', 2), ('M', 1), ('✓', 1), ('★', 1), ('M', 1)];
    let mut cells = vec![blank_cell()];
    let centres = glyphs.map(|(ch, width)| {
        let col = cells.len();
        cells.push(Cell {
            text: ch.to_string(),
            ..blank_cell()
        });
        if width == 2 {
            cells.push(Cell {
                spacer_tail: true,
                ..blank_cell()
            });
        }
        col as f32 + width as f32 / 2.
    });

    // Measure from the centre of each glyph's columns to cancel its own side bearing.
    let scale = 3.;
    let offsets = |spacing, unit| {
        let rt = fallback_row(&cells, spacing, unit, scale);
        let metrics = rt.state.metrics;
        let mut drawn = rt
            .instances
            .iter()
            .filter(|q| q.params[1] == rune::render::KIND_GLYPH);
        let xs =
            centres.map(|centre| drawn.next().unwrap().rect[0] - centre * metrics.cell.0 * scale);
        assert!(drawn.next().is_none());
        xs
    };
    let plain = offsets(0, SpacingUnit::Px);
    for (spacing, unit) in [
        (2, SpacingUnit::Px),
        (-1, SpacingUnit::Px),
        (20, SpacingUnit::Percent),
        (-15, SpacingUnit::Percent),
    ] {
        for (((ch, _), x), expected) in glyphs.into_iter().zip(offsets(spacing, unit)).zip(plain) {
            assert!(
                (x - expected).abs() <= 1.,
                "{ch} at {spacing}{} shifted by {} device pixels",
                unit.suffix(),
                x - expected
            );
        }
    }
}

#[test]
fn spaced_strikes_meet_at_the_edges_of_wide_and_narrow_cells() {
    let mut cells = vec![blank_cell(); 10];
    for (col, ch) in [
        (1, 'a'),
        (2, '☰'),
        (4, 'b'),
        (5, '★'),
        (6, '✓'),
        (7, 'é'),
        (8, 'c'),
    ] {
        cells[col].text = ch.to_string();
        cells[col].style.strikethrough = true;
    }
    cells[3].spacer_tail = true;
    for (spacing, unit) in [
        (2, SpacingUnit::Px),
        (-1, SpacingUnit::Px),
        (20, SpacingUnit::Percent),
        (-15, SpacingUnit::Percent),
    ] {
        for scale in [3., 1.] {
            let rt = fallback_row(&cells, spacing, unit, scale);
            let strikes: Vec<_> = rt
                .instances
                .iter()
                .filter(|q| q.params[1] == rune::render::KIND_RECT)
                .map(|q| q.rect)
                .collect();
            assert_eq!(strikes.len(), 7, "{strikes:?}");
            for pair in strikes.windows(2) {
                let [x, y, w, h] = pair[0];
                let [next, top, _, height] = pair[1];
                assert_eq!(
                    [y, h],
                    [top, height],
                    "{spacing} {unit:?} at {scale}×: {strikes:?}"
                );
                // Rune snaps origins to 1/64 device pixel but keeps fractional advances.
                assert!(
                    (x + w - next).abs() < 1. / 64.,
                    "{spacing} {unit:?} at {scale}×: {strikes:?}"
                );
            }
        }
    }
}

#[test]
fn powerline_capsules_match_adjacent_background_edges() {
    let _fonts = rune::text::with_fonts(rune_theme_opencode::FONTS, ("Inter", "ui-monospace"));
    let cap = |ch: char| Cell {
        text: ch.to_string(),
        ..blank_cell()
    };
    let body = || Cell {
        explicit_bg: true,
        bg: 0xffffff,
        ..blank_cell()
    };
    let empty_row = vec![blank_cell(); 6];
    let pill_row = vec![
        blank_cell(),
        cap('\u{e0b6}'),
        body(),
        body(),
        cap('\u{e0b4}'),
        blank_cell(),
    ];

    for line_height in [0, 20, -10] {
        let base = metrics_for(15., &font(|f| f.line_height = line_height));
        for (px, cw) in [
            (1., base.cell.0),
            (1.25, base.cell.0),
            (1.5, base.cell.0),
            (2., base.cell.0),
            (2., 10.875),
        ] {
            let m = Metrics {
                cell: (cw, base.cell.1),
                px,
                ..base
            };
            let (buf, dw, dh) = render_rows(
                vec![empty_row.clone(), pill_row.clone(), empty_row.clone()],
                m,
                (160., 120.),
            );
            let col_x = |c: usize| (c as f32 * cw * px).round() as u32;
            let (c1, c2, c4, c5) = (col_x(1), col_x(2), col_x(4), col_x(5));

            let body_y = ink_y_bounds(&buf, dw, dh, c2, c4).expect("pill body draws");
            let left_cap_y = ink_y_bounds(&buf, dw, dh, c1, c2).expect("left cap draws");
            let right_cap_y = ink_y_bounds(&buf, dw, dh, c4, c5).expect("right cap draws");

            assert_eq!(
                left_cap_y, body_y,
                "U+E0B6 vertical bounds differ at lh={line_height}, px={px}, cw={cw}"
            );
            assert_eq!(
                right_cap_y, body_y,
                "U+E0B4 vertical bounds differ at lh={line_height}, px={px}, cw={cw}"
            );

            // The joining pixel columns on both sides of the pill must be solid across the
            // full vertical span, with no seam between cap and body.
            let mid_y = (body_y.0 + body_y.1) / 2;
            for x in [c2 - 1, c2, c4 - 1, c4] {
                let a = buf[((mid_y * dw + x) * 4 + 3) as usize];
                assert_eq!(
                    a, 255,
                    "seam at x={x} (c2={c2}, c4={c4}) for lh={line_height}, px={px}, cw={cw}"
                );
            }
        }
    }
}

#[test]
fn powerline_separators_stay_within_their_row_and_solid_ones_reach_both_edges() {
    let _fonts = rune::text::with_fonts(rune_theme_opencode::FONTS, ("Inter", "ui-monospace"));
    let base = metrics_for(15., &font(|f| f.line_height = 20));
    let m = Metrics { px: 2., ..base };
    let row_top = (m.cell.1 * m.px).round() as u32;
    let row_bot = (2. * m.cell.1 * m.px).round() as u32 - 1;
    let col_x = |c: usize| (c as f32 * m.cell.0 * m.px).round() as u32;
    let (c1, c2) = (col_x(1), col_x(2));

    let solid = [
        '\u{e0b0}', '\u{e0b2}', '\u{e0b4}', '\u{e0b6}', '\u{e0b8}', '\u{e0ba}', '\u{e0bc}',
        '\u{e0be}',
    ];
    let thin = ['\u{e0b1}', '\u{e0b3}', '\u{e0b5}', '\u{e0b7}'];

    for ch in solid.into_iter().chain(thin) {
        let empty = vec![blank_cell(); 4];
        let mid = vec![
            blank_cell(),
            Cell {
                text: ch.to_string(),
                ..blank_cell()
            },
            blank_cell(),
            blank_cell(),
        ];
        let (buf, dw, dh) = render_rows(vec![empty.clone(), mid, empty], m, (120., 120.));
        let (top, bot) = ink_y_bounds(&buf, dw, dh, 0, dw)
            .unwrap_or_else(|| panic!("U+{:04X} drew nothing", ch as u32));
        assert!(
            top >= row_top && bot <= row_bot,
            "U+{:04X} leaked outside row [{row_top}..={row_bot}]: got [{top}..={bot}]",
            ch as u32
        );
        if solid.contains(&ch) {
            assert_eq!(
                (top, bot),
                (row_top, row_bot),
                "solid U+{:04X} must reach both row edges",
                ch as u32
            );
        }
        // Thin and solid Powerline sprites must not leak horizontally into adjacent columns.
        assert!(
            ink_y_bounds(&buf, dw, dh, 0, c1).is_none()
                && ink_y_bounds(&buf, dw, dh, c2, dw).is_none(),
            "U+{:04X} leaked horizontally outside [{c1}..{c2})",
            ch as u32
        );
    }
}
