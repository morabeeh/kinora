//! Per-format decoders. Each returns an oriented, sRGB [`RgbaImage`].

use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};

use kinora_core::geometry::to_px;

use crate::{
    DecodeError, Decoded, Format, Request, RgbaImage, animation, check_size, color, exif_info,
    guard, isobmff, sniff,
};

pub(crate) fn decode(format: Format, request: &Request<'_>) -> Result<Decoded, DecodeError> {
    match format {
        Format::Jpeg => jpeg(request),
        Format::Heif => heif(request),
        Format::Avif => avif(request),
        Format::Jxl => jxl(request),
        Format::Svg => svg(request),
        Format::Ico => with_image_crate(Format::Ico, request).or_else(|err| ico_png(request, err)),
        other => with_image_crate(other, request),
    }
}

/// The `image` ICO decoder rejects PNG entries that are not RGBA, and entries whose
/// directory size differs from the PNG inside (0 means 256). Other viewers show those, so
/// fall back to decoding the largest PNG entry ourselves.
fn ico_png(request: &Request<'_>, original: DecodeError) -> Result<Decoded, DecodeError> {
    let bytes = request.bytes;
    let le16 = |at: usize| {
        bytes
            .get(at..at + 2)
            .and_then(|b| <[u8; 2]>::try_from(b).ok())
            .map(u16::from_le_bytes)
    };
    let le32 = |at: usize| {
        bytes
            .get(at..at + 4)
            .and_then(|b| <[u8; 4]>::try_from(b).ok())
            .map(u32::from_le_bytes)
    };
    let count = usize::from(le16(4).ok_or_else(|| original.clone())?);
    let best = (0..count)
        .filter_map(|i| {
            let entry = 6 + 16 * i;
            let edge = |v: u8| if v == 0 { 256 } else { u32::from(v) };
            let (w, h) = (edge(*bytes.get(entry)?), edge(*bytes.get(entry + 1)?));
            let size = usize::try_from(le32(entry + 8)?).ok()?;
            let offset = usize::try_from(le32(entry + 12)?).ok()?;
            let end = offset.checked_add(size)?.min(bytes.len());
            let payload = bytes.get(offset..end)?;
            payload
                .starts_with(b"\x89PNG")
                .then_some((u64::from(w) * u64::from(h), payload))
        })
        .max_by_key(|&(area, _)| area);
    let Some((_, png)) = best else {
        return Err(original);
    };
    let inner = Request::new(png)
        .max_bytes(request.max_bytes)
        .animation(false);
    let decoded = with_image_crate(Format::Png, &inner).map_err(|_| original)?;
    Ok(Decoded {
        format: Format::Ico,
        ..decoded
    })
}

fn finish(
    image: RgbaImage,
    format: Format,
    full_size: (u32, u32),
    frames: Option<Vec<crate::Frame>>,
) -> Decoded {
    let has_alpha = image.has_alpha();
    Decoded {
        image,
        format,
        full_size,
        frames,
        has_alpha,
    }
}

fn image_format(format: Format) -> Option<image::ImageFormat> {
    use image::ImageFormat as F;
    Some(match format {
        Format::Jpeg => F::Jpeg,
        Format::Png => F::Png,
        Format::Gif => F::Gif,
        Format::WebP => F::WebP,
        Format::Bmp => F::Bmp,
        Format::Ico => F::Ico,
        Format::Tiff => F::Tiff,
        Format::Tga => F::Tga,
        Format::Pnm => F::Pnm,
        Format::Qoi => F::Qoi,
        Format::Dds => F::Dds,
        Format::Hdr => F::Hdr,
        Format::Exr => F::OpenExr,
        Format::Avif | Format::Heif | Format::Jxl | Format::Svg => return None,
    })
}

/// Everything the `image` crate handles, with orientation, ICC, HDR tone mapping and
/// animation frames.
fn with_image_crate(format: Format, request: &Request<'_>) -> Result<Decoded, DecodeError> {
    let fmt = image_format(format).ok_or(DecodeError::Unsupported)?;
    let mut reader = image::ImageReader::with_format(Cursor::new(request.bytes), fmt);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(request.max_bytes.saturating_mul(2));
    reader.limits(limits);
    let image_error = |err| DecodeError::from_image(format, err);
    let mut decoder = reader.into_decoder().map_err(image_error)?;
    let (w, h) = image::ImageDecoder::dimensions(&decoder);
    check_size(w, h, request.max_bytes)?;
    check_peak(&decoder, w, h, request.max_bytes)?;
    let orientation = image::ImageDecoder::orientation(&mut decoder)
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let icc = image::ImageDecoder::icc_profile(&mut decoder)
        .ok()
        .flatten();
    let mut dynamic = image::DynamicImage::from_decoder(decoder).map_err(image_error)?;
    dynamic.apply_orientation(orientation);
    let mut rgba = match &dynamic {
        image::DynamicImage::ImageRgb32F(_) | image::DynamicImage::ImageRgba32F(_) => {
            tone_map(&dynamic)
        }
        _ => {
            let buf = dynamic.into_rgba8();
            let (w, h) = buf.dimensions();
            RgbaImage::new(w, h, buf.into_raw())
        }
    }
    .ok_or_else(|| DecodeError::corrupt("unexpected buffer size"))?;
    color::to_srgb(&mut rgba, icc.as_deref());
    let mut frames =
        if request.animation && matches!(format, Format::Gif | Format::WebP | Format::Png) {
            animation::frames(request.bytes, format, request.max_bytes)
        } else {
            None
        };
    // Same colour conversion for every frame, or an ICC-tagged animation jumps in colour
    // between the still first frame and the animation (DEC-16).
    if icc.is_some() {
        for frame in frames.iter_mut().flatten() {
            color::to_srgb(&mut frame.image, icc.as_deref());
        }
    }
    let size = (rgba.width, rgba.height);
    Ok(finish(rgba, format, size, frames))
}

/// `check_size` counts the RGBA8 result (4 B/px), but the decoder's own buffer comes first:
/// 8 B/px for 16-bit RGBA, 16 B/px for float, plus a 16 B/px float copy in `tone_map`.
/// A 16-bit 16000² PNG under a 1.5 GB budget allocated 2 GB + 1 GB and the app aborted on
/// the failed allocation (DEC-21). The peak may use up to twice the budget, the same head
/// room `max_alloc` already gives the decoders.
fn check_peak(
    decoder: &impl image::ImageDecoder,
    w: u32,
    h: u32,
    max_bytes: u64,
) -> Result<(), DecodeError> {
    use image::ColorType as C;
    let pixels = u64::from(w).saturating_mul(u64::from(h));
    let colour = decoder.color_type();
    // An RGBA8 buffer is moved into the result; anything else is converted into a new one.
    let rgba = if colour == C::Rgba8 {
        0
    } else {
        pixels.saturating_mul(4)
    };
    let float_copy = if matches!(colour, C::Rgb32F | C::Rgba32F) {
        pixels.saturating_mul(16)
    } else {
        0
    };
    let peak = decoder
        .total_bytes()
        .saturating_add(rgba)
        .saturating_add(float_copy);
    if peak > max_bytes.saturating_mul(2) {
        tracing::info!(peak, max_bytes, "decode would need too much memory");
        return Err(DecodeError::TooLarge {
            width: w,
            height: h,
        });
    }
    Ok(())
}

/// HDR/EXR hold linear light values that can exceed 1.0. Reinhard tone mapping plus the
/// sRGB transfer curve gives a natural-looking picture instead of blown-out white.
fn tone_map(dynamic: &image::DynamicImage) -> Option<RgbaImage> {
    let buf = dynamic.to_rgba32f();
    let (width, height) = buf.dimensions();
    let encode = |v: f32| {
        let v = if v.is_finite() { v.max(0.0) } else { 0.0 };
        let mapped = v / (1.0 + v);
        let srgb = if mapped <= 0.003_130_8 {
            mapped * 12.92
        } else {
            1.055 * mapped.powf(1.0 / 2.4) - 0.055
        };
        u8::try_from(to_px(f64::from(srgb) * 255.0).min(255)).unwrap_or(u8::MAX)
    };
    let pixels = buf
        .pixels()
        .flat_map(|p| {
            let [red, green, blue, a] = p.0;
            let alpha = u8::try_from(to_px(f64::from(a.clamp(0.0, 1.0)) * 255.0).min(255))
                .unwrap_or(u8::MAX);
            [encode(red), encode(green), encode(blue), alpha]
        })
        .collect();
    RgbaImage::new(width, height, pixels)
}

/// JPEG: DCT-scaled decode via jpeg-decoder when a smaller screen target is given (or the
/// full image would not fit in memory); otherwise the faster full decoder in `image`.
fn jpeg(request: &Request<'_>) -> Result<Decoded, DecodeError> {
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(request.bytes));
    decoder.read_info().map_err(jpeg_error)?;
    let info = decoder
        .info()
        .ok_or_else(|| DecodeError::corrupt("no JPEG header"))?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    let orientation = exif_info::orientation(request.bytes);
    let swapped = matches!(
        orientation,
        crate::Orientation::Transpose
            | crate::Orientation::Rotate90
            | crate::Orientation::Transverse
            | crate::Orientation::Rotate270
    );
    let full_size = if swapped { (h, w) } else { (w, h) };
    // A tiny file claiming a gigantic size is a "decompression bomb": even a scaled decode
    // would walk every block for minutes. Real JPEGs stay far below 10 000 pixels per byte
    // (a flat grey 8×8 block still costs a few bits).
    let pixels = u64::from(w) * u64::from(h);
    let len = u64::try_from(request.bytes.len())
        .unwrap_or(u64::MAX)
        .max(1);
    if pixels > 16_000_000 && pixels / len > 10_000 {
        return Err(DecodeError::Corrupt(format!(
            "header claims {w}×{h} pixels but the file has only {len} bytes"
        )));
    }
    let too_big = check_size(w, h, request.max_bytes).is_err();
    // Target in stored (unrotated) orientation. Too big for memory: the largest DCT
    // reduction (1/2, 1/4, 1/8) that fits; `scale` picks the smallest reduction covering
    // the target, so asking for exactly that size selects it.
    let target = match request.target {
        Some((tw, th)) => Some(if swapped { (th, tw) } else { (tw, th) }),
        None if too_big => Some(dct_fitting(w, h, request.max_bytes)),
        None => None,
    };
    let wants_scaling =
        target.is_some_and(|(tw, th)| tw.saturating_mul(2) <= w && th.saturating_mul(2) <= h);
    let cmyk = info.pixel_format == jpeg_decoder::PixelFormat::CMYK32;
    if !wants_scaling || cmyk {
        if too_big {
            return Err(DecodeError::TooLarge {
                width: w,
                height: h,
            });
        }
        return with_image_crate(Format::Jpeg, request);
    }
    let (tw, th) = target.unwrap_or((w, h));
    let clamp16 = |v: u32| u16::try_from(v.max(1)).unwrap_or(u16::MAX);
    let (sw, sh) = decoder
        .scale(clamp16(tw), clamp16(th))
        .map_err(jpeg_error)?;
    let (sw, sh) = (u32::from(sw), u32::from(sh));
    // Even 1/8 can be too much for a giant image on a small budget.
    if check_size(sw, sh, request.max_bytes).is_err() {
        return Err(DecodeError::TooLarge {
            width: w,
            height: h,
        });
    }
    let raw = decoder.decode().map_err(jpeg_error)?;
    let pixels: Vec<u8> = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => raw
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, u8::MAX])
            .collect(),
        jpeg_decoder::PixelFormat::L8 => raw.iter().flat_map(|&v| [v, v, v, u8::MAX]).collect(),
        jpeg_decoder::PixelFormat::L16 => raw
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[hi, _]| [hi, hi, hi, u8::MAX])
            .collect(),
        jpeg_decoder::PixelFormat::CMYK32 => return Err(DecodeError::Unsupported),
    };
    let mut image =
        RgbaImage::new(sw, sh, pixels).ok_or_else(|| DecodeError::corrupt("short JPEG data"))?;
    color::to_srgb(&mut image, decoder.icc_profile().as_deref());
    Ok(finish(
        image.oriented(orientation),
        Format::Jpeg,
        full_size,
        None,
    ))
}

fn jpeg_error(err: jpeg_decoder::Error) -> DecodeError {
    use jpeg_decoder::UnsupportedFeature as F;
    match err {
        jpeg_decoder::Error::Unsupported(feature) => DecodeError::UnsupportedFeature {
            format: "JPEG",
            feature: match feature {
                F::ArithmeticEntropyCoding => "arithmetic coding".into(),
                F::Hierarchical => "hierarchical coding".into(),
                F::SamplePrecision(bits) => format!("{bits}-bit samples"),
                other => format!("{other:?}"),
            },
        },
        other => DecodeError::corrupt(other),
    }
}

/// The largest JPEG DCT-scaled size (1/2, 1/4, 1/8) whose RGBA fits in `max_bytes`;
/// 1/8 when none does (the caller then reports "too large").
fn dct_fitting(w: u32, h: u32, max_bytes: u64) -> (u32, u32) {
    let at = |d: u32| (w.div_ceil(d).max(1), h.div_ceil(d).max(1));
    [2, 4, 8]
        .into_iter()
        .map(at)
        .find(|&(sw, sh)| check_size(sw, sh, max_bytes).is_ok())
        .unwrap_or_else(|| at(8))
}

#[cfg(feature = "heif")]
fn heif(request: &Request<'_>) -> Result<Decoded, DecodeError> {
    use libheif_rs::{ColorSpace, HeifContext, LibHeif, RgbChroma};
    let lib = LibHeif::new();
    let ctx = HeifContext::read_from_bytes(request.bytes).map_err(DecodeError::corrupt)?;
    let missing_codec = |err: libheif_rs::HeifError| {
        if matches!(err.sub_code, libheif_rs::HeifErrorSubCode::UnsupportedCodec) {
            // Usually the libde265 plugin package is not installed (Linux: libheif-plugin-libde265).
            DecodeError::MissingCodec("HEVC (HEIC)")
        } else {
            DecodeError::corrupt(err)
        }
    };
    let handle = ctx.primary_image_handle().map_err(DecodeError::corrupt)?;
    check_size(handle.width(), handle.height(), request.max_bytes)?;
    let icc = handle.color_profile_raw().map(|p| p.data);
    // libheif applies the rotation/mirror boxes (irot/imir) itself.
    let decoded = lib
        .decode(&handle, ColorSpace::Rgb(RgbChroma::Rgba), None)
        .map_err(missing_codec)?;
    let planes = decoded.planes();
    let plane = planes
        .interleaved
        .ok_or_else(|| DecodeError::corrupt("no interleaved plane"))?;
    let (w, h) = (plane.width, plane.height);
    let row_bytes = usize::try_from(w).map_err(DecodeError::corrupt)? * 4;
    let rows = usize::try_from(h).map_err(DecodeError::corrupt)?;
    let mut pixels = Vec::with_capacity(row_bytes * rows);
    for row in plane.data.chunks(plane.stride.max(1)).take(rows) {
        pixels.extend_from_slice(
            row.get(..row_bytes)
                .ok_or_else(|| DecodeError::corrupt("short row"))?,
        );
    }
    let mut image =
        RgbaImage::new(w, h, pixels).ok_or_else(|| DecodeError::corrupt("short HEIF data"))?;
    if icc.is_some() {
        color::to_srgb(&mut image, icc.as_deref());
    } else if let Some(info) = isobmff::primary_info(request.bytes) {
        // libheif hands out nclx-only files (phones: Display P3) unconverted.
        apply_heif_colour(&mut image, &info);
    }
    Ok(finish(image, Format::Heif, (w, h), None))
}

#[cfg(not(feature = "heif"))]
fn heif(_request: &Request<'_>) -> Result<Decoded, DecodeError> {
    Err(DecodeError::NotCompiled("HEIC/HEIF"))
}

/// Longest we wait for one AVIF decode before giving up on it (its thread is left behind).
const AVIF_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// AVIF via avif-decode → rav1d (memory-safe Rust AV1 decoder), on a guarded thread: a
/// rav1d panic would otherwise abort the process (see `guard`). avif-decode ignores the
/// HEIF rotation/mirror properties, so we read and apply those ourselves.
fn avif(request: &Request<'_>) -> Result<Decoded, DecodeError> {
    let info = isobmff::primary_info(request.bytes).unwrap_or_default();
    if let Some((w, h)) = info.size {
        check_size(w, h, request.max_bytes)?;
    }
    let bytes = request.bytes.to_vec();
    let max_bytes = request.max_bytes;
    let decoded = guard::run("kinora-avif", AVIF_TIMEOUT, move || {
        catch_unwind(AssertUnwindSafe(|| avif_pixels(&bytes, max_bytes)))
            .unwrap_or(Err(DecodeError::Panicked))
    });
    let image = match decoded {
        Ok(result) => result,
        Err(guard::Failure::TimedOut) => {
            Err(DecodeError::corrupt("the AV1 decoder did not finish"))
        }
        Err(guard::Failure::Panicked | guard::Failure::Refused) => Err(DecodeError::Panicked),
    };
    let image = match image {
        Err(DecodeError::Corrupt(_)) if is_image_sequence(request.bytes) => {
            return Err(DecodeError::UnsupportedFeature {
                format: "AVIF",
                feature: "animation".into(),
            });
        }
        other => other?,
    };
    let mut image = image;
    // avif-decode converts YUV → RGB but not the colour space.
    apply_heif_colour(&mut image, &info);
    let image = info
        .transforms
        .iter()
        .fold(image, |image, &step| image.oriented(step));
    let size = (image.width, image.height);
    Ok(finish(image, Format::Avif, size, None))
}

/// ICC beats nclx when a file has both (as libheif and browsers do).
fn apply_heif_colour(image: &mut RgbaImage, info: &isobmff::PrimaryInfo) {
    if let Some(icc) = &info.icc {
        color::to_srgb(image, Some(icc));
    } else if let Some((primaries, transfer)) = info.nclx {
        color::cicp_to_srgb(image, primaries, transfer);
    }
}

/// `ftyp` says `avis` (an AVIF image sequence).
fn is_image_sequence(bytes: &[u8]) -> bool {
    bytes.get(4..12) == Some(b"ftypavis".as_slice())
        || crate::sniff::compatible_brands(bytes).any(|b| b == b"avis")
}

fn avif_pixels(bytes: &[u8], max_bytes: u64) -> Result<RgbaImage, DecodeError> {
    use avif_decode::Image;
    let image = avif_decode::Decoder::from_avif(bytes)
        .map_err(DecodeError::corrupt)?
        .to_image()
        .map_err(DecodeError::corrupt)?;
    let hi = |v: u16| v.to_be_bytes()[0];
    let (w, h, pixels): (usize, usize, Vec<u8>) = match image {
        Image::Rgba8(img) => (
            img.width(),
            img.height(),
            img.pixels().flat_map(|p| [p.r, p.g, p.b, p.a]).collect(),
        ),
        Image::Rgb8(img) => (
            img.width(),
            img.height(),
            img.pixels()
                .flat_map(|p| [p.r, p.g, p.b, u8::MAX])
                .collect(),
        ),
        Image::Rgba16(img) => (
            img.width(),
            img.height(),
            img.pixels()
                .flat_map(|p| [hi(p.r), hi(p.g), hi(p.b), hi(p.a)])
                .collect(),
        ),
        Image::Rgb16(img) => (
            img.width(),
            img.height(),
            img.pixels()
                .flat_map(|p| [hi(p.r), hi(p.g), hi(p.b), u8::MAX])
                .collect(),
        ),
        Image::Gray8(img) => (
            img.width(),
            img.height(),
            img.pixels()
                .flat_map(|p| {
                    let v = p.value();
                    [v, v, v, u8::MAX]
                })
                .collect(),
        ),
        Image::Gray16(img) => (
            img.width(),
            img.height(),
            img.pixels()
                .flat_map(|p| {
                    let v = hi(p.value());
                    [v, v, v, u8::MAX]
                })
                .collect(),
        ),
    };
    let w = u32::try_from(w).map_err(DecodeError::corrupt)?;
    let h = u32::try_from(h).map_err(DecodeError::corrupt)?;
    check_size(w, h, max_bytes)?;
    RgbaImage::new(w, h, pixels).ok_or_else(|| DecodeError::corrupt("short AVIF data"))
}

/// JPEG XL via jxl-oxide, rendered to sRGB. jxl-oxide applies the orientation itself.
fn jxl(request: &Request<'_>) -> Result<Decoded, DecodeError> {
    use jxl_oxide::{EnumColourEncoding, JxlImage, RenderingIntent};
    let mut image = JxlImage::builder()
        .read(Cursor::new(request.bytes))
        .map_err(DecodeError::corrupt)?;
    check_size(image.width(), image.height(), request.max_bytes)?;
    // An embedded ICC (not an enum colour space) needs a CMS, which jxl-oxide lacks here:
    // render in the image's own space and convert with moxcms below.
    let has_icc = image.original_icc().is_some();
    if !has_icc {
        image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    }
    let render = image.render_frame(0).map_err(DecodeError::corrupt)?;
    let mut stream = render.stream();
    let (w, h, channels) = (stream.width(), stream.height(), stream.channels());
    check_size(w, h, request.max_bytes)?;
    let count = usize::try_from(u64::from(w) * u64::from(h) * u64::from(channels))
        .map_err(DecodeError::corrupt)?;
    let mut samples = vec![0u8; count];
    stream.write_to_buffer(&mut samples);
    let pixels: Vec<u8> = match channels {
        1 => samples.iter().flat_map(|&v| [v, v, v, u8::MAX]).collect(),
        2 => samples
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[v, a]| [v, v, v, a])
            .collect(),
        3 => samples
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, u8::MAX])
            .collect(),
        4 => samples,
        _ => return Err(DecodeError::Unsupported),
    };
    let mut out =
        RgbaImage::new(w, h, pixels).ok_or_else(|| DecodeError::corrupt("short JPEG XL data"))?;
    if has_icc {
        // Lossless (non-XYB) pixels come out in the embedded profile; XYB images are
        // rendered into whatever `rendered_icc` describes.
        let icc = if image.image_header().metadata.xyb_encoded {
            image.rendered_icc()
        } else {
            image.original_icc().map(<[u8]>::to_vec).unwrap_or_default()
        };
        color::to_srgb(&mut out, Some(&icc));
    }
    Ok(finish(out, Format::Jxl, (w, h), None))
}

/// Largest side we render an SVG at (keeps memory bounded for absurd viewBox sizes).
const SVG_MAX_SIDE: f64 = 8192.0;

/// Largest SVG text we accept after SVGZ inflation (the biggest real-world maps are a few
/// tens of MB); a 1 MB SVGZ can otherwise inflate to gigabytes.
const SVG_MAX_TEXT: u64 = 128 * 1024 * 1024;

/// Deepest element nesting we hand to usvg/resvg. Both recurse per level, and a deeper
/// document overflows the stack, which aborts the process (no unwinding, no catch).
/// Measured (release, 2 MiB worker stack): ~750 levels of `<g opacity>` overflow; usvg's
/// own default limit is 1024. Real drawings nest a few dozen levels.
pub(crate) const SVG_MAX_DEPTH: usize = 256;

/// SVG images embedded as `data:` URLs inside an SVG: at most this deep a chain, and each
/// at most [`SVG_MAX_NESTED_DEPTH`] levels deep, so the total stays far below the overflow.
const SVG_MAX_NESTED_IMAGES: usize = 2;
const SVG_MAX_NESTED_DEPTH: usize = 64;

thread_local! {
    static SVG_NESTING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// usvg's `data:` URL resolver, refusing SVG images nested too deep (see above).
fn svg_data_resolver() -> resvg::usvg::ImageHrefDataResolverFn<'static> {
    let default = resvg::usvg::ImageHrefResolver::default_data_resolver();
    Box::new(move |mime, data, options, resolvers| {
        let is_svg = mime == "image/svg+xml"
            || (mime == "text/plain"
                && !matches!(
                    sniff::sniff(&data, None),
                    Some(Format::Png | Format::Jpeg | Format::Gif | Format::WebP)
                ));
        if is_svg {
            let level = SVG_NESTING.with(std::cell::Cell::get);
            let text = svg_text(&data).ok()?;
            if level >= SVG_MAX_NESTED_IMAGES
                || xml_depth(&text, SVG_MAX_NESTED_DEPTH) > SVG_MAX_NESTED_DEPTH
            {
                tracing::debug!(level, "skipping a nested SVG image");
                return None;
            }
            SVG_NESTING.with(|n| n.set(level + 1));
            let kind = default(mime, data, options, resolvers);
            SVG_NESTING.with(|n| n.set(level));
            kind
        } else {
            default(mime, data, options, resolvers)
        }
    })
}

fn svg_fonts() -> &'static resvg::usvg::FontdbResolver {
    static FONTS: std::sync::OnceLock<resvg::usvg::FontdbResolver> = std::sync::OnceLock::new();
    // System fonts load lazily, on the first SVG that actually contains text.
    FONTS.get_or_init(resvg::usvg::FontdbResolver::system)
}

/// The SVG text: inflated (with a size cap) when it is SVGZ.
fn svg_text(bytes: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>, DecodeError> {
    use std::io::Read as _;
    if !bytes.starts_with(&[0x1F, 0x8B]) {
        return Ok(std::borrow::Cow::Borrowed(bytes));
    }
    let mut text = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(SVG_MAX_TEXT + 1)
        .read_to_end(&mut text)
        .map_err(DecodeError::corrupt)?;
    if u64::try_from(text.len()).unwrap_or(u64::MAX) > SVG_MAX_TEXT {
        return Err(DecodeError::corrupt(
            "the SVGZ file inflates to more than 128 MB",
        ));
    }
    Ok(std::borrow::Cow::Owned(text))
}

/// Maximum element nesting depth of an XML text, by a cheap byte scan (comments, CDATA,
/// processing instructions, declarations and quoted attribute values are skipped). Stops
/// counting once `limit` is passed.
pub(crate) fn xml_depth(text: &[u8], limit: usize) -> usize {
    let find = |from: usize, needle: &[u8]| {
        text.get(from..)
            .and_then(|rest| rest.windows(needle.len()).position(|w| w == needle))
            .map_or(text.len(), |at| from + at + needle.len())
    };
    let (mut depth, mut max, mut i) = (0usize, 0usize, 0usize);
    while i < text.len() && max <= limit {
        let Some(at) = text
            .get(i..)
            .and_then(|rest| rest.iter().position(|&b| b == b'<'))
        else {
            break;
        };
        i += at;
        let rest = text.get(i..).unwrap_or_default();
        if rest.starts_with(b"<!--") {
            i = find(i + 4, b"-->");
        } else if rest.starts_with(b"<![CDATA[") {
            i = find(i + 9, b"]]>");
        } else if rest.starts_with(b"<?") {
            i = find(i + 2, b"?>");
        } else if rest.starts_with(b"<!") {
            // DOCTYPE with an internal subset: skip to the matching "]>" or ">".
            let close = find(i + 2, b">");
            let bracket = text.get(i..close).is_some_and(|t| t.contains(&b'['));
            i = if bracket { find(i + 2, b"]>") } else { close };
        } else if rest.starts_with(b"</") {
            depth = depth.saturating_sub(1);
            i = find(i + 2, b">");
        } else {
            // Start tag: walk to its end, skipping quoted attribute values.
            let mut j = i + 1;
            let mut quote = None;
            let mut self_closing = false;
            while let Some(&b) = text.get(j) {
                match (quote, b) {
                    (Some(q), _) if b == q => quote = None,
                    (None, b'"' | b'\'') => quote = Some(b),
                    (None, b'>') => {
                        self_closing = text.get(j.saturating_sub(1)) == Some(&b'/');
                        break;
                    }
                    _ => {}
                }
                j += 1;
            }
            if !self_closing {
                depth += 1;
                max = max.max(depth);
            }
            i = j + 1;
        }
    }
    max
}

/// SVG via resvg: rendered to fit the screen target (vector art stays sharp), or at its
/// intrinsic size, capped. External references (files, URLs) are never loaded: only
/// `data:` URLs are resolved, so an SVG cannot read other files or hang on a device path.
fn svg(request: &Request<'_>) -> Result<Decoded, DecodeError> {
    use resvg::{tiny_skia, usvg};
    let text = svg_text(request.bytes)?;
    // A decoder panic can leave the nesting counter raised on this worker thread.
    SVG_NESTING.with(|n| n.set(0));
    if xml_depth(&text, SVG_MAX_DEPTH) > SVG_MAX_DEPTH {
        return Err(DecodeError::corrupt(format!(
            "elements are nested more than {SVG_MAX_DEPTH} levels deep"
        )));
    }
    let options = usvg::Options {
        max_depth: u32::try_from(SVG_MAX_DEPTH).unwrap_or(u32::MAX),
        ..usvg::Options::default()
    };
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: svg_data_resolver(),
            resolve_string: Box::new(|_, _, _| None),
        },
        font: svg_fonts(),
    };
    let tree = usvg::Tree::from_data(&text, &options, &resolvers).map_err(DecodeError::corrupt)?;
    let size = tree.size();
    let (iw, ih) = (f64::from(size.width()), f64::from(size.height()));
    let fit = match request.target {
        Some((tw, th)) => (f64::from(tw) / iw).min(f64::from(th) / ih),
        None => 1.0,
    };
    // Never larger than SVG_MAX_SIDE on the long side; never below one pixel.
    let scale = fit.min(SVG_MAX_SIDE / iw.max(ih));
    if !scale.is_finite() || scale <= 0.0 {
        return Err(DecodeError::corrupt("bad SVG size"));
    }
    let (w, h) = (to_px(iw * scale).max(1), to_px(ih * scale).max(1));
    check_size(w, h, request.max_bytes)?;
    let mut pixmap =
        tiny_skia::Pixmap::new(w, h).ok_or_else(|| DecodeError::corrupt("bad SVG size"))?;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::as_conversions,
        reason = "scale is a small positive factor; f32 precision is enough"
    )]
    let transform = tiny_skia::Transform::from_scale(scale as f32, scale as f32);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let pixels = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    let image =
        RgbaImage::new(w, h, pixels).ok_or_else(|| DecodeError::corrupt("SVG render failed"))?;
    Ok(finish(image, Format::Svg, (w, h), None))
}
