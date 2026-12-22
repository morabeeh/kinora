//! Reads the OpenGL renderer name (`GL_RENDERER`) through a `get_proc_address` function,
//! such as the one Slint's rendering notifier provides. Used to spot software rasterisers
//! (Mesa llvmpipe…) so the next start picks the CPU renderer and Lite mode.
#![allow(
    unsafe_code,
    reason = "calls glGetString through a loader-provided function pointer"
)]

use std::ffi::{CStr, c_char, c_void};

const GL_RENDERER: u32 = 0x1F01;
const GL_VERSION: u32 = 0x1F02;

type GlGetString = unsafe extern "system" fn(name: u32) -> *const u8;

/// Returns `(renderer, version)` strings, or `None` if `glGetString` isn't available.
///
/// Must be called on the thread that has the GL context current (inside Slint's
/// rendering notifier).
pub fn renderer_info(
    get_proc_address: &dyn Fn(&CStr) -> *const c_void,
) -> Option<(String, String)> {
    let pointer = get_proc_address(c"glGetString");
    if pointer.is_null() {
        return None;
    }
    // SAFETY: the loader returned a non-null pointer for "glGetString", whose C signature
    // is `const GLubyte* glGetString(GLenum)` with the platform's GL calling convention
    // ("system" = stdcall on 32-bit Windows, C elsewhere). Function and data pointers have
    // the same size on every platform we support.
    let get_string: GlGetString =
        unsafe { std::mem::transmute::<*const c_void, GlGetString>(pointer) };
    let read = |name: u32| -> Option<String> {
        // SAFETY: called with a valid enum while the context is current (documented caller
        // requirement); GL returns either null or a static NUL-terminated string.
        let text = unsafe { get_string(name) };
        if text.is_null() {
            return None;
        }
        // SAFETY: non-null, NUL-terminated, owned by the GL implementation and valid for
        // the lifetime of the context; we copy it out immediately.
        let c = unsafe { CStr::from_ptr(text.cast::<c_char>()) };
        Some(c.to_string_lossy().into_owned())
    };
    Some((read(GL_RENDERER)?, read(GL_VERSION).unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_function_is_none() {
        assert!(renderer_info(&|_| std::ptr::null()).is_none());
    }
}
