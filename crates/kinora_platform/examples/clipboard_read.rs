//! Dev tool for the scripted Phase 5 test: prints what is on the clipboard
//! (`text: …` and/or `image: W×H`). Not shipped.

#![allow(
    clippy::print_stdout,
    reason = "a command-line dev tool prints its result"
)]

fn main() {
    let Ok(mut board) = arboard::Clipboard::new() else {
        println!("no clipboard");
        return;
    };
    if let Ok(text) = board.get_text() {
        println!("text: {text}");
    }
    if let Ok(image) = board.get_image() {
        println!("image: {}x{}", image.width, image.height);
    }
}
