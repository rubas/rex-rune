//! Colours moved to a wanted step of contrast.
use super::*;

/// `color` mixed in OKLab toward black or white, whichever stands further from `bg`, by the
/// least thousandth that holds `floor`:1 on `bg`; `color` itself when it holds it already.
pub fn push(color: u32, bg: u32, floor: f32) -> u32 {
    let toward = on(bg);
    (0..=1000)
        .map(|i| blend(color, toward, i as f32 / 1000.))
        .find(|&c| contrast(c, bg) >= floor)
        .unwrap_or(toward)
}

/// `color`'s OKLab lightness moved away from `bg` in steps of 1/2000, its hue and its chroma
/// (or `chroma`, when given) kept as far as sRGB holds them, until it holds `floor`:1 on `bg`.
pub fn deepen(color: u32, chroma: Option<f32>, bg: u32, floor: f32) -> u32 {
    away(oklab(color), chroma, bg, floor)
}

/// `color`'s hue and chroma (or `chroma`, when given) at the lightness nearest `bg`'s that
/// holds `target`:1 on `bg`: the colour a step of contrast stands at, whichever side of it
/// `color` starts.
pub fn lift(color: u32, chroma: Option<f32>, bg: u32, target: f32) -> u32 {
    let [_, a, b] = oklab(color);
    away([oklab(bg)[0], a, b], chroma, bg, target)
}

/// From OKLab `[l, a, b]`, its lightness away from `bg` in steps of 1/2000 with its hue and
/// chroma (or `chroma`), to the first that holds `floor`:1 on `bg`.
fn away([l, a, b]: [f32; 3], chroma: Option<f32>, bg: u32, floor: f32) -> u32 {
    let (a, b) = match chroma {
        Some(c) => {
            let hue = b.atan2(a);
            (c * hue.cos(), c * hue.sin())
        }
        None => (a, b),
    };
    let step = if on(bg) == 0 { -0.0005 } else { 0.0005 };
    (0..2000)
        .map(|i| pack(oklab_to_linear([l + step * i as f32, a, b]).map(srgb_encode)))
        .find(|&c| contrast(c, bg) >= floor)
        .unwrap_or(on(bg))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_push_moves_away_from_the_ground_only_as_far_as_its_floor() {
        for (color, bg) in [
            (0x4c4f69, 0xe3e4e8),
            (0x5d6079, 0xe3e4e8),
            (0x3b4252, 0x222730),
        ] {
            for floor in [3.5, 5.5, 8.] {
                let pushed = push(color, bg, floor);
                assert!(contrast(pushed, bg) >= floor);
                // It moved away from the ground, or held its floor already.
                let [l, ..] = oklab(pushed);
                assert!(contrast(color, bg) >= floor || (l < oklab(color)[0]) == is_light(bg));
            }
        }
        // A colour that holds its floor stays.
        assert_eq!(push(0xd8dee9, 0x222730, 10.), 0xd8dee9);
        assert_eq!(deepen(0xd8dee9, None, 0x222730, 3.5), 0xd8dee9);
    }

    #[test]
    fn a_lift_lands_on_its_step_of_contrast_from_either_side() {
        // From a colour brighter and one dimmer than the step, on a dark and a light rail.
        for (color, bg) in [
            (0xd8dee9, 0x222730),
            (0x3b4252, 0x222730),
            (0x4c4f69, 0xe3e4e8),
        ] {
            let lifted = lift(color, None, bg, 5.);
            let c = contrast(lifted, bg);
            assert!((5. ..5.1).contains(&c), "{color:06x} on {bg:06x}: {c}");
        }
    }

    #[test]
    fn deepening_keeps_hue_and_chroma() {
        // A pastel green, darkened on a light rail: the hue stays, the chroma too.
        let green = deepen(0xa3be8c, None, 0xe3e4e8, 3.5);
        assert!(contrast(green, 0xe3e4e8) >= 3.5 && contrast(green, 0xe3e4e8) < 3.6);
        let hue = |c: u32| {
            let [_, a, b] = oklab(c);
            (b.atan2(a).to_degrees(), a.hypot(b))
        };
        let (h0, c0) = hue(0xa3be8c);
        let (h1, c1) = hue(green);
        assert!(
            (h0 - h1).abs() < 1. && (c0 - c1).abs() < 0.003,
            "{h0} {c0} → {h1} {c1}"
        );
        // At a chroma asked for.
        let blue = deepen(0x81a1c1, Some(0.09), 0xe3e4e8, 3.5);
        let (h, c) = hue(blue);
        assert!((h - hue(0x81a1c1).0).abs() < 1. && (c - 0.09).abs() < 0.003);
    }
}
