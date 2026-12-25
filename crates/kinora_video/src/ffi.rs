//! Raw libmpv declarations: the small subset of `client.h`, `render.h` and `render_gl.h`
//! (client API 2.x, ISC-licensed headers) that Kinora uses. Written by hand and checked
//! against the headers of libmpv 0.37 (Ubuntu 24.04 / Mint 22), see `docs/learning/17-ffi.md`.
//!
//! Nothing here is public: `player.rs` and `render.rs` wrap it in safe types.
#![allow(unsafe_code, reason = "declares the libmpv C functions")]

use std::ffi::{c_char, c_int, c_void};

/// Opaque `mpv_handle`.
#[repr(C)]
pub struct MpvHandle {
    _private: [u8; 0],
}

/// Opaque `mpv_render_context`.
#[repr(C)]
pub struct MpvRenderContext {
    _private: [u8; 0],
}

// mpv_format
pub const FORMAT_NONE: c_int = 0;
pub const FORMAT_STRING: c_int = 1;
pub const FORMAT_FLAG: c_int = 3;
pub const FORMAT_INT64: c_int = 4;
pub const FORMAT_DOUBLE: c_int = 5;

// mpv_event_id
pub const EVENT_SHUTDOWN: c_int = 1;
pub const EVENT_LOG_MESSAGE: c_int = 2;
pub const EVENT_START_FILE: c_int = 6;
pub const EVENT_END_FILE: c_int = 7;
pub const EVENT_FILE_LOADED: c_int = 8;
pub const EVENT_VIDEO_RECONFIG: c_int = 17;
pub const EVENT_PLAYBACK_RESTART: c_int = 21;
pub const EVENT_PROPERTY_CHANGE: c_int = 22;

// mpv_end_file_reason
pub const END_FILE_REASON_EOF: c_int = 0;
pub const END_FILE_REASON_QUIT: c_int = 3;
pub const END_FILE_REASON_ERROR: c_int = 4;

// mpv_render_param_type
pub const RENDER_PARAM_INVALID: c_int = 0;
pub const RENDER_PARAM_API_TYPE: c_int = 1;
pub const RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
pub const RENDER_PARAM_OPENGL_FBO: c_int = 3;
pub const RENDER_PARAM_FLIP_Y: c_int = 4;
pub const RENDER_PARAM_SW_SIZE: c_int = 17;
pub const RENDER_PARAM_SW_FORMAT: c_int = 18;
pub const RENDER_PARAM_SW_STRIDE: c_int = 19;
pub const RENDER_PARAM_SW_POINTER: c_int = 20;

// mpv_render_update_flag
pub const RENDER_UPDATE_FRAME: u64 = 1;

/// `MPV_RENDER_API_TYPE_SW` / `MPV_RENDER_API_TYPE_OPENGL`.
pub const RENDER_API_TYPE_SW: &std::ffi::CStr = c"sw";
pub const RENDER_API_TYPE_OPENGL: &std::ffi::CStr = c"opengl";

#[repr(C)]
pub struct MpvEvent {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct MpvEventLogMessage {
    pub prefix: *const c_char,
    pub level: *const c_char,
    pub text: *const c_char,
    pub log_level: c_int,
}

#[repr(C)]
pub struct MpvEventProperty {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct MpvEventStartFile {
    pub playlist_entry_id: i64,
}

#[repr(C)]
pub struct MpvEventEndFile {
    pub reason: c_int,
    pub error: c_int,
    pub playlist_entry_id: i64,
    pub playlist_insert_id: i64,
    pub playlist_insert_num_entries: c_int,
}

#[repr(C)]
pub struct MpvRenderParam {
    pub kind: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct MpvOpenGlInitParams {
    pub get_proc_address: Option<unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void>,
    pub get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
pub struct MpvOpenGlFbo {
    pub fbo: c_int,
    pub w: c_int,
    pub h: c_int,
    pub internal_format: c_int,
}

pub type UpdateCallback = unsafe extern "C" fn(*mut c_void);

// Linked dynamically (LGPL: never statically): `-lmpv` from build.rs.
unsafe extern "C" {
    pub fn mpv_client_api_version() -> std::ffi::c_ulong;
    pub fn mpv_error_string(error: c_int) -> *const c_char;
    pub fn mpv_free(data: *mut c_void);
    pub fn mpv_create() -> *mut MpvHandle;
    pub fn mpv_initialize(ctx: *mut MpvHandle) -> c_int;
    pub fn mpv_terminate_destroy(ctx: *mut MpvHandle);
    pub fn mpv_set_option_string(
        ctx: *mut MpvHandle,
        name: *const c_char,
        data: *const c_char,
    ) -> c_int;
    pub fn mpv_command(ctx: *mut MpvHandle, args: *mut *const c_char) -> c_int;
    pub fn mpv_set_property_string(
        ctx: *mut MpvHandle,
        name: *const c_char,
        data: *const c_char,
    ) -> c_int;
    pub fn mpv_get_property(
        ctx: *mut MpvHandle,
        name: *const c_char,
        format: c_int,
        data: *mut c_void,
    ) -> c_int;
    pub fn mpv_get_property_string(ctx: *mut MpvHandle, name: *const c_char) -> *mut c_char;
    pub fn mpv_observe_property(
        ctx: *mut MpvHandle,
        reply_userdata: u64,
        name: *const c_char,
        format: c_int,
    ) -> c_int;
    pub fn mpv_unobserve_property(ctx: *mut MpvHandle, registered_reply_userdata: u64) -> c_int;
    pub fn mpv_request_log_messages(ctx: *mut MpvHandle, min_level: *const c_char) -> c_int;
    pub fn mpv_wait_event(ctx: *mut MpvHandle, timeout: f64) -> *mut MpvEvent;
    pub fn mpv_wakeup(ctx: *mut MpvHandle);

    pub fn mpv_render_context_create(
        res: *mut *mut MpvRenderContext,
        mpv: *mut MpvHandle,
        params: *mut MpvRenderParam,
    ) -> c_int;
    pub fn mpv_render_context_set_update_callback(
        ctx: *mut MpvRenderContext,
        callback: Option<UpdateCallback>,
        callback_ctx: *mut c_void,
    );
    pub fn mpv_render_context_update(ctx: *mut MpvRenderContext) -> u64;
    pub fn mpv_render_context_render(
        ctx: *mut MpvRenderContext,
        params: *mut MpvRenderParam,
    ) -> c_int;
    pub fn mpv_render_context_report_swap(ctx: *mut MpvRenderContext);
    pub fn mpv_render_context_free(ctx: *mut MpvRenderContext);
}
