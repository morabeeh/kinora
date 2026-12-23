//! Backend A: mpv's OpenGL render API draws into a texture that the UI shows as an
//! ordinary image, so our controls can overlay the video (ADR 0002).
//!
//! Runs only inside Slint's rendering notifier, where the UI's GL context is current.
//! Resizes are debounced (ADR 0002, Phase 1 S2): while the size keeps changing, mpv keeps
//! rendering at the old size and the UI scales the texture.
#![allow(
    unsafe_code,
    reason = "OpenGL calls and mpv's GL render API; every block has a SAFETY comment"
)]

use std::cell::Cell;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use glow::HasContext as _;

use crate::render::RenderContext;
use crate::{Player, VideoError, ffi};

type Loader<'a> = &'a dyn Fn(&CStr) -> *const c_void;

thread_local! {
    /// Points to a `Loader` on the stack of `with_loader` while one mpv render-API call
    /// runs (thin pointer to the fat reference).
    static LOADER: Cell<*const c_void> = const { Cell::new(std::ptr::null()) };
}

/// Makes `loader` available to mpv's `get_proc_address` callback while `f` runs.
///
/// mpv may resolve GL functions not only at creation but later too (e.g. when a hardware
/// decoder interop starts), while Slint's loader is only valid inside one notifier call.
/// So every mpv call on this thread gets the loader of the *current* notifier call.
fn with_loader<R>(loader: Loader<'_>, f: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            LOADER.set(std::ptr::null());
        }
    }
    // The pointer is cleared by `Reset` before `loader` goes out of scope, and is only
    // read (on this thread) while `f` runs.
    LOADER.set(std::ptr::from_ref(&loader).cast::<c_void>());
    let _reset = Reset;
    f()
}

unsafe extern "C" fn get_proc_address(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    let loader = LOADER.get().cast::<Loader<'_>>();
    if loader.is_null() || name.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: a non-null LOADER points to a live `Loader` in `with_loader`'s frame, and
    // we are inside that call on the same thread; mpv passes a NUL-terminated name.
    unsafe { (*loader)(CStr::from_ptr(name)).cast_mut() }
}

/// What the UI should do after [`GlOutput::before_rendering`].
#[derive(Debug, Default)]
pub struct GlUpdate {
    /// A new texture exists: show this image (until the next one).
    pub image: Option<slint::Image>,
    /// A resize is still settling: request another redraw in ~150 ms.
    pub settling: bool,
}

const RESIZE_SETTLE: Duration = Duration::from_millis(150);

/// Backend A state, owned by the rendering notifier.
pub struct GlOutput {
    gl: glow::Context,
    context: RenderContext,
    texture: Option<FboTexture>,
    wanted: (u32, u32),
    wanted_since: Instant,
}

impl std::fmt::Debug for GlOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlOutput").finish_non_exhaustive()
    }
}

fn gl_i32(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(0)
}

impl GlOutput {
    /// Creates mpv's GL render context. Call from `RenderingState::RenderingSetup`.
    /// `request_redraw` is called on an mpv thread when a new frame is ready.
    ///
    /// # Errors
    /// When the UI does not render with OpenGL, or mpv can't use this GL context.
    pub fn new(
        player: &Player,
        graphics_api: &slint::GraphicsAPI<'_>,
        request_redraw: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, VideoError> {
        let slint::GraphicsAPI::NativeOpenGL {
            get_proc_address: loader,
        } = graphics_api
        else {
            return Err(VideoError::BackendUnavailable(
                "the UI renderer is not OpenGL",
            ));
        };
        // SAFETY: Slint calls the notifier with its GL context current; glow resolves all
        // functions now, from that context's loader.
        let gl = unsafe { glow::Context::from_loader_function_cstr(|name| loader(name)) };
        let mut init = ffi::MpvOpenGlInitParams {
            get_proc_address: Some(get_proc_address),
            get_proc_address_ctx: std::ptr::null_mut(),
        };
        let mut params = [
            ffi::MpvRenderParam {
                kind: ffi::RENDER_PARAM_API_TYPE,
                data: ffi::RENDER_API_TYPE_OPENGL
                    .as_ptr()
                    .cast_mut()
                    .cast::<c_void>(),
            },
            ffi::MpvRenderParam {
                kind: ffi::RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: std::ptr::from_mut(&mut init).cast::<c_void>(),
            },
            ffi::MpvRenderParam {
                kind: ffi::RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        let started = Instant::now();
        // SAFETY: list ends with INVALID, `init` outlives the call, GL context is current.
        let context = with_loader(*loader, || unsafe {
            RenderContext::create(player.handle(), &mut params, request_redraw)
        })?;
        tracing::info!(
            ms = started.elapsed().as_millis(),
            "mpv OpenGL render context created"
        );
        Ok(Self {
            gl,
            context,
            texture: None,
            wanted: (0, 0),
            wanted_since: Instant::now(),
        })
    }

    /// Renders a new frame if mpv has one. Call from `RenderingState::BeforeRendering`
    /// with the size the video should have on screen (physical pixels).
    pub fn before_rendering(
        &mut self,
        graphics_api: &slint::GraphicsAPI<'_>,
        size: (u32, u32),
    ) -> GlUpdate {
        let slint::GraphicsAPI::NativeOpenGL {
            get_proc_address: loader,
        } = graphics_api
        else {
            return GlUpdate::default();
        };
        let mut update = GlUpdate::default();
        if size.0 == 0 || size.1 == 0 {
            return update;
        }
        let now = Instant::now();
        if size != self.wanted {
            self.wanted = size;
            self.wanted_since = now;
        }
        let current = self.texture.as_ref().map(|t| (t.width, t.height));
        let settled = now.duration_since(self.wanted_since) >= RESIZE_SETTLE;
        let mut force = false;
        if current != Some(size) && (current.is_none() || settled) {
            // SAFETY: GL context is current (notifier); the old texture is replaced.
            match unsafe { FboTexture::new(&self.gl, size.0, size.1) } {
                Ok(texture) => {
                    update.image = Some(texture.image());
                    if let Some(old) = self.texture.replace(texture) {
                        // SAFETY: context current; the UI switches to the new image in
                        // this same frame, so the old texture is no longer drawn.
                        unsafe { old.delete(&self.gl) };
                    }
                    force = true;
                }
                Err(err) => tracing::warn!(%err, "video texture"),
            }
        } else if current != Some(size) {
            update.settling = true;
        }
        let new_frame = self.context.has_new_frame();
        let Some(texture) = self.texture.as_ref() else {
            return update;
        };
        if !new_frame && !force {
            return update;
        }
        let Ok(fbo) = i32::try_from(texture.fbo.0.get()) else {
            return update;
        };
        let mut target = ffi::MpvOpenGlFbo {
            fbo,
            w: c_int::try_from(texture.width).unwrap_or(1),
            h: c_int::try_from(texture.height).unwrap_or(1),
            internal_format: 0,
        };
        // 0 = mpv writes rows top-down into our FBO (1 is only for the default
        // framebuffer), so the texture's origin is TopLeft (verified on femtovg).
        let mut flip: c_int = 0;
        let mut params = [
            ffi::MpvRenderParam {
                kind: ffi::RENDER_PARAM_OPENGL_FBO,
                data: std::ptr::from_mut(&mut target).cast::<c_void>(),
            },
            ffi::MpvRenderParam {
                kind: ffi::RENDER_PARAM_FLIP_Y,
                data: std::ptr::from_mut(&mut flip).cast::<c_void>(),
            },
            ffi::MpvRenderParam {
                kind: ffi::RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        // SAFETY: GL context current; state Slint relies on is saved and restored around
        // mpv's rendering; params end with INVALID and outlive the call.
        unsafe {
            let saved = SavedGlState::capture(&self.gl);
            SavedGlState::reset_for_mpv(&self.gl);
            let code = with_loader(*loader, || {
                ffi::mpv_render_context_render(self.context.raw(), params.as_mut_ptr())
            });
            saved.restore(&self.gl);
            if code < 0 {
                tracing::warn!(code, "OpenGL video render failed");
            }
        }
        update
    }

    /// Call from `RenderingState::AfterRendering` (better frame pacing in mpv).
    pub fn after_rendering(&self) {
        self.context.report_swap();
    }
}

/// An RGBA texture with a framebuffer object attached, so mpv can render into it.
struct FboTexture {
    gl_texture: glow::Texture,
    fbo: glow::Framebuffer,
    width: u32,
    height: u32,
}

impl FboTexture {
    /// # Safety
    /// The GL context of `gl` must be current.
    unsafe fn new(gl: &glow::Context, width: u32, height: u32) -> Result<Self, VideoError> {
        let w = i32::try_from(width).map_err(|e| VideoError::Render(e.to_string()))?;
        let h = i32::try_from(height).map_err(|e| VideoError::Render(e.to_string()))?;
        // SAFETY: GL context current (caller); objects are created and configured here.
        unsafe {
            let saved = SavedGlState::capture(gl);
            let texture = gl.create_texture().map_err(VideoError::Render)?;
            let fbo = gl.create_framebuffer().map_err(VideoError::Render)?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            for (param, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, param, gl_i32(value));
            }
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                gl_i32(glow::RGBA8),
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            saved.restore(gl);
            if status != glow::FRAMEBUFFER_COMPLETE {
                gl.delete_framebuffer(fbo);
                gl.delete_texture(texture);
                return Err(VideoError::Render(format!(
                    "framebuffer incomplete: {status:#x}"
                )));
            }
            Ok(Self {
                gl_texture: texture,
                fbo,
                width,
                height,
            })
        }
    }

    fn image(&self) -> slint::Image {
        let size = [self.width, self.height].into();
        let id: NonZeroU32 = self.gl_texture.0;
        // SAFETY: the texture is a complete RGBA 2D texture of this size in the UI's GL
        // context, and it stays alive while the image is shown: `GlOutput` keeps it until
        // the next texture replaces it, and the app swaps the image in the same frame.
        unsafe { slint::BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(id, size).build() }
    }
}

impl FboTexture {
    /// # Safety
    /// The GL context must be current and the texture no longer shown.
    unsafe fn delete(self, gl: &glow::Context) {
        // SAFETY: per the caller's contract; the objects were created by us.
        unsafe {
            gl.delete_framebuffer(self.fbo);
            gl.delete_texture(self.gl_texture);
        }
    }
}

impl Drop for GlOutput {
    fn drop(&mut self) {
        if let Some(texture) = self.texture.take() {
            // SAFETY: dropped in the notifier (teardown or backend switch) with the
            // context current; the image is cleared by the app at the same time.
            unsafe { texture.delete(&self.gl) };
        }
    }
}

/// Reads `GL_COLOR_WRITEMASK`.
///
/// # Safety
/// The GL context must be current.
unsafe fn color_mask(gl: &glow::Context) -> [bool; 4] {
    let mut mask = [1; 4];
    // SAFETY: a state query on the current context into a 4-element buffer.
    unsafe { gl.get_parameter_i32_slice(glow::COLOR_WRITEMASK, &mut mask) };
    mask.map(|m| m != 0)
}

/// The GL state Slint's renderer relies on, saved before mpv renders and restored after.
struct SavedGlState {
    viewport: [i32; 4],
    draw_fbo: i32,
    read_fbo: i32,
    program: i32,
    texture_2d: i32,
    active_texture: i32,
    array_buffer: i32,
    vertex_array: i32,
    /// On/off state of each capability in [`CAPABILITIES`], in that order.
    enabled: [bool; 5],
    color_mask: [bool; 4],
    /// Pixel-store state (`UNPACK_*`, `PACK_*`) and the unpack buffer: the UI renderer
    /// changes these when it uploads images, and mpv's own texture uploads would read
    /// them (hardening, Phase 4).
    pixel_store: [i32; 8],
    unpack_buffer: i32,
}

/// Capabilities saved and restored around mpv's rendering.
const CAPABILITIES: [u32; 5] = [
    glow::BLEND,
    glow::SCISSOR_TEST,
    glow::STENCIL_TEST,
    glow::DEPTH_TEST,
    glow::CULL_FACE,
];

/// The pixel-store parameters saved and reset around mpv's rendering, with mpv's defaults.
const PIXEL_STORE: [(u32, i32); 8] = [
    (glow::UNPACK_ALIGNMENT, 4),
    (glow::UNPACK_ROW_LENGTH, 0),
    (glow::UNPACK_SKIP_PIXELS, 0),
    (glow::UNPACK_SKIP_ROWS, 0),
    (glow::PACK_ALIGNMENT, 4),
    (glow::PACK_ROW_LENGTH, 0),
    (glow::PACK_SKIP_PIXELS, 0),
    (glow::PACK_SKIP_ROWS, 0),
];

impl SavedGlState {
    /// # Safety
    /// The GL context must be current.
    unsafe fn capture(gl: &glow::Context) -> Self {
        // SAFETY: plain state queries on the current context.
        unsafe {
            let mut viewport = [0; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
            Self {
                viewport,
                draw_fbo: gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING),
                read_fbo: gl.get_parameter_i32(glow::READ_FRAMEBUFFER_BINDING),
                program: gl.get_parameter_i32(glow::CURRENT_PROGRAM),
                texture_2d: gl.get_parameter_i32(glow::TEXTURE_BINDING_2D),
                active_texture: gl.get_parameter_i32(glow::ACTIVE_TEXTURE),
                array_buffer: gl.get_parameter_i32(glow::ARRAY_BUFFER_BINDING),
                vertex_array: gl.get_parameter_i32(glow::VERTEX_ARRAY_BINDING),
                enabled: CAPABILITIES.map(|cap| gl.is_enabled(cap)),
                color_mask: color_mask(gl),
                pixel_store: PIXEL_STORE.map(|(name, _)| gl.get_parameter_i32(name)),
                unpack_buffer: gl.get_parameter_i32(glow::PIXEL_UNPACK_BUFFER_BINDING),
            }
        }
    }

    /// Puts the context into the plain state mpv expects: the UI renderer (`FemtoVG`) may
    /// leave stencil testing or a colour mask on from drawing paths and clips, which mpv's
    /// renderer does not reset itself (hardening, Phase 4).
    ///
    /// # Safety
    /// The GL context must be current.
    unsafe fn reset_for_mpv(gl: &glow::Context) {
        // SAFETY: plain state changes on the current context; `restore` undoes them.
        unsafe {
            gl.disable(glow::STENCIL_TEST);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::SCISSOR_TEST);
            gl.color_mask(true, true, true, true);
            for (name, value) in PIXEL_STORE {
                gl.pixel_store_i32(name, value);
            }
            gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None);
        }
    }

    /// # Safety
    /// The GL context must be current, and the saved object names must still be alive.
    unsafe fn restore(&self, gl: &glow::Context) {
        let name = |id: i32| u32::try_from(id).ok().and_then(NonZeroU32::new);
        let [x, y, w, h] = self.viewport;
        // SAFETY: restores bindings captured from this same context moments earlier.
        unsafe {
            gl.viewport(x, y, w, h);
            gl.bind_framebuffer(
                glow::DRAW_FRAMEBUFFER,
                name(self.draw_fbo).map(glow::NativeFramebuffer),
            );
            gl.bind_framebuffer(
                glow::READ_FRAMEBUFFER,
                name(self.read_fbo).map(glow::NativeFramebuffer),
            );
            gl.use_program(name(self.program).map(glow::NativeProgram));
            gl.active_texture(u32::try_from(self.active_texture).unwrap_or(glow::TEXTURE0));
            gl.bind_texture(
                glow::TEXTURE_2D,
                name(self.texture_2d).map(glow::NativeTexture),
            );
            gl.bind_buffer(
                glow::ARRAY_BUFFER,
                name(self.array_buffer).map(glow::NativeBuffer),
            );
            gl.bind_vertex_array(name(self.vertex_array).map(glow::NativeVertexArray));
            let [red, green, blue, alpha] = self.color_mask;
            gl.color_mask(red, green, blue, alpha);
            for ((name, _), value) in PIXEL_STORE.iter().zip(self.pixel_store) {
                gl.pixel_store_i32(*name, value);
            }
            gl.bind_buffer(
                glow::PIXEL_UNPACK_BUFFER,
                name(self.unpack_buffer).map(glow::NativeBuffer),
            );
            for (cap, on) in CAPABILITIES.into_iter().zip(self.enabled) {
                if on {
                    gl.enable(cap);
                } else {
                    gl.disable(cap);
                }
            }
        }
    }
}
