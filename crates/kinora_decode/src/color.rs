//! ICC profile → sRGB conversion with moxcms (pure Rust).
//! A broken or unsupported profile is logged and ignored: showing the image with slightly
//! wrong colours is better than not showing it.

use moxcms::{ColorProfile, Layout, TransformOptions};

use crate::RgbaImage;

/// Converts `image` from the embedded ICC profile to sRGB, in place. No-op for sRGB-like
/// profiles, CMYK/gray profiles (already converted by the decoder) and unparsable data.
pub(crate) fn to_srgb(image: &mut RgbaImage, icc: Option<&[u8]>) {
    let Some(icc) = icc.filter(|d| !d.is_empty()) else {
        return;
    };
    let source = match ColorProfile::new_from_slice(icc) {
        Ok(profile) => profile,
        Err(err) => {
            tracing::debug!(%err, "ignoring unreadable ICC profile");
            return;
        }
    };
    if source.color_space != moxcms::DataColorSpace::Rgb || looks_like_srgb(&source) {
        return;
    }
    let target = ColorProfile::new_srgb();
    match source.create_transform_8bit(
        Layout::Rgba,
        &target,
        Layout::Rgba,
        TransformOptions::default(),
    ) {
        Ok(transform) => {
            let mut out = vec![0u8; image.pixels.len()];
            if let Err(err) = transform.transform(&image.pixels, &mut out) {
                tracing::debug!(%err, "ICC transform failed; showing unconverted");
                return;
            }
            image.pixels = out;
        }
        Err(err) => tracing::debug!(%err, "ICC transform unavailable; showing unconverted"),
    }
}

/// sRGB-equivalent profiles are common (cameras embed "sRGB IEC61966-2.1"); skip the work.
fn looks_like_srgb(profile: &ColorProfile) -> bool {
    let srgb = ColorProfile::new_srgb();
    let close = |a: moxcms::Xyzd, b: moxcms::Xyzd| {
        (a.x - b.x).abs() < 0.002 && (a.y - b.y).abs() < 0.002 && (a.z - b.z).abs() < 0.002
    };
    profile.is_matrix_shaper()
        && close(profile.red_colorant, srgb.red_colorant)
        && close(profile.green_colorant, srgb.green_colorant)
        && close(profile.blue_colorant, srgb.blue_colorant)
        && profile.red_trc == srgb.red_trc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garbage_profile_is_ignored() {
        let mut img = RgbaImage::new(1, 1, vec![10, 20, 30, 255]).unwrap();
        to_srgb(&mut img, Some(b"not an icc profile"));
        assert_eq!(img.pixels, [10, 20, 30, 255]);
        to_srgb(&mut img, None);
        assert_eq!(img.pixels, [10, 20, 30, 255]);
    }

    #[test]
    fn display_p3_red_becomes_clipped_srgb_red() {
        let p3 = ColorProfile::new_display_p3().encode().unwrap();
        let mut img = RgbaImage::new(1, 1, vec![255, 0, 0, 255]).unwrap();
        to_srgb(&mut img, Some(&p3));
        // P3 red is outside sRGB: red stays saturated, green/blue stay low, alpha kept.
        assert!(
            img.pixels[0] > 240 && img.pixels[1] < 40 && img.pixels[3] == 255,
            "{:?}",
            img.pixels
        );
    }

    #[test]
    fn srgb_profile_is_a_no_op() {
        let srgb = ColorProfile::new_srgb().encode().unwrap();
        let mut img = RgbaImage::new(1, 1, vec![12, 34, 56, 255]).unwrap();
        to_srgb(&mut img, Some(&srgb));
        assert_eq!(img.pixels, [12, 34, 56, 255]);
    }
}
