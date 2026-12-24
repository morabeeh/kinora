//! QA tool for the hostile-image corpus (`xtask/scripts/qa-corpus-images.sh`). Not shipped.
//!
//! * `qa_probe probe <file> [--target WxH] [--max-bytes N] [--no-anim]` decodes one file the
//!   way the app does (extension from the name) and prints one tab-separated line:
//!   `ok|err  format  WxH  full=WxH  frames=N  ms=N  quad=TL,TR,BL,BR  centre=R,G,B,A  message`.
//!   `quad` names the colour at the centre of each quadrant (r g b w k = red green blue
//!   white black, `?` = other), used to check orientation.
//! * `qa_probe thumb <file>` does the same for `embedded_thumbnail`.
//! * `qa_probe encode <in.png> <out>` re-encodes with the `image` crate (EXR, QOI, HDR, …:
//!   formats no installed CLI tool writes).
//! * `qa_probe icc <name> <out.icc>` writes a moxcms profile (p3, adobe, bt2020, gray22,
//!   gray10, prophoto).
//! * `qa_probe iccimg <name> <out.png|out.jpg> [R G B]` writes a 32×32 image whose pixels are
//!   the sRGB colour (default 200,100,50) converted into profile `name`, with the profile
//!   embedded, so a correct decoder shows that sRGB colour again.

#![allow(
    clippy::print_stdout,
    reason = "a command-line QA tool prints its result"
)]

use std::error::Error;
use std::time::Instant;

use image::ImageEncoder as _;
use kinora_decode::{Decoded, Request, RgbaImage};
use moxcms::{ColorProfile, Layout, TransformOptions};

type Res<T> = Result<T, Box<dyn Error>>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("probe") => probe(&args, false),
        Some("thumb") => probe(&args, true),
        Some("encode") => encode(&args),
        Some("icc") => icc(&args),
        Some("iccimg") => icc_image(&args),
        _ => Err("usage: qa_probe probe|thumb|encode|icc|iccimg …".into()),
    };
    if let Err(err) = result {
        println!("tool-error\t{err}");
        std::process::exit(2);
    }
}

fn arg(args: &[String], index: usize) -> Res<&str> {
    args.get(index)
        .map(String::as_str)
        .ok_or_else(|| "missing argument".into())
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1).map(String::as_str)
}

fn colour_name(px: [u8; 4]) -> char {
    let [r, g, b, _] = px;
    let hi = |v: u8| v >= 160;
    let lo = |v: u8| v <= 90;
    match (r, g, b) {
        _ if hi(r) && lo(g) && lo(b) => 'r',
        _ if lo(r) && hi(g) && lo(b) => 'g',
        _ if lo(r) && lo(g) && hi(b) => 'b',
        _ if hi(r) && hi(g) && hi(b) => 'w',
        _ if lo(r) && lo(g) && lo(b) => 'k',
        _ => '?',
    }
}

fn pixel(image: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
    let at = (u64::from(y) * u64::from(image.width) + u64::from(x)) * 4;
    usize::try_from(at)
        .ok()
        .and_then(|at| image.pixels.get(at..at + 4))
        .and_then(|p| <[u8; 4]>::try_from(p).ok())
        .unwrap_or_default()
}

fn describe(image: &RgbaImage) -> (String, String) {
    let (width, height) = (image.width, image.height);
    let quad: Vec<String> = [(1, 1), (3, 1), (1, 3), (3, 3)]
        .iter()
        .map(|&(qx, qy)| colour_name(pixel(image, width * qx / 4, height * qy / 4)).to_string())
        .collect();
    let centre = pixel(image, width / 2, height / 2).map(|v| v.to_string());
    (quad.join(","), centre.join(","))
}

fn parse_size(text: &str) -> Res<(u32, u32)> {
    let (w, h) = text.split_once('x').ok_or("size must be WxH")?;
    Ok((w.parse()?, h.parse()?))
}

fn probe(args: &[String], thumb: bool) -> Res<()> {
    let path = std::path::Path::new(arg(args, 1)?);
    let started = Instant::now();
    // The same file access as the app (regular files only, I/O errors mapped).
    let bytes = match kinora_decode::read_file(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            println!(
                "err\t-\t-\t-\t-\tms=0\t-\t-\t{err} | {}",
                err.user_message()
            );
            return Ok(());
        }
    };
    if thumb {
        let image = kinora_decode::embedded_thumbnail(&bytes);
        let ms = started.elapsed().as_millis();
        match image {
            Some(image) => {
                let (quad, centre) = describe(&image);
                println!(
                    "ok\tthumb\t{}x{}\t-\t-\tms={ms}\tquad={quad}\tcentre={centre}\t-",
                    image.width, image.height
                );
            }
            None => println!("none\t-\t-\t-\t-\tms={ms}\t-\t-\tno thumbnail"),
        }
        return Ok(());
    }
    let target = flag(args, "--target").map(parse_size).transpose()?;
    let max_bytes = flag(args, "--max-bytes")
        .map(str::parse::<u64>)
        .transpose()?
        .unwrap_or(kinora_decode::DEFAULT_MAX_BYTES);
    let animation = !args.iter().any(|a| a == "--no-anim");
    let extension = path.extension().and_then(|e| e.to_str()).map(str::to_owned);
    let run = move || {
        kinora_decode::decode(
            &Request::new(&bytes)
                .extension(extension.as_deref())
                .target(target)
                .max_bytes(max_bytes)
                .animation(animation),
        )
    };
    // `--stack N`: decode on a thread with an N-byte stack, like the app's workers
    // (2 MiB by default), instead of the 8 MiB main thread.
    let result = match flag(args, "--stack").map(str::parse::<usize>).transpose()? {
        Some(stack) => std::thread::Builder::new()
            .stack_size(stack)
            .spawn(run)?
            .join()
            .map_err(|_| "decode thread panicked")?,
        None => run(),
    };
    let ms = started.elapsed().as_millis();
    match result {
        Ok(decoded) => print_ok(&decoded, ms),
        Err(err) => println!(
            "err\t-\t-\t-\t-\tms={ms}\t-\t-\t{err} | {}",
            err.user_message()
        ),
    }
    Ok(())
}

fn print_ok(decoded: &Decoded, ms: u128) {
    let (quad, centre) = describe(&decoded.image);
    let frames = decoded.frames.as_ref().map_or(0, Vec::len);
    // Centre of the last frame, to compare animation colours with the still image.
    let last = decoded
        .frames
        .as_ref()
        .and_then(|f| f.last())
        .map_or_else(|| "-".to_owned(), |f| describe(&f.image).1);
    let delays: Vec<String> = decoded
        .frames
        .as_ref()
        .map(|f| f.iter().take(3).map(|f| f.delay_ms.to_string()).collect())
        .unwrap_or_default();
    println!(
        "ok\t{}\t{}x{}\tfull={}x{}\tframes={frames}\tms={ms}\tquad={quad}\tcentre={centre}\tdelays={} alpha={}\tlast={last}",
        decoded.format.name(),
        decoded.image.width,
        decoded.image.height,
        decoded.full_size.0,
        decoded.full_size.1,
        delays.join("/"),
        decoded.has_alpha,
    );
}

/// Lower-case extension of `path` ("exr").
fn ext(path: &str) -> String {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn encode(args: &[String]) -> Res<()> {
    let input = image::open(arg(args, 1)?)?;
    let out = arg(args, 2)?;
    if matches!(ext(out).as_str(), "exr" | "hdr") {
        // Float formats: write linear light (sRGB decoded), like a real render would.
        let mut float = input.to_rgba32f();
        for px in float.pixels_mut() {
            for channel in px.0.iter_mut().take(3) {
                *channel = channel.powf(2.2);
            }
        }
        if ext(out) == "hdr" {
            image::DynamicImage::ImageRgb32F(image::DynamicImage::ImageRgba32F(float).to_rgb32f())
                .save(out)?;
        } else {
            image::DynamicImage::ImageRgba32F(float).save(out)?;
        }
    } else {
        input.save(out)?;
    }
    Ok(())
}

fn profile(name: &str) -> Res<ColorProfile> {
    Ok(match name {
        "p3" => ColorProfile::new_display_p3(),
        "adobe" => ColorProfile::new_adobe_rgb(),
        "bt2020" => ColorProfile::new_bt2020(),
        "prophoto" => ColorProfile::new_pro_photo_rgb(),
        "gray22" => ColorProfile::new_gray_with_gamma(2.2),
        "gray10" => ColorProfile::new_gray_with_gamma(1.0),
        other => return Err(format!("unknown profile {other}").into()),
    })
}

/// moxcms writes profiles whose length is not a multiple of 4; the ICC spec requires
/// padding and libpng drops such profiles, so pad and fix the size field.
fn encode_profile(profile: &ColorProfile) -> Res<Vec<u8>> {
    let mut data = profile.encode()?;
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let size = u32::try_from(data.len())?.to_be_bytes();
    data.get_mut(..4)
        .ok_or("short profile")?
        .copy_from_slice(&size);
    Ok(data)
}

fn icc(args: &[String]) -> Res<()> {
    let data = encode_profile(&profile(arg(args, 1)?)?)?;
    std::fs::write(arg(args, 2)?, data)?;
    Ok(())
}

fn icc_image(args: &[String]) -> Res<()> {
    let name = arg(args, 1)?;
    let out = arg(args, 2)?;
    let [r, g, b] = if args.len() >= 6 {
        [
            arg(args, 3)?.parse()?,
            arg(args, 4)?.parse()?,
            arg(args, 5)?.parse()?,
        ]
    } else {
        [200u8, 100, 50]
    };
    let target = profile(name)?;
    let gray = name.starts_with("gray");
    let srgb = ColorProfile::new_srgb();
    let side = 32u32;
    let count = usize::try_from(side * side)?;
    let source: Vec<u8> = std::iter::repeat_n([r, g, b], count).flatten().collect();
    let out_layout = if gray { Layout::Gray } else { Layout::Rgb };
    let transform = srgb.create_transform_8bit(
        Layout::Rgb,
        &target,
        out_layout,
        TransformOptions::default(),
    )?;
    let channels = if gray { 1 } else { 3 };
    let mut pixels = vec![0u8; count * channels];
    transform.transform(&source, &mut pixels)?;
    let icc = encode_profile(&target)?;
    let colour = if gray {
        image::ExtendedColorType::L8
    } else {
        image::ExtendedColorType::Rgb8
    };
    let mut file = std::io::BufWriter::new(std::fs::File::create(out)?);
    if ext(out) == "jpg" {
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 95);
        encoder.set_icc_profile(icc)?;
        encoder.write_image(&pixels, side, side, colour)?;
    } else {
        let mut encoder = image::codecs::png::PngEncoder::new(&mut file);
        encoder.set_icc_profile(icc)?;
        encoder.write_image(&pixels, side, side, colour)?;
    }
    Ok(())
}
