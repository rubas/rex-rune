//! A window shadow's pixels: a Gaussian drop shadow and a hairline around the window, in four
//! strips that together surround it and never reach inside.

use super::policy::ShadowSpec;
use crate::render::CONTINUOUS_K;
use crate::render::cpu_boot::window_shadow::{Row, RowKey, distance};

/// How far the strips reach out from the window, in units. Past the widest shadow, and whole in
/// device pixels at every quarter step of scale.
pub(crate) const MARGIN: i32 = 44;

pub(crate) const BYTES: usize = 4;

/// A shadow's blur, drop and strength.
struct Look {
    sigma: f32,
    drop: f32,
    alpha: f32,
}

const ACTIVE: Look = Look { sigma: 12.0, drop: 6.0, alpha: 0.45 };
const INACTIVE: Look = Look { sigma: 8.0, drop: 3.0, alpha: 0.28 };

/// The hairline, a device pixel wide, that keeps the window apart from a background of its own
/// colour: light around a dark window, whose shadow doesn't show there, and dark around a light
/// one. Level and strength.
const LINE_ON_DARK: (f32, f32) = (1.0, 0.16);
const LINE_ON_LIGHT: (f32, f32) = (0.0, 0.20);

/// One side's rectangle, in units from the window's top left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Strip {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: i32,
    pub(crate) height: i32,
}

impl Strip {
    /// Its buffer's size in device pixels.
    pub(crate) fn pixels(&self, scale: f32) -> (i32, i32) {
        let px = |units: i32| ((f64::from(units) * f64::from(scale)).round() as i32).max(1);
        (px(self.width), px(self.height))
    }
}

/// Above, below, left and right of a window of `size`. The first two take the corners.
pub(crate) fn strips(size: (i32, i32)) -> [Strip; 4] {
    let (width, height) = size;
    let across = width.saturating_add(2 * MARGIN);
    [
        Strip { x: -MARGIN, y: -MARGIN, width: across, height: MARGIN },
        Strip { x: -MARGIN, y: height, width: across, height: MARGIN },
        Strip { x: -MARGIN, y: 0, width: MARGIN, height },
        Strip { x: width, y: 0, width: MARGIN, height },
    ]
}

/// The most one shadow's pixels may take: several times those of an 8K window at twice the scale.
const MAX_BYTES: i32 = 64 << 20;

/// One strip's place in the memory the four share.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Plane {
    pub(crate) size: (i32, i32),
    pub(crate) stride: i32,
    pub(crate) offset: i32,
}

/// Where the four strips' pixels are, one after another, and how many bytes they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sheet {
    pub(crate) planes: [Plane; 4],
    pub(crate) bytes: i32,
}

impl Sheet {
    /// `strips` at `scale` device pixels a unit. `whole` is the `wl_surface` buffer scale they
    /// are shown at in place of a viewport, which every size has to be a multiple of. None for a
    /// strip with nothing in it, and for more than Wayland's integers or [`MAX_BYTES`] hold.
    pub(crate) fn new(strips: &[Strip; 4], scale: f32, whole: Option<i32>) -> Option<Self> {
        let mut planes = [Plane::default(); 4];
        let mut bytes = 0i32;
        for (plane, strip) in planes.iter_mut().zip(strips) {
            if strip.width <= 0 || strip.height <= 0 {
                return None;
            }
            let size = strip.pixels(scale);
            if whole.is_some_and(|n| n <= 0 || size.0 % n != 0 || size.1 % n != 0) {
                return None;
            }
            let stride = size.0.checked_mul(BYTES as i32)?;
            *plane = Plane { size, stride, offset: bytes };
            bytes = stride.checked_mul(size.1).and_then(|len| bytes.checked_add(len)).filter(|&all| all <= MAX_BYTES)?;
        }
        Some(Self { planes, bytes })
    }
}

/// Fills `out` with `strip`'s premultiplied ARGB8888 pixels, `pixels` of them, rows unpadded.
pub(crate) fn paint(spec: &ShadowSpec, strip: &Strip, pixels: (i32, i32), out: &mut [u8]) {
    let (columns, rows) = (pixels.0.max(0) as usize, pixels.1.max(0) as usize);
    let Some(stride) = columns.checked_mul(BYTES).filter(|&stride| stride > 0) else { return };
    if stride.checked_mul(rows).is_none_or(|len| out.len() < len) {
        return;
    }
    let size = (spec.size.0 as f32, spec.size.1 as f32);
    let radius = spec.radius.max(0.0).min(size.0.min(size.1) * 0.5);
    let look = if spec.active { &ACTIVE } else { &INACTIVE };
    let line = if spec.dark { LINE_ON_DARK } else { LINE_ON_LIGHT };
    // Units per device pixel, by this strip's own rounding.
    let step = (strip.width as f32 / columns as f32, strip.height as f32 / rows as f32);
    let pixel = step.0.max(step.1);
    let caster = [0.0, look.drop, size.0, size.1];
    let x_of = |column: usize| strip.x as f32 + (column as f32 + 0.5) * step.0;
    // Where the hairline can be: this near the window's box.
    let reach = 1.5 * pixel;
    // How far along an edge its corners bend it.
    let bend = CONTINUOUS_K * radius + pixel;

    let mut last: Option<(RowKey, Side)> = None;
    for row in 0..rows {
        let y = strip.y as f32 + (row as f32 + 0.5) * step.1;
        let shadow = Row::new(caster, radius, look.sigma, y);
        let side = Side::of(y, size.1, reach, bend);
        let key = (shadow.key(), side);
        let at = row * stride;
        if side != Side::Corner && last == Some(key) {
            out.copy_within(at - stride..at, at);
            continue;
        }
        last = Some(key);
        let flat = shadow.flat();
        for column in 0..columns {
            let x = x_of(column);
            let cover = match flat {
                Some((from, to, value)) if x >= from && x <= to => value,
                _ => shadow.at(x),
            };
            let mut alpha = (cover * look.alpha).clamp(0.0, 1.0);
            let mut level = 0.0;
            if side != Side::Far && x > -reach && x < size.0 + reach {
                let d = distance(size, radius, spec.continuous, x, y) / pixel;
                let on = (0.5 + d).clamp(0.0, 1.0) * (1.5 - d).clamp(0.0, 1.0) * line.1;
                level = line.0 * on;
                alpha = on + alpha * (1.0 - on);
            }
            out[at + column * BYTES..][..BYTES].copy_from_slice(&argb(alpha, level).to_le_bytes());
        }
    }
}

/// How a row meets the hairline. Two rows with the same shadow are the same pixels unless a
/// corner bends the line between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    /// Above or below it.
    Far,
    /// Along the window's straight sides.
    Straight,
    /// In reach of its corners, or of its top or bottom edge.
    Corner,
}

impl Side {
    fn of(y: f32, height: f32, reach: f32, bend: f32) -> Self {
        if y <= -reach || y >= height + reach {
            Side::Far
        } else if y >= bend && y <= height - bend {
            Side::Straight
        } else {
            Side::Corner
        }
    }
}

/// A grey of premultiplied `level` at `alpha`.
fn argb(alpha: f32, level: f32) -> u32 {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let a = byte(alpha);
    let v = byte(level).min(a);
    a << 24 | v << 16 | v << 8 | v
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: ShadowSpec =
        ShadowSpec { size: (320, 200), scale: 1.0, radius: 0.0, continuous: false, active: true, dark: false };
    const ROUNDED: ShadowSpec = ShadowSpec { radius: 12.0, continuous: true, ..SQUARE };
    const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

    fn painted(spec: &ShadowSpec) -> [(Strip, (i32, i32), Vec<u32>); 4] {
        strips(spec.size).map(|strip| {
            let pixels = strip.pixels(spec.scale);
            let mut bytes = vec![0xaa; pixels.0 as usize * pixels.1 as usize * BYTES];
            paint(spec, &strip, pixels, &mut bytes);
            let argb = bytes.chunks_exact(BYTES).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            (strip, pixels, argb)
        })
    }

    /// The strips as they land on screen: the window and the margin around it, in device pixels.
    fn screen(spec: &ShadowSpec) -> (usize, usize, Vec<u32>) {
        let px = |units: i32| (units as f32 * spec.scale).round() as i32;
        let (width, height) = (px(spec.size.0 + 2 * MARGIN) as usize, px(spec.size.1 + 2 * MARGIN) as usize);
        let mut out = vec![0; width * height];
        for (strip, pixels, argb) in painted(spec) {
            let (left, top) = (px(strip.x + MARGIN) as usize, px(strip.y + MARGIN) as usize);
            for y in 0..pixels.1 as usize {
                for x in 0..pixels.0 as usize {
                    let at = &mut out[(top + y) * width + left + x];
                    assert_eq!(*at, 0, "strips don't overlap");
                    *at = argb[y * pixels.0 as usize + x];
                }
            }
        }
        (width, height, out)
    }

    const fn alpha(argb: u32) -> u32 {
        argb >> 24
    }

    #[test]
    fn nothing_is_painted_inside_the_window_and_every_side_is_outside() {
        for base in [SQUARE, ROUNDED] {
            for scale in SCALES {
                let spec = ShadowSpec { scale, ..base };
                let (width, height, screen) = screen(&spec);
                let margin = (MARGIN as f32 * scale).round() as usize;
                assert_eq!(margin as f32, MARGIN as f32 * scale, "whole pixels at {scale}");
                for y in margin..height - margin {
                    for x in margin..width - margin {
                        assert_eq!(screen[y * width + x], 0, "({x}, {y}) at {scale}");
                    }
                }
                let (cx, cy) = (width / 2, height / 2);
                for at in [(margin - 1, cy), (width - margin, cy), (cx, margin - 1), (cx, height - margin)] {
                    assert!(alpha(screen[at.1 * width + at.0]) > 0, "{at:?} at {scale}");
                }
            }
        }
    }

    #[test]
    fn the_shadow_ends_before_its_strips_do() {
        for active in [true, false] {
            for scale in SCALES {
                let (width, height, screen) = screen(&ShadowSpec { scale, active, ..ROUNDED });
                for x in 0..width {
                    assert!(alpha(screen[x]) <= 1 && alpha(screen[(height - 1) * width + x]) <= 1);
                }
                for y in 0..height {
                    assert!(alpha(screen[y * width]) <= 1 && alpha(screen[y * width + width - 1]) <= 1);
                }
            }
        }
    }

    #[test]
    fn an_active_window_casts_the_stronger_shadow_and_both_fall_downwards() {
        let sum = |spec: &ShadowSpec, strip: usize| -> u64 {
            painted(spec)[strip].2.iter().map(|&p| u64::from(alpha(p))).sum()
        };
        let inactive = ShadowSpec { active: false, ..SQUARE };
        for strip in 0..4 {
            assert!(sum(&SQUARE, strip) > sum(&inactive, strip), "strip {strip}");
        }
        for spec in [SQUARE, inactive] {
            assert!(sum(&spec, 1) > sum(&spec, 0), "more below than above");
            assert_eq!(sum(&spec, 2), sum(&spec, 3), "the same left and right");
        }
    }

    #[test]
    fn a_hairline_of_one_device_pixel_sets_the_window_apart_from_its_own_colour() {
        for scale in SCALES {
            for (dark, light_line) in [(true, true), (false, false)] {
                let (width, height, screen) = screen(&ShadowSpec { scale, dark, ..SQUARE });
                let margin = (MARGIN as f32 * scale) as usize;
                let row = height / 2 * width;
                let (line, beyond) = (screen[row + margin - 1], screen[row + margin - 2]);
                assert_eq!(line & 0xff > 0, light_line, "{line:#x} at {scale}");
                assert_eq!(beyond & 0xff, 0, "only one pixel of it: {beyond:#x} at {scale}");
                assert!(alpha(line) > alpha(beyond) + 10, "{line:#x} {beyond:#x}");
            }
        }
    }

    #[test]
    fn pixels_are_premultiplied_and_mirror_left_to_right() {
        for spec in [ROUNDED, ShadowSpec { dark: true, active: false, scale: 1.5, ..ROUNDED }] {
            let (width, height, screen) = screen(&spec);
            for y in 0..height {
                for x in 0..width {
                    let p = screen[y * width + x];
                    assert!((p & 0xff) <= alpha(p) && (p >> 8 & 0xff) == (p & 0xff) && (p >> 16 & 0xff) == (p & 0xff));
                    let q = screen[y * width + width - 1 - x];
                    assert!(alpha(p).abs_diff(alpha(q)) <= 1, "({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn a_row_taken_from_the_one_above_is_what_painting_it_gives() {
        for spec in [SQUARE, ROUNDED, ShadowSpec { scale: 1.25, dark: true, ..ROUNDED }] {
            for (strip, pixels, whole) in painted(&spec) {
                // Each row by itself has no row above to take.
                for row in 0..pixels.1 {
                    let columns = pixels.0 as usize;
                    let step = strip.height as f32 / pixels.1 as f32;
                    let y = strip.y as f32 + (row as f32 + 0.5) * step;
                    let look = &ACTIVE;
                    let one = Row::new([0.0, look.drop, spec.size.0 as f32, spec.size.1 as f32], spec.radius, look.sigma, y);
                    let x = strip.x as f32 + 0.5 * strip.width as f32 / columns as f32;
                    if x < -2.0 {
                        let want = argb(one.at(x) * look.alpha, 0.0);
                        assert_eq!(whole[row as usize * columns], want, "row {row} of {strip:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_window_of_one_unit_has_a_shadow_and_one_of_none_has_no_sheet() {
        assert_eq!(Sheet::new(&strips((0, 0)), 1.0, None), None);
        assert_eq!(Sheet::new(&strips((1, 0)), 1.0, None), None, "nothing left or right of it");
        for scale in SCALES {
            let sheet = Sheet::new(&strips((1, 1)), scale, None).unwrap();
            assert_eq!(sheet.planes[2].size.1, 1.0f32.max((scale).round()) as i32);
        }
        for base in [SQUARE, ROUNDED] {
            let (width, height, screen) = screen(&ShadowSpec { size: (1, 1), ..base });
            let margin = MARGIN as usize;
            assert_eq!((width, height), (2 * margin + 1, 2 * margin + 1));
            assert_eq!(screen[margin * width + margin], 0, "the window itself");
            assert!(alpha(screen[(margin + 1) * width + margin]) > 0);
        }
        // Nobody asks for it, and it paints nothing it shouldn't.
        let none = ShadowSpec { size: (0, 0), ..ROUNDED };
        for strip in strips(none.size) {
            let mut bytes = vec![0; 44 * 88 * BYTES];
            paint(&none, &strip, (strip.width, strip.height), &mut bytes);
        }
    }

    #[test]
    fn a_sheet_lays_its_strips_end_to_end() {
        for scale in SCALES {
            let sheet = Sheet::new(&strips((7680, 4320)), scale, None).expect("an 8K window");
            let mut end = 0;
            for plane in sheet.planes {
                assert_eq!((plane.offset, plane.stride), (end, plane.size.0 * 4));
                end += plane.stride * plane.size.1;
            }
            assert_eq!(sheet.bytes, end);
        }
        let doubled = Sheet::new(&strips(SQUARE.size), 2.0, Some(2)).unwrap();
        assert!(doubled.planes.iter().all(|p| p.size.0 % 2 == 0 && p.size.1 % 2 == 0));
        assert_eq!(Sheet::new(&strips((321, 201)), 1.0, Some(2)), None, "no whole number of units");
        assert_eq!(Sheet::new(&strips(SQUARE.size), 1.0, Some(0)), None);
    }

    #[test]
    fn a_window_or_a_scale_past_all_reason_has_no_sheet() {
        let huge = [
            ((i32::MAX, i32::MAX), 1.0),
            ((i32::MAX, 1), 1.0),
            ((1, i32::MAX), 1.0),
            ((i32::MAX, i32::MAX), f32::MAX),
            ((320, 200), 1.0e9),
            ((320, 200), f32::MAX),
            // The stride fits an i32 and the strip's length doesn't.
            ((100_000, 200), 1000.0),
            // Each strip fits and the four don't.
            ((60_000, 60_000), 1.5),
        ];
        for (size, scale) in huge {
            assert_eq!(Sheet::new(&strips(size), scale, None), None, "{size:?} at {scale}");
            assert_eq!(Sheet::new(&strips(size), scale.ceil(), Some(scale.ceil() as i32)), None);
        }
    }

    #[test]
    fn a_buffer_too_small_is_left_alone() {
        let strip = strips(SQUARE.size)[0];
        let mut bytes = [7; 8];
        paint(&SQUARE, &strip, strip.pixels(1.0), &mut bytes);
        assert_eq!(bytes, [7; 8]);
        paint(&SQUARE, &strip, (i32::MAX, i32::MAX), &mut bytes);
        assert_eq!(bytes, [7; 8]);
    }
}
