//! Dev tool for the scripted Phase 6 test: prints `WxH orientation=N exif=yes|no gps=yes|no`
//! for an image file (decoded size after EXIF orientation). Not shipped.

#![allow(
    clippy::print_stdout,
    reason = "a command-line dev tool prints its result"
)]

fn main() {
    let Some(path) = std::env::args_os().nth(1) else {
        println!("usage: image_info <file>");
        return;
    };
    let Ok(bytes) = std::fs::read(&path) else {
        println!("unreadable");
        return;
    };
    let size = kinora_decode::decode(&kinora_decode::Request::new(&bytes)).map_or_else(
        |e| format!("error: {e}"),
        |d| format!("{}x{}", d.image.width, d.image.height),
    );
    let summary = kinora_decode::read_exif_summary(&bytes);
    let details = kinora_decode::read_exif_details(&bytes);
    let exif = summary.date_taken.is_some() || summary.camera.is_some();
    println!(
        "{size} orientation={:?} exif={} gps={}",
        summary.orientation,
        if exif { "yes" } else { "no" },
        if details.gps.is_some() { "yes" } else { "no" },
    );
}
