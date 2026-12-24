//! Copy the current image to the clipboard (brief §5.6, Ctrl+C).
//!
//! Uses `arboard`, the crate Slint itself uses for text. On X11 the program that copied
//! must keep answering paste requests, so one clipboard object lives on its own thread
//! for the whole session (C#: a long-lived worker with a `BlockingCollection` inbox);
//! converting a 24 MP photo to the clipboard's PNG/DIB format happens there too, never
//! on the UI thread.

use std::sync::mpsc;

/// An RGBA8 image to copy.
#[derive(Debug, Clone)]
pub struct ClipImage {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// `width * height * 4` bytes, straight (not premultiplied) alpha.
    pub rgba: Vec<u8>,
}

type Done = Box<dyn FnOnce(Result<(), String>) + Send>;

/// The clipboard thread's inbox.
#[derive(Debug, Clone)]
pub struct Clipboard {
    tx: mpsc::Sender<(ClipImage, DoneBox)>,
}

/// `Done` wrapped so `Clipboard` can derive `Debug`.
struct DoneBox(Done);

impl std::fmt::Debug for DoneBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DoneBox")
    }
}

impl Clipboard {
    /// Starts the clipboard thread (it connects to the clipboard on first use).
    ///
    /// # Errors
    /// The thread could not be started.
    pub fn start() -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel::<(ClipImage, DoneBox)>();
        std::thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || {
                let mut board: Option<arboard::Clipboard> = None;
                while let Ok((image, DoneBox(done))) = rx.recv() {
                    if board.is_none() {
                        board = arboard::Clipboard::new()
                            .map_err(|e| tracing::warn!(%e, "no clipboard"))
                            .ok();
                    }
                    let result = match board.as_mut() {
                        Some(b) => b
                            .set_image(arboard::ImageData {
                                width: image.width,
                                height: image.height,
                                bytes: image.rgba.into(),
                            })
                            .map_err(|e| e.to_string()),
                        None => Err("no clipboard on this desktop".to_owned()),
                    };
                    done(result);
                }
            })?;
        Ok(Self { tx })
    }

    /// Copies `image`; `done` runs on the clipboard thread when it is on the clipboard.
    pub fn copy_image(
        &self,
        image: ClipImage,
        done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) {
        if image.rgba.len() != image.width.saturating_mul(image.height).saturating_mul(4) {
            done(Err("bad image buffer".to_owned()));
            return;
        }
        if let Err(mpsc::SendError((_, DoneBox(done)))) =
            self.tx.send((image, DoneBox(Box::new(done))))
        {
            done(Err("the clipboard thread stopped".to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copying_reports_back_even_without_a_display() {
        let clip = Clipboard::start().unwrap();
        let (tx, rx) = mpsc::channel();
        clip.copy_image(
            ClipImage {
                width: 2,
                height: 1,
                rgba: vec![255; 8],
            },
            move |r| {
                let _ = tx.send(r);
            },
        );
        // Headless CI has no clipboard: either outcome is fine, but it must answer.
        let _ = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        let (tx, rx) = mpsc::channel();
        clip.copy_image(
            ClipImage {
                width: 2,
                height: 2,
                rgba: vec![0; 3],
            },
            move |r| {
                let _ = tx.send(r);
            },
        );
        assert!(rx.recv().unwrap().is_err());
    }
}
