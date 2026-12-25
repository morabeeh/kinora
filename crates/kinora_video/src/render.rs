//! mpv's render API (`render.h`): the shared context wrapper, and backend C, the
//! software renderer that draws frames into a CPU buffer on its own thread.
#![allow(
    unsafe_code,
    reason = "wraps mpv_render_context_*; every block has a SAFETY comment"
)]

use std::ffi::{c_int, c_void};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use crate::VideoError;
use crate::ffi;
use crate::player::{Handle, Player};

type Callback = Box<dyn Fn() + Send + Sync>;

/// An `mpv_render_context` plus the update callback it calls.
/// Not `Send`: it must be used on the thread that created it.
pub(crate) struct RenderContext {
    ctx: NonNull<ffi::MpvRenderContext>,
    /// Boxed twice so mpv gets a thin pointer. Freed after `mpv_render_context_free`.
    callback: *mut Callback,
    /// Keeps libmpv alive until this context is freed (`render.h`: free it first).
    _handle: Arc<Handle>,
}

unsafe extern "C" fn on_update(ctx: *mut c_void) {
    // SAFETY: `ctx` is the `*mut Callback` registered below; it lives until after
    // `mpv_render_context_free`, which guarantees no further calls.
    let callback = unsafe { &*ctx.cast::<Callback>() };
    callback();
}

impl RenderContext {
    /// # Safety
    /// `params` must be a valid render parameter list ending in `RENDER_PARAM_INVALID`
    /// whose pointers stay valid for the call. For OpenGL, the GL context must be current.
    pub(crate) unsafe fn create(
        handle: Arc<Handle>,
        params: &mut [ffi::MpvRenderParam],
        on_update_ready: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, VideoError> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: per the caller's contract; `raw` receives the new context.
        let code = unsafe {
            ffi::mpv_render_context_create(&raw mut raw, handle.raw(), params.as_mut_ptr())
        };
        let ctx = NonNull::new(raw).filter(|_| code >= 0).ok_or_else(|| {
            VideoError::Render(format!("mpv_render_context_create failed ({code})"))
        })?;
        let callback: *mut Callback = Box::into_raw(Box::new(Box::new(on_update_ready)));
        // SAFETY: valid context; the callback pointer stays valid until Drop.
        unsafe {
            ffi::mpv_render_context_set_update_callback(
                ctx.as_ptr(),
                Some(on_update),
                callback.cast::<c_void>(),
            );
        }
        Ok(Self {
            ctx,
            callback,
            _handle: handle,
        })
    }

    pub(crate) fn raw(&self) -> *mut ffi::MpvRenderContext {
        self.ctx.as_ptr()
    }

    /// True when mpv has a new frame to render (clears mpv's pending-update state).
    pub(crate) fn has_new_frame(&self) -> bool {
        // SAFETY: valid context, called on its render thread.
        unsafe { ffi::mpv_render_context_update(self.raw()) & ffi::RENDER_UPDATE_FRAME != 0 }
    }

    /// Tells mpv a frame was presented (better frame pacing in backend A).
    pub(crate) fn report_swap(&self) {
        // SAFETY: valid context.
        unsafe { ffi::mpv_render_context_report_swap(self.raw()) };
    }
}

impl Drop for RenderContext {
    fn drop(&mut self) {
        // SAFETY: valid context, freed once; after this mpv makes no more callbacks.
        unsafe { ffi::mpv_render_context_free(self.raw()) };
        // SAFETY: created by Box::into_raw in `create`, no longer referenced by mpv.
        drop(unsafe { Box::from_raw(self.callback) });
    }
}

/// A finished frame from backend C: tightly packed RGBA, alpha = 255.
#[derive(Debug, Clone)]
pub struct VideoFrame {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

/// Largest picture backend C renders (brief §7.6: "cap at 854×480").
pub const SOFTWARE_MAX: (u32, u32) = (854, 480);

/// Size of the picture for a video of `video` pixels shown in an area of `area` pixels,
/// capped at `cap`: keeps the aspect ratio and never enlarges past the video size.
#[must_use]
pub fn fit_within(video: (u32, u32), area: (u32, u32), cap: (u32, u32)) -> (u32, u32) {
    let (vw, vh) = (f64::from(video.0.max(1)), f64::from(video.1.max(1)));
    let box_w = f64::from(area.0.min(cap.0).max(1));
    let box_h = f64::from(area.1.min(cap.1).max(1));
    let scale = (box_w / vw).min(box_h / vh).min(1.0);
    let round = |v: f64| {
        // In range: at most `cap`, at least 1.
        kinora_core::geometry::to_px(v).max(1)
    };
    (round(vw * scale), round(vh * scale))
}

#[derive(Default)]
struct SoftwareState {
    area: (u32, u32),
    video: (u32, u32),
    pending: bool,
    stop: bool,
}

struct Shared {
    state: Mutex<SoftwareState>,
    wake: Condvar,
}

impl Shared {
    fn poke(&self, change: impl FnOnce(&mut SoftwareState)) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut state);
        state.pending = true;
        self.wake.notify_one();
    }
}

/// Backend C: renders with mpv's software renderer on its own thread (never the UI
/// thread) and hands finished frames to `on_frame`.
pub struct SoftwareOutput {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl std::fmt::Debug for SoftwareOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoftwareOutput").finish_non_exhaustive()
    }
}

impl SoftwareOutput {
    /// Starts the render thread for `player` (created with `VideoOutput::RenderApi`).
    ///
    /// # Errors
    /// When the render thread or mpv's software render context can't be created.
    pub fn start(
        player: &Player,
        on_frame: impl Fn(VideoFrame) + Send + 'static,
    ) -> Result<Self, VideoError> {
        let shared = Arc::new(Shared {
            state: Mutex::new(SoftwareState::default()),
            wake: Condvar::new(),
        });
        let handle = player.handle();
        let rotation = player.rotation();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let thread = {
            let shared = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("mpv-render-sw".into())
                .spawn(move || {
                    let mut params = [
                        ffi::MpvRenderParam {
                            kind: ffi::RENDER_PARAM_API_TYPE,
                            // `API_TYPE` takes the C string itself as `data`.
                            data: ffi::RENDER_API_TYPE_SW.as_ptr().cast_mut().cast::<c_void>(),
                        },
                        ffi::MpvRenderParam {
                            kind: ffi::RENDER_PARAM_INVALID,
                            data: std::ptr::null_mut(),
                        },
                    ];
                    let wake = Arc::clone(&shared);
                    // SAFETY: parameter list ends with INVALID; `api` is a static C string.
                    let created = unsafe {
                        RenderContext::create(handle, &mut params, move || wake.poke(|_| ()))
                    };
                    match created {
                        Ok(context) => {
                            let _ = ready_tx.send(Ok(()));
                            software_loop(&context, &shared, &rotation, &on_frame);
                        }
                        Err(err) => {
                            let _ = ready_tx.send(Err(err));
                        }
                    }
                })
                .map_err(|e| VideoError::Render(e.to_string()))?
        };
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                shared,
                thread: Some(thread),
            }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(err)
            }
            Err(_) => Err(VideoError::Render("software render thread ended".into())),
        }
    }

    /// The video's display size, after rotation (from [`crate::Property::Width`] /
    /// `Height`). The render thread may not ask mpv itself: `render.h` forbids normal
    /// libmpv calls there.
    pub fn set_video_size(&self, width: u32, height: u32) {
        self.shared.poke(|s| s.video = (width, height));
    }

    /// The on-screen video area in physical pixels; frames are fitted inside it (capped).
    pub fn set_area(&self, width: u32, height: u32) {
        self.shared.poke(|s| s.area = (width, height));
    }
}

impl Drop for SoftwareOutput {
    fn drop(&mut self) {
        self.shared.poke(|s| s.stop = true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn software_loop(
    context: &RenderContext,
    shared: &Shared,
    rotation: &AtomicU32,
    on_frame: &dyn Fn(VideoFrame),
) {
    let mut last = ((0, 0), 0);
    let mut buffer: Vec<u32> = Vec::new();
    loop {
        let (area, video) = {
            let mut state = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
            while !state.pending && !state.stop {
                state = shared
                    .wake
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
            if state.stop {
                return;
            }
            state.pending = false;
            (state.area, state.video)
        };
        let new_frame = context.has_new_frame();
        if video.0 == 0 || video.1 == 0 || area.0 == 0 || area.1 == 0 {
            continue;
        }
        // mpv renders unrotated (`video-rotate=no`, see `startup_options`); the copy into
        // the frame turns it.
        let degrees = rotation.load(Ordering::SeqCst);
        let shown = fit_within(video, area, SOFTWARE_MAX);
        if !new_frame && (shown, degrees) == last {
            continue;
        }
        last = (shown, degrees);
        let rendered = if degrees % 180 == 90 {
            (shown.1, shown.0)
        } else {
            shown
        };
        if let Some(frame) = render_software(context, rendered, degrees, &mut buffer) {
            on_frame(frame);
        }
    }
}

fn render_software(
    context: &RenderContext,
    (width, height): (u32, u32),
    degrees: u32,
    buffer: &mut Vec<u32>,
) -> Option<VideoFrame> {
    // Stride: 4 bytes per pixel, rounded up to 64 bytes as `render.h` recommends.
    let cols = usize::try_from(width).ok()?;
    let rows = usize::try_from(height).ok()?;
    let stride_bytes = (cols * 4).div_ceil(64) * 64;
    let words = stride_bytes / 4 * rows;
    buffer.resize(words, 0);
    let mut size = [c_int::try_from(width).ok()?, c_int::try_from(height).ok()?];
    let mut stride = stride_bytes;
    let format = c"rgb0".as_ptr().cast_mut();
    let mut params = [
        ffi::MpvRenderParam {
            kind: ffi::RENDER_PARAM_SW_SIZE,
            data: size.as_mut_ptr().cast::<c_void>(),
        },
        ffi::MpvRenderParam {
            kind: ffi::RENDER_PARAM_SW_FORMAT,
            data: format.cast::<c_void>(),
        },
        ffi::MpvRenderParam {
            kind: ffi::RENDER_PARAM_SW_STRIDE,
            data: std::ptr::from_mut(&mut stride).cast::<c_void>(),
        },
        ffi::MpvRenderParam {
            kind: ffi::RENDER_PARAM_SW_POINTER,
            data: buffer.as_mut_ptr().cast::<c_void>(),
        },
        ffi::MpvRenderParam {
            kind: ffi::RENDER_PARAM_INVALID,
            data: std::ptr::null_mut(),
        },
    ];
    // SAFETY: valid context on its own thread; size/format/stride/pointer describe
    // `buffer`, which holds stride*h bytes and is 4-byte aligned (Vec<u32>).
    let code = unsafe { ffi::mpv_render_context_render(context.raw(), params.as_mut_ptr()) };
    if code < 0 {
        tracing::warn!(code, "software video render failed");
        return None;
    }
    Some(to_rgba(buffer, stride_bytes / 4, (width, height), degrees))
}

/// Copies mpv's `rgb0` picture of `size` (rows `stride` words apart) into a packed RGBA
/// frame, rotated clockwise by `degrees` (0, 90, 180 or 270).
fn to_rgba(buffer: &[u32], stride: usize, size: (u32, u32), degrees: u32) -> VideoFrame {
    // "rgb0": red at the lowest address, 4th byte undefined.
    let rgba_of = |pixel: u32| {
        let [red, green, blue, _] = pixel.to_ne_bytes();
        [red, green, blue, 255]
    };
    let (cols, rows) = (
        usize::try_from(size.0).unwrap_or(0),
        usize::try_from(size.1).unwrap_or(0),
    );
    let mut rgba = Vec::with_capacity(cols * rows * 4);
    if degrees == 0 {
        for line in buffer.chunks_exact(stride.max(1)).take(rows) {
            for pixel in line.iter().take(cols) {
                rgba.extend_from_slice(&rgba_of(*pixel));
            }
        }
        return VideoFrame {
            width: size.0,
            height: size.1,
            rgba,
        };
    }
    let quarter = degrees % 180 == 90;
    let (out_w, out_h) = if quarter { (rows, cols) } else { (cols, rows) };
    for y in 0..out_h {
        for x in 0..out_w {
            // The source pixel that lands at (x, y) after turning clockwise.
            let (col, row) = match degrees {
                90 => (y, rows - 1 - x),
                180 => (cols - 1 - x, rows - 1 - y),
                _ => (cols - 1 - y, x), // 270
            };
            let pixel = buffer.get(row * stride + col).copied().unwrap_or(0);
            rgba.extend_from_slice(&rgba_of(pixel));
        }
    }
    let (width, height) = if quarter { (size.1, size.0) } else { size };
    VideoFrame {
        width,
        height,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_inside_area_and_cap_without_enlarging() {
        assert_eq!(
            fit_within((1920, 1080), (1366, 700), SOFTWARE_MAX),
            (853, 480)
        );
        assert_eq!(
            fit_within((1920, 1080), (640, 640), SOFTWARE_MAX),
            (640, 360)
        );
        assert_eq!(
            fit_within((320, 240), (1366, 700), SOFTWARE_MAX),
            (320, 240)
        );
        assert_eq!(
            fit_within((1080, 1920), (1366, 700), SOFTWARE_MAX),
            (270, 480)
        );
        assert_eq!(fit_within((0, 0), (10, 10), SOFTWARE_MAX), (1, 1));
    }

    /// A 3×2 picture with stride 4: pixel value = 10 * row + col (+1, so 0 means "outside").
    fn picture() -> Vec<u32> {
        let mut buffer = vec![0xEE; 8];
        for row in 0..2 {
            for col in 0..3 {
                buffer[row * 4 + col] = u32::try_from(10 * row + col + 1).unwrap();
            }
        }
        buffer
    }

    /// The red channel of each pixel, row by row (our test values fit in it on
    /// little-endian; on big-endian the test reads the same byte order mpv writes).
    fn reds(frame: &VideoFrame) -> Vec<u32> {
        frame
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[r, g, b, _]| u32::from_ne_bytes([r, g, b, 0]))
            .collect()
    }

    #[test]
    fn frames_are_turned_clockwise_while_copied() {
        let buffer = picture();
        let frame = to_rgba(&buffer, 4, (3, 2), 0);
        assert_eq!((frame.width, frame.height), (3, 2));
        assert_eq!(reds(&frame), [1, 2, 3, 11, 12, 13]);
        assert!(frame.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        // 90° clockwise: the bottom-left pixel goes to the top-left.
        let frame = to_rgba(&buffer, 4, (3, 2), 90);
        assert_eq!((frame.width, frame.height), (2, 3));
        assert_eq!(reds(&frame), [11, 1, 12, 2, 13, 3]);
        let frame = to_rgba(&buffer, 4, (3, 2), 180);
        assert_eq!((frame.width, frame.height), (3, 2));
        assert_eq!(reds(&frame), [13, 12, 11, 3, 2, 1]);
        // 270°: the top-right pixel goes to the top-left.
        let frame = to_rgba(&buffer, 4, (3, 2), 270);
        assert_eq!((frame.width, frame.height), (2, 3));
        assert_eq!(reds(&frame), [3, 13, 2, 12, 1, 11]);
    }
}
