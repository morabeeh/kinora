//! ICC profile → sRGB conversion with moxcms (pure Rust).
//! A broken or unsupported profile is logged and ignored: showing the image with slightly
//! wrong colours is better than not showing it.

use moxcms::{ColorProfile, Layout, TransformOptions};

use crate::RgbaImage;

/// Converts an image tagged with H.273 colour primaries / transfer characteristics (the
/// `nclx` box of AVIF and HEIF, e.g. Display P3 from phones) to sRGB. BT.709/sRGB and
/// "unspecified" are left alone; PQ/HLG (HDR) are left alone too: those need tone
/// mapping, not a gamut conversion (an open item in docs/qa/review-decode.md).
pub(crate) fn cicp_to_srgb(image: &mut RgbaImage, primaries: u16, transfer: u16) {
    use moxcms::{CicpColorPrimaries, CicpProfile, MatrixCoefficients, TransferCharacteristics};
    // 1 = BT.709, 2 = unspecified; transfer 16 = PQ, 18 = HLG.
    if matches!(primaries, 1 | 2) || matches!(transfer, 16 | 18) {
        return;
    }
    let (Ok(cp), Ok(tc)) = (
        u8::try_from(primaries)
            .map_err(|_| ())
            .and_then(|v| CicpColorPrimaries::try_from(v).map_err(|_| ())),
        u8::try_from(if transfer == 2 { 13 } else { transfer })
            .map_err(|_| ())
            .and_then(|v| TransferCharacteristics::try_from(v).map_err(|_| ())),
    ) else {
        return;
    };
    let profile = ColorProfile::new_from_cicp(CicpProfile {
        color_primaries: cp,
        transfer_characteristics: tc,
        matrix_coefficients: MatrixCoefficients::Bt709,
        full_range: true,
    });
    convert_rgb(image, &profile);
}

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
    if source.color_space == moxcms::DataColorSpace::Gray {
        gray_to_srgb(image, &source);
        return;
    }
    if source.color_space != moxcms::DataColorSpace::Rgb {
        return;
    }
    convert_rgb(image, &source);
}

fn convert_rgb(image: &mut RgbaImage, source: &ColorProfile) {
    if looks_like_srgb(source) {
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

/// Grey images with a grey profile (linear scans, gamma-1.8 Mac files): the decoders have
/// already spread grey into R = G = B; convert the tone curve to sRGB. Skipped when the
/// pixels are not actually grey (a mislabelled file) or the curve is already sRGB-like.
fn gray_to_srgb(image: &mut RgbaImage, source: &ColorProfile) {
    let srgb = ColorProfile::new_srgb();
    if source.gray_trc.is_some() && source.gray_trc == srgb.red_trc {
        return;
    }
    let pixels = image.pixels.as_chunks::<4>().0;
    if pixels.iter().any(|&[r, g, b, _]| r != g || g != b) {
        tracing::debug!("grey ICC profile on a colour image; ignoring the profile");
        return;
    }
    let gray: Vec<u8> = pixels.iter().flat_map(|&[v, _, _, a]| [v, a]).collect();
    let transform = match source.create_transform_8bit(
        Layout::GrayAlpha,
        &srgb,
        Layout::Rgba,
        TransformOptions::default(),
    ) {
        Ok(transform) => transform,
        Err(err) => {
            tracing::debug!(%err, "grey ICC transform unavailable; showing unconverted");
            return;
        }
    };
    let mut out = vec![0u8; image.pixels.len()];
    match transform.transform(&gray, &mut out) {
        Ok(()) => image.pixels = out,
        Err(err) => tracing::debug!(%err, "grey ICC transform failed; showing unconverted"),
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
    fn linear_gray_profile_is_converted() {
        // Linear grey 0.2158 is sRGB 128: a linear-light scan must not show up too dark.
        let linear = ColorProfile::new_gray_with_gamma(1.0).encode().unwrap();
        let mut img = RgbaImage::new(1, 1, vec![55, 55, 55, 200]).unwrap();
        to_srgb(&mut img, Some(&linear));
        let [r, g, b, a] = <[u8; 4]>::try_from(img.pixels.as_slice()).unwrap();
        assert!(
            (126..=130).contains(&r) && r == g && g == b && a == 200,
            "{r} {g} {b} {a}"
        );
        // A grey profile on a colour image is ignored.
        let mut img = RgbaImage::new(1, 1, vec![55, 10, 200, 255]).unwrap();
        to_srgb(&mut img, Some(&linear));
        assert_eq!(img.pixels, [55, 10, 200, 255]);
    }

    #[test]
    fn srgb_profile_is_a_no_op() {
        let srgb = ColorProfile::new_srgb().encode().unwrap();
        let mut img = RgbaImage::new(1, 1, vec![12, 34, 56, 255]).unwrap();
        to_srgb(&mut img, Some(&srgb));
        assert_eq!(img.pixels, [12, 34, 56, 255]);
    }
}
