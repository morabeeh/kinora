//! Backend B: a native child window inside Kinora's window that mpv draws into with its
//! own video output (`wid`). X11 (Linux) and Win32 (Windows); Wayland has no `wid`.
//!
//! The child covers only the video area, so the UI's controls go *below* the video in
//! this mode (ADR 0002). It ignores input: clicks and keys reach the main window.

use crate::VideoError;

/// The native top-level window to embed into, from `raw-window-handle` in the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParentWindow {
    /// X11 window id.
    X11(u32),
    /// Win32 `HWND` as an integer.
    Win32(isize),
}

/// A rectangle in physical pixels, relative to the parent window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width (0 hides the window).
    pub width: u32,
    /// Height (0 hides the window).
    pub height: u32,
}

/// The child window mpv renders into.
#[derive(Debug)]
pub struct ChildWindow {
    inner: imp::Child,
    shown: bool,
}

impl ChildWindow {
    /// Creates a hidden child of `parent`.
    ///
    /// # Errors
    /// When the platform has no such window system or the window can't be created.
    pub fn create(parent: ParentWindow) -> Result<Self, VideoError> {
        Ok(Self {
            inner: imp::Child::create(parent)?,
            shown: false,
        })
    }

    /// The id for mpv's `wid` option.
    #[must_use]
    pub fn id(&self) -> i64 {
        self.inner.id()
    }

    /// Moves and resizes the window; an empty area hides it.
    pub fn place(&mut self, area: Area) {
        let visible = area.width > 0 && area.height > 0;
        if visible {
            self.inner.place(area);
        }
        if visible != self.shown {
            self.inner.set_visible(visible);
            self.shown = visible;
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{
        ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, EventMask, WindowClass,
    };
    use x11rb::rust_connection::RustConnection;

    use super::{Area, ParentWindow};
    use crate::VideoError;

    fn err(e: impl std::fmt::Display) -> VideoError {
        VideoError::Window(e.to_string())
    }

    /// Our own X connection (pure Rust, no unsafe), separate from winit's.
    pub struct Child {
        conn: RustConnection,
        window: u32,
    }

    impl std::fmt::Debug for Child {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Child")
                .field("window", &self.window)
                .finish_non_exhaustive()
        }
    }

    impl Child {
        pub fn create(parent: ParentWindow) -> Result<Self, VideoError> {
            let ParentWindow::X11(parent) = parent else {
                return Err(VideoError::BackendUnavailable("not an X11 window"));
            };
            let (conn, _screen) = x11rb::connect(None).map_err(err)?;
            let window = conn.generate_id().map_err(err)?;
            // No event mask: X11 passes unselected input events on to the parent, so the
            // main window keeps getting clicks and keys. Black background, no border.
            let aux = CreateWindowAux::new()
                .background_pixel(0)
                .event_mask(EventMask::NO_EVENT);
            conn.create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                window,
                parent,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_OUTPUT,
                x11rb::COPY_FROM_PARENT,
                &aux,
            )
            .map_err(err)?
            .check()
            .map_err(err)?;
            conn.flush().map_err(err)?;
            Ok(Self { conn, window })
        }

        pub fn id(&self) -> i64 {
            i64::from(self.window)
        }

        pub fn place(&self, area: Area) {
            let aux = ConfigureWindowAux::new()
                .x(area.x)
                .y(area.y)
                .width(area.width.max(1))
                .height(area.height.max(1));
            let result = self
                .conn
                .configure_window(self.window, &aux)
                .map(|_| ())
                .and_then(|()| self.conn.flush());
            if let Err(e) = result {
                tracing::warn!(%e, "video window move failed");
            }
        }

        pub fn set_visible(&self, visible: bool) {
            let result = if visible {
                self.conn.map_window(self.window).map(|_| ())
            } else {
                self.conn.unmap_window(self.window).map(|_| ())
            };
            if let Err(e) = result.and_then(|()| self.conn.flush()) {
                tracing::warn!(%e, "video window show/hide failed");
            }
        }
    }

    impl Drop for Child {
        fn drop(&mut self) {
            let _ = self.conn.destroy_window(self.window);
            let _ = self.conn.flush();
        }
    }
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "Win32 window calls; every block has a SAFETY comment"
)]
mod imp {
    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GWL_STYLE, GetWindowLongPtrW, SW_HIDE, SW_SHOWNA,
        SWP_NOACTIVATE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_CHILD,
        WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    };

    use super::{Area, ParentWindow};
    use crate::VideoError;

    #[derive(Debug)]
    pub struct Child(HWND);

    impl Child {
        pub fn create(parent: ParentWindow) -> Result<Self, VideoError> {
            let ParentWindow::Win32(parent) = parent else {
                return Err(VideoError::BackendUnavailable("not a Win32 window"));
            };
            let address =
                usize::try_from(parent).map_err(|_| VideoError::Window("negative HWND".into()))?;
            let parent: HWND = std::ptr::with_exposed_provenance_mut::<c_void>(address);
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let clip_children = isize::try_from(WS_CLIPCHILDREN).unwrap_or(0);
            // SAFETY: `parent` is the live top-level window Slint created on this thread;
            // `class` is a NUL-terminated UTF-16 string that outlives the call; the other
            // pointers are null, which CreateWindowExW allows. A STATIC control without
            // SS_NOTIFY is transparent to hit-testing, so clicks reach the parent.
            let hwnd = unsafe {
                let style = GetWindowLongPtrW(parent, GWL_STYLE);
                SetWindowLongPtrW(parent, GWL_STYLE, style | clip_children);
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    std::ptr::null(),
                    WS_CHILD | WS_CLIPSIBLINGS,
                    0,
                    0,
                    1,
                    1,
                    parent,
                    std::ptr::null_mut(),
                    GetModuleHandleW(std::ptr::null()),
                    std::ptr::null(),
                )
            };
            if hwnd.is_null() {
                return Err(VideoError::Window("CreateWindowExW failed".into()));
            }
            Ok(Self(hwnd))
        }

        pub fn id(&self) -> i64 {
            i64::try_from(self.0.expose_provenance()).unwrap_or(0)
        }

        pub fn place(&self, area: Area) {
            let w = i32::try_from(area.width).unwrap_or(i32::MAX);
            let h = i32::try_from(area.height).unwrap_or(i32::MAX);
            // SAFETY: `self.0` is a child window we created and have not destroyed.
            unsafe {
                SetWindowPos(
                    self.0,
                    std::ptr::null_mut(),
                    area.x,
                    area.y,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }

        pub fn set_visible(&self, visible: bool) {
            // SAFETY: as above.
            unsafe {
                ShowWindow(self.0, if visible { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }

    impl Drop for Child {
        fn drop(&mut self) {
            // SAFETY: we created this window on this thread and destroy it exactly once.
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{Area, ParentWindow};
    use crate::VideoError;

    /// macOS: no `wid` embedding (ADR 0002); backends A or C are used instead.
    #[derive(Debug)]
    pub enum Child {}

    impl Child {
        pub fn create(_parent: ParentWindow) -> Result<Self, VideoError> {
            Err(VideoError::BackendUnavailable(
                "no child-window video on macOS",
            ))
        }
        pub fn id(&self) -> i64 {
            match *self {}
        }
        pub fn place(&self, _area: Area) {
            match *self {}
        }
        pub fn set_visible(&self, _visible: bool) {
            match *self {}
        }
    }
}
