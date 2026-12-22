//! Auto Grid: how many slots a viewport holds, and where each one goes.
use super::*;

/// Minimum cell dimensions (points) that preserve >= 68x18 terminal readability.
pub const AUTO_GRID_MIN_CELL: (f32, f32) = (555., 382.);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum AutoGridCap {
    One = 1,
    Two = 2,
    #[default]
    Four = 4,
    Six = 6,
}

impl AutoGridCap {
    pub const ALL: [Self; 4] = [Self::One, Self::Two, Self::Four, Self::Six];

    pub const fn count(self) -> usize {
        self as usize
    }

    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::One),
            2 => Some(Self::Two),
            4 => Some(Self::Four),
            6 => Some(Self::Six),
            _ => None,
        }
    }

    pub fn for_count(n: usize) -> Self {
        match n {
            0 | 1 => Self::One,
            2 => Self::Two,
            3 | 4 => Self::Four,
            _ => Self::Six,
        }
    }
}

fn auto_grid_dims(area: Rect, min_cell: (f32, f32), gap: f32) -> (usize, usize) {
    let gap = if gap.is_finite() { gap.max(0.) } else { 0. };
    let w = if area[2].is_finite() {
        area[2].max(0.)
    } else {
        0.
    };
    let h = if area[3].is_finite() {
        area[3].max(0.)
    } else {
        0.
    };
    let min_w = if min_cell.0.is_finite() && min_cell.0 > 0. {
        min_cell.0
    } else {
        1.
    };
    let min_h = if min_cell.1.is_finite() && min_cell.1 > 0. {
        min_cell.1
    } else {
        1.
    };
    let max_cols = ((w + gap) / (min_w + gap)).floor().max(1.) as usize;
    let max_rows = ((h + gap) / (min_h + gap)).floor().max(1.) as usize;
    (max_cols.min(MAX_SLOTS), max_rows.min(MAX_SLOTS))
}

/// How many Auto-Grid cells fit inside `area` without dropping below `min_cell`.
pub fn auto_grid_capacity(area: Rect, min_cell: (f32, f32), gap: f32) -> usize {
    let (max_cols, max_rows) = auto_grid_dims(area, min_cell, gap);
    max_cols.saturating_mul(max_rows).clamp(1, MAX_SLOTS)
}

fn split_span(start: f32, total: f32, gap: f32, count: usize) -> Vec<(f32, f32)> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![(start, total.max(0.))];
    }
    let total = total.max(0.);
    let total_gap = gap * (count - 1) as f32;
    let avail = (total - total_gap).max(0.);
    let floor_each = (avail / count as f32).floor();
    let integer_grid = (avail - avail.round()).abs() < 1e-3 && (gap - gap.round()).abs() < 1e-3;
    let mut out = Vec::with_capacity(count);
    let mut cursor = start;
    let mut rem = if integer_grid {
        (avail.round() - floor_each * count as f32).max(0.) as usize
    } else {
        0
    };
    for i in 0..count {
        let size = if i + 1 == count {
            (start + total - cursor).max(0.)
        } else if integer_grid {
            let extra = if rem > 0 {
                rem -= 1;
                1.
            } else {
                0.
            };
            floor_each + extra
        } else {
            avail / count as f32
        };
        out.push((cursor, size));
        cursor += size + gap;
    }
    out
}

fn grid_rows_rects(
    visible: &[SlotId],
    area: Rect,
    gap: f32,
    cols: usize,
    rows: usize,
) -> Vec<(SlotId, Rect)> {
    let [x, y, w, h] = area;
    let actual_rows = visible.len().div_ceil(cols).min(rows).max(1);
    let row_spans = split_span(y, h, gap, actual_rows);
    let mut out = Vec::with_capacity(visible.len());
    let mut idx = 0;
    for (r, &(ry, rh)) in row_spans.iter().enumerate() {
        let remaining = visible.len() - idx;
        let row_cols = if r + 1 == actual_rows {
            remaining.min(cols)
        } else {
            cols.min(remaining)
        };
        let col_spans = split_span(x, w, gap, row_cols);
        for &(cx, cw) in &col_spans {
            out.push((visible[idx], [cx, ry, cw, rh]));
            idx += 1;
        }
    }
    out
}

/// Pure responsive Auto-Grid solver: returns `(visible_rects, folded_slots)`.
/// Excess slots past `cap` or `auto_grid_capacity` are folded without deletion.
pub fn auto_grid_rects(
    slots: &[SlotId],
    area: Rect,
    gap: f32,
    cap: usize,
    min_cell: (f32, f32),
) -> (Vec<(SlotId, Rect)>, Vec<SlotId>) {
    if slots.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let gap = if gap.is_finite() { gap.max(0.) } else { 0. };
    let cap = cap.clamp(1, MAX_SLOTS);
    let (max_cols, max_rows) = auto_grid_dims(area, min_cell, gap);
    let capacity = max_cols.saturating_mul(max_rows).clamp(1, MAX_SLOTS);
    let shown = slots.len().min(cap).min(capacity).max(1);
    let visible = &slots[..shown];
    let folded = slots[shown..].to_vec();
    let [x, y, w, h] = area;
    let rects = match visible.len() {
        1 => vec![(visible[0], [x, y, w.max(0.), h.max(0.)])],
        2 => {
            if max_cols >= 2 {
                let cols = split_span(x, w, gap, 2);
                vec![
                    (visible[0], [cols[0].0, y, cols[0].1, h.max(0.)]),
                    (visible[1], [cols[1].0, y, cols[1].1, h.max(0.)]),
                ]
            } else {
                let rows = split_span(y, h, gap, 2);
                vec![
                    (visible[0], [x, rows[0].0, w.max(0.), rows[0].1]),
                    (visible[1], [x, rows[1].0, w.max(0.), rows[1].1]),
                ]
            }
        }
        3 => {
            if max_cols >= 3 && max_rows == 1 {
                let cols = split_span(x, w, gap, 3);
                (0..3)
                    .map(|i| (visible[i], [cols[i].0, y, cols[i].1, h.max(0.)]))
                    .collect()
            } else if max_cols == 1 {
                let rows = split_span(y, h, gap, 3);
                (0..3)
                    .map(|i| (visible[i], [x, rows[i].0, w.max(0.), rows[i].1]))
                    .collect()
            } else {
                let cols = split_span(x, w, gap, 2);
                let right_rows = split_span(y, h, gap, 2);
                vec![
                    (visible[0], [cols[0].0, y, cols[0].1, h.max(0.)]),
                    (
                        visible[1],
                        [cols[1].0, right_rows[0].0, cols[1].1, right_rows[0].1],
                    ),
                    (
                        visible[2],
                        [cols[1].0, right_rows[1].0, cols[1].1, right_rows[1].1],
                    ),
                ]
            }
        }
        4 => {
            if max_cols >= 4 && max_rows == 1 {
                let cols = split_span(x, w, gap, 4);
                (0..4)
                    .map(|i| (visible[i], [cols[i].0, y, cols[i].1, h.max(0.)]))
                    .collect()
            } else if max_cols == 1 {
                let rows = split_span(y, h, gap, 4);
                (0..4)
                    .map(|i| (visible[i], [x, rows[i].0, w.max(0.), rows[i].1]))
                    .collect()
            } else {
                grid_rows_rects(visible, area, gap, 2, 2)
            }
        }
        n => {
            let (cols, rows) = if max_cols >= 3 && max_rows >= 2 {
                (3, 2)
            } else {
                let cols = max_cols.max(1);
                let rows = n.div_ceil(cols).min(max_rows.max(1));
                (cols, rows)
            };
            grid_rows_rects(visible, area, gap, cols, rows)
        }
    };
    (rects, folded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_grid_capacity_and_layouts_cover_all_viewports() {
        let slots: Vec<SlotId> = (1..=6).map(SlotId).collect();
        // 2560x1440 (toolbar 40 -> 1400h), rail closed & open (236pt rail -> 2324w)
        for area in [[0., 0., 2560., 1400.], [0., 0., 2324., 1400.]] {
            assert_eq!(auto_grid_capacity(area, AUTO_GRID_MIN_CELL, 1.), 6);
            let (vis6, folded6) = auto_grid_rects(&slots, area, 1., 6, AUTO_GRID_MIN_CELL);
            assert_eq!(vis6.len(), 6);
            assert!(folded6.is_empty());
            // 3x2: top row y == 0, bottom row y > 0, 3 distinct columns
            assert_eq!(vis6[0].1[1], 0.);
            assert_eq!(vis6[1].1[1], 0.);
            assert_eq!(vis6[2].1[1], 0.);
            assert!(vis6[3].1[1] > 0.);
            assert_eq!(vis6[3].1[1], vis6[4].1[1]);
            assert_eq!(vis6[4].1[1], vis6[5].1[1]);
            for (_, r) in &vis6 {
                assert!(r[2] >= AUTO_GRID_MIN_CELL.0);
                assert!(r[3] >= AUTO_GRID_MIN_CELL.1);
            }

            let (vis4, folded4) = auto_grid_rects(&slots, area, 1., 4, AUTO_GRID_MIN_CELL);
            assert_eq!(vis4.len(), 4);
            assert_eq!(folded4, vec![SlotId(5), SlotId(6)]);
            // 2x2
            assert_eq!(vis4[0].1[1], vis4[1].1[1]);
            assert_eq!(vis4[2].1[1], vis4[3].1[1]);
            assert_eq!(vis4[0].1[0], vis4[2].1[0]);
            assert_eq!(vis4[1].1[0], vis4[3].1[0]);
        }

        // 3 slots: 1 tall left + 2 stacked right, or 3x1 when max_rows == 1
        let (vis3, folded3) = auto_grid_rects(
            &slots[..3],
            [0., 0., 2560., 1400.],
            1.,
            4,
            AUTO_GRID_MIN_CELL,
        );
        assert!(folded3.is_empty());
        assert_eq!(vis3[0].1[3], 1400.);
        assert_eq!(vis3[1].1[0], vis3[2].1[0]);
        assert!(vis3[2].1[1] > vis3[1].1[1]);
        assert_eq!(
            neighbour(&vis3, SlotId(1), Direction::Right),
            Some(SlotId(2))
        );
        assert_eq!(
            neighbour(&vis3, SlotId(3), Direction::Left),
            Some(SlotId(1))
        );
        assert_eq!(
            neighbour(&vis3, SlotId(2), Direction::Down),
            Some(SlotId(3))
        );

        let (vis3_row, _) = auto_grid_rects(
            &slots[..3],
            [0., 0., 1800., 500.],
            1.,
            4,
            AUTO_GRID_MIN_CELL,
        );
        assert_eq!(vis3_row[0].1[3], 500.);
        assert_eq!(vis3_row[1].1[3], 500.);
        assert_eq!(vis3_row[2].1[3], 500.);

        // 1280x1440 (half-5K, rail collapsed): 2 columns, 2x1 and 2x2 exact, or 2x3 fallback for 6
        let half5k = [0., 0., 1280., 1400.];
        let (vis2, folded2) = auto_grid_rects(&slots[..4], half5k, 1., 2, AUTO_GRID_MIN_CELL);
        assert_eq!(vis2.len(), 2);
        assert_eq!(folded2, vec![SlotId(3), SlotId(4)]);
        assert_eq!(vis2[0].1, [0., 0., 640., 1400.]);
        assert_eq!(vis2[1].1, [641., 0., 639., 1400.]);

        let (vis4_half, folded4_half) = auto_grid_rects(&slots, half5k, 1., 4, AUTO_GRID_MIN_CELL);
        assert_eq!(vis4_half.len(), 4);
        assert_eq!(folded4_half, vec![SlotId(5), SlotId(6)]);
        assert_eq!(vis4_half[0].1[0], vis4_half[2].1[0]);
        assert_eq!(vis4_half[1].1[0], vis4_half[3].1[0]);

        // Narrower/shorter 1280x720 (max_cols=2, max_rows=1): folds 4->2 into 2x1
        let (vis_short, folded_short) = auto_grid_rects(
            &slots[..4],
            [0., 0., 1280., 680.],
            1.,
            4,
            AUTO_GRID_MIN_CELL,
        );
        assert_eq!(vis_short.len(), 2);
        assert_eq!(folded_short, vec![SlotId(3), SlotId(4)]);

        // 1440x900 (860h): max_cols=2, max_rows=2 -> cap 4 (2x2), 2 of 6 folded
        let laptop = [0., 0., 1440., 860.];
        assert_eq!(auto_grid_capacity(laptop, AUTO_GRID_MIN_CELL, 1.), 4);
        let (vis_laptop, folded_laptop) =
            auto_grid_rects(&slots, laptop, 1., 6, AUTO_GRID_MIN_CELL);
        assert_eq!(vis_laptop.len(), 4);
        assert_eq!(folded_laptop, vec![SlotId(5), SlotId(6)]);
        let (vis_laptop2, _) = auto_grid_rects(&slots[..2], laptop, 1., 2, AUTO_GRID_MIN_CELL);
        assert_eq!(vis_laptop2.len(), 2);

        // 640x480: 1x1, excess folded
        let min_win = [0., 0., 640., 440.];
        assert_eq!(auto_grid_capacity(min_win, AUTO_GRID_MIN_CELL, 1.), 1);
        let (vis_min, folded_min) = auto_grid_rects(&slots, min_win, 1., 6, AUTO_GRID_MIN_CELL);
        assert_eq!(vis_min, vec![(SlotId(1), min_win)]);
        assert_eq!(
            folded_min,
            vec![SlotId(2), SlotId(3), SlotId(4), SlotId(5), SlotId(6)]
        );

        // Empty slice
        assert_eq!(
            auto_grid_rects(&[], min_win, 1., 4, AUTO_GRID_MIN_CELL),
            (vec![], vec![])
        );
    }
}
