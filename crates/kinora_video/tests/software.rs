//! Backend C end to end: libmpv's software renderer produces frames on its own thread.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code: a panic is a test failure"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kinora_video::{
    Event, Player, PlayerOptions, Property, SoftwareOutput, VideoFrame, VideoOutput,
};

/// Plays `name` through backend C into an area of `area` and returns the last of the
/// first five frames.
fn last_frame(name: &str, area: (u32, u32)) -> VideoFrame {
    let video = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test_data/videos")
        .join(name);
    let size = Arc::new(Mutex::new((0_u32, 0_u32)));
    let output: Arc<Mutex<Option<SoftwareOutput>>> = Arc::new(Mutex::new(None));
    let player = {
        let size = Arc::clone(&size);
        let output = Arc::clone(&output);
        Player::new(
            &PlayerOptions {
                output: VideoOutput::RenderApi,
                hardware_decoding: false,
                lite: true,
                volume: 0.0,
                software_scaler: true,
            },
            move |_, event| {
                let mut s = size.lock().unwrap();
                match event {
                    Event::Property(Property::Width(Some(w))) => s.0 = u32::try_from(w).unwrap(),
                    Event::Property(Property::Height(Some(h))) => s.1 = u32::try_from(h).unwrap(),
                    _ => return,
                }
                if let Some(out) = output.lock().unwrap().as_ref() {
                    out.set_video_size(s.0, s.1);
                }
            },
        )
        .unwrap()
    };
    let frames = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&frames);
    let software = SoftwareOutput::start(&player, move |f| sink.lock().unwrap().push(f)).unwrap();
    software.set_area(area.0, area.1);
    *output.lock().unwrap() = Some(software);
    player.load(&video, false).unwrap();

    let deadline = Instant::now() + Duration::from_secs(10);
    while frames.lock().unwrap().len() < 5 {
        assert!(
            Instant::now() < deadline,
            "no frames from the software renderer"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let frame = frames.lock().unwrap().last().cloned().unwrap();
    // Output first, then the player (the app keeps this order too).
    *output.lock().unwrap() = None;
    drop(player);
    frame
}

#[test]
fn software_backend_renders_fitted_colour_frames() {
    // A small area: the 160×90 clip must be fitted into 120×120 → 120×68.
    let frame = last_frame("clip.mp4", (120, 120));
    assert_eq!((frame.width, frame.height), (120, 68));
    assert_eq!(frame.rgba.len(), 120 * 68 * 4);
    // testsrc2 is colourful: many distinct colours, and alpha is always opaque.
    let mut colours: Vec<[u8; 3]> = frame
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, _]| [r, g, b])
        .collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() > 50, "only {} colours", colours.len());
    assert!(frame.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
}

/// QA VID-ROTATE-ABORT: libmpv 0.37's software renderer aborted the process
/// (`mp_image_crop` assertion) on every video rotated by 90° or 270°. Now the frame is
/// rotated by Kinora: portrait, fitted, and the same picture as the unrotated clip.
#[test]
fn software_backend_turns_rotated_videos_itself() {
    // 90×160 displayed, fitted into 120×120 → 68×120.
    let frame = last_frame("clip-rotated-90.mp4", (120, 120));
    assert_eq!((frame.width, frame.height), (68, 120));
    assert_eq!(frame.rgba.len(), 68 * 120 * 4);
    let mut colours: Vec<[u8; 3]> = frame
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, _]| [r, g, b])
        .collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() > 50, "only {} colours", colours.len());
}
