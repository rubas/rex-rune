//! One row of a window's drop shadow and the distance to its outline, in the shader's own
//! arithmetic (`shade`), for `platform::wayland::csd_shadow`, which paints them into buffers no
//! frame of the window ever sees.

use bytemuck::Zeroable;

use super::shade::{ShadowRow, sd_rounded, shadow_row};
use crate::render::{Instance, KIND_SHADOW};

/// A row of the shadow a box casts: `at(x)` is its coverage there.
pub(crate) struct Row(ShadowRow, f32);

/// What a row's coverage depends on besides `x`; rows with equal keys are equal.
pub(crate) type RowKey = [u32; crate::render::instance::shader_consts::SHADOW_SAMPLES * 3 + 1];

impl Row {
    /// The row at `y` of the shadow of `[x, y, width, height]` with corners of `radius`, blurred
    /// by `sigma`.
    pub(crate) fn new(rect: [f32; 4], radius: f32, sigma: f32, y: f32) -> Self {
        let caster = Instance {
            rect,
            radii: [radius; 4],
            params: [0.0, KIND_SHADOW, sigma, 1.0],
            ..Instance::zeroed()
        };
        Self(shadow_row(&caster, y), rect[0] + rect[2] * 0.5)
    }

    pub(crate) fn key(&self) -> RowKey {
        self.0.key()
    }

    pub(crate) fn at(&self, x: f32) -> f32 {
        self.0.sum(x - self.1)
    }

    /// Where the coverage is one value: from its first `x` to its last, and that value.
    pub(crate) fn flat(&self) -> Option<(f32, f32, f32)> {
        let (reach, value) = self.0.mid;
        (reach > 0.0).then_some((self.1 - reach, self.1 + reach, value))
    }
}

/// The distance from `(x, y)` to the outline of `[0, 0, width, height]`, negative inside.
pub(crate) fn distance(size: (f32, f32), radius: f32, continuous: bool, x: f32, y: f32) -> f32 {
    let half = [size.0 * 0.5, size.1 * 0.5];
    let radius = if continuous { -radius } else { radius };
    sd_rounded([x - half[0], y - half[1]], half, [radius; 4])
}
