//! Animated GIF / WebP / APNG frames.
//!
//! Lesson from the Phase 1 spike: `image`'s frame iterators can return the **same error
//! forever** on truncated files. So we stop at the first error, and cap both the number of
//! frames and the total bytes.

use std::io::Cursor;

use image::AnimationDecoder as _;

use crate::{Format, Frame, MAX_ANIMATION_FRAMES, RgbaImage};

/// Browsers treat tiny delays (≤ 10 ms) as 100 ms; so do we, to avoid busy loops.
const MIN_DELAY_MS: u32 = 20;
const TINY_DELAY_DEFAULT_MS: u32 = 100;

/// Decodes all frames, or returns `None` when the file isn't animated (or the first frame
/// fails, in which case the still decoder reports the error).
pub(crate) fn frames(bytes: &[u8], format: Format, max_bytes: u64) -> Option<Vec<Frame>> {
    let cursor = Cursor::new(bytes);
    let iter: image::Frames<'_> = match format {
        Format::Gif => image::codecs::gif::GifDecoder::new(cursor)
            .ok()?
            .into_frames(),
        Format::WebP => {
            let decoder = image::codecs::webp::WebPDecoder::new(cursor).ok()?;
            if !decoder.has_animation() {
                return None;
            }
            decoder.into_frames()
        }
        Format::Png => {
            let decoder = image::codecs::png::PngDecoder::new(cursor).ok()?;
            if !decoder.is_apng().ok()? {
                return None;
            }
            decoder.apng().ok()?.into_frames()
        }
        _ => return None,
    };
    let mut out = Vec::new();
    let mut total: u64 = 0;
    for frame in iter.take(MAX_ANIMATION_FRAMES) {
        let Ok(frame) = frame else { break };
        let (numer, denom) = frame.delay().numer_denom_ms();
        let delay = numer.checked_div(denom).unwrap_or(0);
        let delay_ms = if delay <= 10 {
            TINY_DELAY_DEFAULT_MS
        } else {
            delay.max(MIN_DELAY_MS)
        };
        let buffer = frame.into_buffer();
        let (w, h) = buffer.dimensions();
        total = total.saturating_add(u64::from(w) * u64::from(h) * 4);
        if total > max_bytes {
            tracing::info!(
                frames = out.len(),
                "animation truncated at the memory limit"
            );
            break;
        }
        if let Some(image) = RgbaImage::new(w, h, buffer.into_raw()) {
            out.push(Frame { image, delay_ms });
        }
    }
    (out.len() > 1).then_some(out)
}
