//! Colour/tone adjustments (brief §5.7) as pure CPU functions.
//!
//! Every slider runs from −100 to +100 with 0 = "no change". All tone sliders and warmth
//! depend only on one channel's value, so they are baked into three 256-entry lookup
//! tables (one per channel); only saturation needs the pixel's other channels. That keeps
//! a 24 MP export to a few table lookups per pixel.
//!
//! Order: sRGB → linear light → warmth (white-balance gain) → exposure (×2^EV) → back to
//! sRGB → brightness → contrast → highlights → shadows → saturation.

use kinora_core::geometry::to_px;

/// One adjustment slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Adjustment {
    /// Midtone lift/lower (gamma), endpoints fixed.
    Brightness,
    /// Exposure in linear light: ±100 = ±2 EV.
    Exposure,
    /// Contrast around mid-grey.
    Contrast,
    /// Brighten (+) or recover (−) the bright half of the tones.
    Highlights,
    /// Lift (+) or deepen (−) the dark half of the tones.
    Shadows,
    /// −100 = black and white, +100 = double saturation.
    Saturation,
    /// Warmer (+, more red/less blue) or cooler (−).
    Warmth,
}

impl Adjustment {
    /// Every slider, in panel order.
    pub const ALL: [Self; 7] = [
        Self::Brightness,
        Self::Exposure,
        Self::Contrast,
        Self::Highlights,
        Self::Shadows,
        Self::Saturation,
        Self::Warmth,
    ];

    /// Slider label (English source string for the translation system).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Brightness => "Brightness",
            Self::Exposure => "Exposure",
            Self::Contrast => "Contrast",
            Self::Highlights => "Highlights",
            Self::Shadows => "Shadows",
            Self::Saturation => "Saturation",
            Self::Warmth => "Warmth",
        }
    }
}

/// Lowest slider value.
pub const MIN: f32 = -100.0;
/// Highest slider value.
pub const MAX: f32 = 100.0;

/// All slider values; `Default` is "no change".
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Adjustments {
    values: [f32; 7],
}

impl Adjustments {
    /// The value of one slider (−100…100).
    #[must_use]
    pub fn get(&self, which: Adjustment) -> f32 {
        self.values.get(index(which)).copied().unwrap_or(0.0)
    }

    /// Sets one slider, clamped to −100…100 (NaN → 0).
    pub fn set(&mut self, which: Adjustment, value: f32) {
        let value = if value.is_finite() {
            value.clamp(MIN, MAX)
        } else {
            0.0
        };
        if let Some(slot) = self.values.get_mut(index(which)) {
            *slot = value;
        }
    }

    /// Builder form of [`Adjustments::set`].
    #[must_use]
    pub fn with(mut self, which: Adjustment, value: f32) -> Self {
        self.set(which, value);
        self
    }

    /// `true` when every slider is at 0.
    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.values.iter().all(|v| v.abs() < 1e-4)
    }

    /// Prepares the lookup tables for applying these adjustments.
    #[must_use]
    pub fn prepare(&self) -> Prepared {
        let p = |a| f64::from(self.get(a)) / 100.0;
        let tone = Tone {
            exposure_gain: (p(Adjustment::Exposure) * 2.0).exp2(),
            brightness_gamma: (-p(Adjustment::Brightness)).exp2(),
            contrast: (p(Adjustment::Contrast) * 1.5).exp2(),
            highlights: p(Adjustment::Highlights),
            shadows: p(Adjustment::Shadows),
        };
        let warmth = p(Adjustment::Warmth) * 0.2;
        let gains = [1.0 + warmth, 1.0, 1.0 - warmth];
        let mut lut = [[0.0f64; 256]; 3];
        for (channel, gain) in lut.iter_mut().zip(gains) {
            for (value, slot) in (0u8..=255).zip(channel.iter_mut()) {
                *slot = tone.apply(f64::from(value) / 255.0, gain);
            }
        }
        let saturation = 1.0 + p(Adjustment::Saturation);
        let lut8 = lut.map(|channel| channel.map(unit_to_u8));
        Prepared {
            identity: self.is_identity(),
            lut,
            lut8,
            saturation,
            saturation_identity: (saturation - 1.0).abs() < 1e-6,
        }
    }

    /// Applies the adjustments to RGBA pixels in place (alpha unchanged).
    pub fn apply(&self, pixels: &mut [u8]) {
        self.prepare().apply(pixels);
    }
}

fn index(which: Adjustment) -> usize {
    match which {
        Adjustment::Brightness => 0,
        Adjustment::Exposure => 1,
        Adjustment::Contrast => 2,
        Adjustment::Highlights => 3,
        Adjustment::Shadows => 4,
        Adjustment::Saturation => 5,
        Adjustment::Warmth => 6,
    }
}

/// The tone curve parameters, in internal units.
#[derive(Debug, Clone, Copy)]
struct Tone {
    exposure_gain: f64,
    brightness_gamma: f64,
    contrast: f64,
    highlights: f64,
    shadows: f64,
}

impl Tone {
    /// Maps one sRGB channel value (0–1) through warmth `gain` and the tone curve.
    fn apply(self, v: f64, gain: f64) -> f64 {
        let linear = srgb_to_linear(v) * gain * self.exposure_gain;
        let mut v = linear_to_srgb(linear.clamp(0.0, 1.0));
        v = v.powf(self.brightness_gamma);
        v = ((v - 0.5) * self.contrast + 0.5).clamp(0.0, 1.0);
        // Highlights act on the upper half: t ∈ [0, 1], f(t) = t + a·t²·(1 − t). For
        // |a| ≤ 1 that is monotonic, keeps both ends, and joins the lower half smoothly.
        if v > 0.5 {
            let t = (v - 0.5) * 2.0;
            v = f64::midpoint(1.0, t + self.highlights * t * t * (1.0 - t));
        } else {
            // Shadows: the mirror image on the lower half.
            let t = (0.5 - v) * 2.0;
            v = 0.5 - 0.5 * (t - self.shadows * t * t * (1.0 - t));
        }
        v.clamp(0.0, 1.0)
    }
}

/// sRGB transfer function (decode).
fn srgb_to_linear(v: f64) -> f64 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// sRGB transfer function (encode).
fn linear_to_srgb(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// 0–1 → 0–255, rounded.
fn unit_to_u8(v: f64) -> u8 {
    u8::try_from(to_px(v.clamp(0.0, 1.0) * 255.0)).unwrap_or(u8::MAX)
}

/// Adjustments ready to apply (lookup tables built once per slider change).
#[derive(Debug, Clone)]
pub struct Prepared {
    identity: bool,
    lut: [[f64; 256]; 3],
    lut8: [[u8; 256]; 3],
    saturation: f64,
    saturation_identity: bool,
}

impl Prepared {
    /// `true` when applying is a no-op.
    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.identity
    }

    /// Applies to RGBA pixels in place (alpha unchanged).
    pub fn apply(&self, pixels: &mut [u8]) {
        if self.identity {
            return;
        }
        let [lr, lg, lb] = &self.lut8;
        let [fr, fg, fb] = &self.lut;
        for px in pixels.as_chunks_mut::<4>().0 {
            let [r, g, b, _] = px;
            let (ri, gi, bi) = (usize::from(*r), usize::from(*g), usize::from(*b));
            if self.saturation_identity {
                *r = lr.get(ri).copied().unwrap_or(*r);
                *g = lg.get(gi).copied().unwrap_or(*g);
                *b = lb.get(bi).copied().unwrap_or(*b);
            } else {
                let vr = fr.get(ri).copied().unwrap_or(0.0);
                let vg = fg.get(gi).copied().unwrap_or(0.0);
                let vb = fb.get(bi).copied().unwrap_or(0.0);
                // Rec. 709 luma on the sRGB values; mix each channel towards/away from it.
                let luma = 0.2126 * vr + 0.7152 * vg + 0.0722 * vb;
                let s = self.saturation;
                *r = unit_to_u8(luma + (vr - luma) * s);
                *g = unit_to_u8(luma + (vg - luma) * s);
                *b = unit_to_u8(luma + (vb - luma) * s);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn ramp() -> Vec<u8> {
        (0u8..=255).flat_map(|v| [v, v, v, 200]).collect()
    }

    #[test]
    fn identity_is_a_no_op() {
        let mut px = ramp();
        Adjustments::default().apply(&mut px);
        assert_eq!(px, ramp());
        // Non-zero but tiny values that round to identity in 8 bits are still exact.
        let prepared = Adjustments::default()
            .with(Adjustment::Brightness, 0.0)
            .prepare();
        assert!(prepared.is_identity());
    }

    #[test]
    fn set_clamps_and_rejects_nan() {
        let mut a = Adjustments::default();
        a.set(Adjustment::Contrast, 500.0);
        assert!((a.get(Adjustment::Contrast) - 100.0).abs() < f32::EPSILON);
        a.set(Adjustment::Contrast, f32::NAN);
        assert!(a.get(Adjustment::Contrast).abs() < f32::EPSILON);
    }

    #[test]
    fn sliders_move_in_the_right_direction() {
        let mid = |a: Adjustments| {
            let mut px = vec![128, 128, 128, 255];
            a.apply(&mut px);
            px
        };
        let zero = Adjustments::default();
        assert!(mid(zero.with(Adjustment::Brightness, 50.0))[0] > 128);
        assert!(mid(zero.with(Adjustment::Brightness, -50.0))[0] < 128);
        assert!(mid(zero.with(Adjustment::Exposure, 50.0))[0] > 128);
        assert!(mid(zero.with(Adjustment::Exposure, -50.0))[0] < 128);
        let warm = mid(zero.with(Adjustment::Warmth, 80.0));
        assert!(warm[0] > warm[1] && warm[1] > warm[2], "{warm:?}");

        let bright = |a: Adjustments, v: u8| {
            let mut px = vec![v, v, v, 255];
            a.apply(&mut px);
            px[0]
        };
        assert!(bright(zero.with(Adjustment::Contrast, 60.0), 200) > 200);
        assert!(bright(zero.with(Adjustment::Contrast, 60.0), 50) < 50);
        assert!(bright(zero.with(Adjustment::Highlights, 80.0), 200) > 200);
        assert!(bright(zero.with(Adjustment::Highlights, -80.0), 200) < 200);
        assert_eq!(bright(zero.with(Adjustment::Highlights, 80.0), 60), 60);
        assert!(bright(zero.with(Adjustment::Shadows, 80.0), 50) > 50);
        assert!(bright(zero.with(Adjustment::Shadows, -80.0), 50) < 50);
        assert_eq!(bright(zero.with(Adjustment::Shadows, 80.0), 220), 220);
    }

    #[test]
    fn saturation_minus_100_is_grey() {
        let mut px = vec![200, 40, 90, 255];
        Adjustments::default()
            .with(Adjustment::Saturation, -100.0)
            .apply(&mut px);
        assert!(px[0] == px[1] && px[1] == px[2], "{px:?}");
        assert_eq!(px[3], 255);
    }

    proptest! {
        /// Every tone slider alone keeps the tone order: a brighter input never becomes
        /// darker than a dimmer one (no banding inversions), and alpha is untouched.
        #[test]
        fn single_tone_sliders_are_monotonic(which in 0usize..5, value in -100.0f32..100.0) {
            let slider = Adjustment::ALL[which];
            let mut px = ramp();
            Adjustments::default().with(slider, value).apply(&mut px);
            for pair in px.chunks(4).collect::<Vec<_>>().windows(2) {
                prop_assert!(pair[0][0] <= pair[1][0], "{slider:?} {value}");
                prop_assert_eq!(pair[1][3], 200);
            }
        }

        /// Any combination stays in range (u8 can't overflow, but NaN/inf must not leak).
        #[test]
        fn any_combination_is_finite(values in proptest::array::uniform7(-100.0f32..100.0), r: u8, g: u8, b: u8) {
            let mut a = Adjustments::default();
            for (slider, v) in Adjustment::ALL.iter().zip(values) {
                a.set(*slider, v);
            }
            let prepared = a.prepare();
            prop_assert!(prepared.lut.iter().flatten().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
            let mut px = vec![r, g, b, 7];
            prepared.apply(&mut px);
            prop_assert_eq!(px[3], 7);
        }
    }
}
