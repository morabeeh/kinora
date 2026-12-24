//! Per-format decoders. Each returns an oriented, sRGB [`RgbaImage`].

use std::io::Cursor;

use kinora_core::geometry::to_px;

use crate::{DecodeError, Decoded, Format, Request, RgbaImage, animation, check_size, color};

pub(crate) fn decode(format: Format, request: &Request<'_>) -> Result<Decoded, DecodeError> {
    match format {
        Format::Jpeg => jpeg(request),
        Format::Heif => heif(request),
        Format::Avif => avif(request),
        Format::Jxl => jxl(request),
        Format::Svg => svg(request),
        other => with_image_crate(other, request),
    }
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
    let mut decoder = reader.into_decoder()?;
    let (w, h) = image::ImageDecoder::dimensions(&decoder);
    check_size(w, h, request.max_bytes)?;
    // Reading a WebP metadata chunk that lies about its size would allocate the lie.
    let metadata_ok = format != Format::WebP || crate::webp_metadata_in_bounds(request.bytes);
    let orientation = metadata_ok
        .then(|| image::ImageDecoder::orientation(&mut decoder).ok())
        .flatten()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let icc = metadata_ok
        .then(|| {
            image::ImageDecoder::icc_profile(&mut decoder)
                .ok()
                .flatten()
        })
        .flatten();
    let mut dynamic = image::DynamicImage::from_decoder(decoder)?;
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
    let frames = if request.animation && matches!(format, Format::Gif | Format::WebP | Format::Png)
    {
        animation::frames(request.bytes, format, request.max_bytes)
    } else {
        None
    };
    let size = (rgba.width, rgba.height);
    Ok(finish(rgba, format, size, frames))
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
    decoder.read_info().map_err(DecodeError::corrupt)?;
    let info = decoder
        .info()
        .ok_or_else(|| DecodeError::corrupt("no JPEG header"))?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    // The same EXIF reader as the full-size path (`image`, via zune-jpeg), so a file never
    // shows a different orientation when zoomed (fuzzing found files where kamadak-exif
    // and `image` disagree: IFD loops, repeated EXIF segments).
    let orientation = image::codecs::jpeg::JpegDecoder::new(Cursor::new(request.bytes))
        .ok()
        .and_then(|mut d| image::ImageDecoder::orientation(&mut d).ok())
        .map_or(crate::Orientation::Normal, |o| {
            crate::Orientation::from_exif(u32::from(o.to_exif()))
        });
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
    // Target in stored (unrotated) orientation.
    let target = match request.target {
        Some((tw, th)) => Some(if swapped { (th, tw) } else { (tw, th) }),
        None if too_big => Some(largest_fitting(w, h, request.max_bytes)),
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
        .map_err(DecodeError::corrupt)?;
    let raw = decoder.decode().map_err(DecodeError::corrupt)?;
    let (sw, sh) = (u32::from(sw), u32::from(sh));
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

/// Largest size with the same aspect ratio that fits in `max_bytes` of RGBA.
fn largest_fitting(w: u32, h: u32, max_bytes: u64) -> (u32, u32) {
    let pixels = u64::from(w) * u64::from(h);
    let allowed = (max_bytes / 4).max(1);
    #[allow(
        clippy::cast_precision_loss,
        clippy::as_conversions,
        reason = "ratio of two u64; precision loss is irrelevant here"
    )]
    let factor = ((allowed as f64) / (pixels.max(1) as f64)).sqrt().min(1.0);
    (
        to_px(f64::from(w) * factor).max(1),
        to_px(f64::from(h) * factor).max(1),
    )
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
    color::to_srgb(&mut image, icc.as_deref());
    Ok(finish(image, Format::Heif, (w, h), None))
}

#[cfg(not(feature = "heif"))]
fn heif(_request: &Request<'_>) -> Result<Decoded, DecodeError> {
    Err(DecodeError::NotCompiled("HEIC/HEIF"))
}

/// AVIF via avif-decode → rav1d (memory-safe Rust AV1 decoder).
fn avif(request: &Request<'_>) -> Result<Decoded, DecodeError> {
    use avif_decode::Image;
    let image = avif_decode::Decoder::from_avif(request.bytes)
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
    check_size(w, h, request.max_bytes)?;
    let image =
        RgbaImage::new(w, h, pixels).ok_or_else(|| DecodeError::corrupt("short AVIF data"))?;
    Ok(finish(image, Format::Avif, (w, h), None))
}

/// JPEG XL via jxl-oxide, rendered to sRGB. jxl-oxide applies the orientation itself.
fn jxl(request: &Request<'_>) -> Result<Decoded, DecodeError> {
    use jxl_oxide::{EnumColourEncoding, JxlImage, RenderingIntent};
    let mut image = JxlImage::builder()
        .read(Cursor::new(request.bytes))
        .map_err(DecodeError::corrupt)?;
    check_size(image.width(), image.height(), request.max_bytes)?;
    image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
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
    let image =
        RgbaImage::new(w, h, pixels).ok_or_else(|| DecodeError::corrupt("short JPEG XL data"))?;
    Ok(finish(image, Format::Jxl, (w, h), None))
}

/// Largest side we render an SVG at (keeps memory bounded for absurd viewBox sizes).
const SVG_MAX_SIDE: f64 = 8192.0;

fn svg_fonts() -> &'static resvg::usvg::FontdbResolver {
    static FONTS: std::sync::OnceLock<resvg::usvg::FontdbResolver> = std::sync::OnceLock::new();
    // System fonts load lazily, on the first SVG that actually contains text.
    FONTS.get_or_init(resvg::usvg::FontdbResolver::system)
}

/// SVG via resvg: rendered to fit the screen target (vector art stays sharp), or at its
/// intrinsic size, capped.
fn svg(request: &Request<'_>) -> Result<Decoded, DecodeError> {
    use resvg::{tiny_skia, usvg};
    let options = usvg::Options::default();
    let resolvers = usvg::Resolvers {
        font: svg_fonts(),
        ..usvg::Resolvers::default()
    };
    let tree =
        usvg::Tree::from_data(request.bytes, &options, &resolvers).map_err(DecodeError::corrupt)?;
    let size = tree.size();
    let (iw, ih) = (f64::from(size.width()), f64::from(size.height()));
    let mut scale = match request.target {
        Some((tw, th)) => (f64::from(tw) / iw).min(f64::from(th) / ih),
        None => 1.0,
    };
    scale = scale.min(SVG_MAX_SIDE / iw.max(ih)).max(1e-3);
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
