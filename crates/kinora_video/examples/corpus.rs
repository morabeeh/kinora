//! QA harness (docs/qa/review-video.md): plays every file of a folder through the real
//! libmpv with backend C's software renderer (no window needed) and prints one line per
//! file: what happened, how long it took, frames rendered, RSS. Detects hangs (timeout),
//! and with `--rounds N` opens the whole folder N times on one player to show leaks.
//!
//! `cargo run --release -p kinora_video --example corpus -- <dir> [--rounds N] [--new-player]`
#![allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a developer tool that reports on stdout; a panic is a harness failure"
)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use kinora_video::{
    EndReason, Event, Player, PlayerOptions, Property, SoftwareOutput, VideoFrame, VideoOutput,
};

fn rss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(0)
}

fn threads() -> usize {
    std::fs::read_dir("/proc/self/task").map_or(0, Iterator::count)
}

struct Rig {
    player: Player,
    output: SoftwareOutput,
    rx: Receiver<Event>,
    frames: Arc<AtomicU64>,
    last: Arc<std::sync::Mutex<Option<VideoFrame>>>,
}

fn rig() -> Rig {
    let (tx, rx) = channel();
    let options = PlayerOptions {
        output: VideoOutput::RenderApi,
        hardware_decoding: false,
        lite: false,
        volume: 0.0,
        software_scaler: true,
    };
    let player = Player::new(&options, move |_, e| {
        let _ = tx.send(e);
    })
    .expect("libmpv starts");
    let _ = player.set("ao", "null");
    let frames = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&frames);
    let last = Arc::new(std::sync::Mutex::new(None));
    let keep = Arc::clone(&last);
    let output = SoftwareOutput::start(&player, move |frame| {
        counter.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut slot) = keep.lock() {
            *slot = Some(frame);
        }
    })
    .expect("software output");
    output.set_area(854, 480);
    Rig {
        player,
        output,
        rx,
        frames,
        last,
    }
}

fn play(rig: &Rig, path: &std::path::Path, timeout: Duration) -> String {
    let start = Instant::now();
    let before = rig.frames.load(Ordering::SeqCst);
    if let Err(e) = rig.player.load(path, false) {
        return format!("load-error {e}");
    }
    let mut outcome = String::from("TIMEOUT");
    let mut size = None;
    let mut duration = None;
    let mut paused = None;
    while let Some(left) = timeout.checked_sub(start.elapsed()) {
        let Ok(event) = rig.rx.recv_timeout(left) else {
            break;
        };
        if std::env::var_os("CORPUS_TRACE").is_some() {
            println!("  {:>5} ms {event:?}", start.elapsed().as_millis());
        }
        match event {
            Event::Property(Property::Width(Some(w))) => {
                size = Some((w, size.map_or(0, |s: (i64, i64)| s.1)));
            }
            Event::Property(Property::Height(Some(h))) => {
                let w = size.map_or(0, |s| s.0);
                size = Some((w, h));
                if let (Ok(w), Ok(h)) = (u32::try_from(w), u32::try_from(h)) {
                    rig.output.set_video_size(w, h);
                }
            }
            Event::Property(Property::Duration(d)) => duration = d,
            Event::Property(Property::Pause(p)) => paused = Some(p),
            Event::Property(Property::EofReached(true)) => {
                outcome = "eof".into();
                break;
            }
            Event::EndFile(EndReason::Error(m)) => {
                outcome = format!("error({m})");
                break;
            }
            Event::EndFile(EndReason::Eof) => {
                outcome = "end".into();
                break;
            }
            _ => {}
        }
    }
    format!(
        "{outcome} in {} ms, frames {}, size {size:?}, duration {duration:?}, paused {paused:?}/{:?}",
        start.elapsed().as_millis(),
        rig.frames.load(Ordering::SeqCst) - before,
        rig.player.get_string("pause")
    )
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("folder"));
    let mut rounds = 1;
    let mut new_player = false;
    let mut speed = String::from("8");
    let mut extra: Vec<(String, String)> = Vec::new();
    let mut only: Option<String> = None;
    let mut dump: Option<PathBuf> = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--rounds" => rounds = args.next().and_then(|v| v.parse().ok()).unwrap_or(1),
            "--new-player" => new_player = true,
            "--speed" => speed = args.next().unwrap_or(speed),
            // `--opt name=value`: set an mpv property on each new player (experiments).
            "--opt" => {
                if let Some((k, v)) = args.next().as_deref().and_then(|o| o.split_once('=')) {
                    extra.push((k.to_owned(), v.to_owned()));
                }
            }
            // `--only text`: only files whose name contains `text`.
            "--only" => only = args.next(),
            // `--dump dir`: write each file's last frame there as a PPM (to look at).
            "--dump" => dump = args.next().map(PathBuf::from),
            _ => {}
        }
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("folder")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_none_or(|e| e != "srt" && e != "err"))
        .collect();
    files.sort();
    if let Some(text) = only.as_deref() {
        files.retain(|p| text.split(',').any(|t| p.to_string_lossy().contains(t)));
    }
    let rig = || {
        let r = rig();
        for (k, v) in &extra {
            if let Err(e) = r.player.set(k, v) {
                println!("option {k}={v}: {e}");
            }
        }
        r
    };
    let mut current = Some(rig());
    let start_rss = rss_kib();
    for round in 0..rounds {
        for path in &files {
            if new_player {
                drop(current.take()); // the old player goes first
                current = Some(rig());
            }
            let rig = current.as_ref().expect("rig");
            let _ = rig.player.set("speed", &speed);
            let line = play(rig, path, Duration::from_secs(20));
            if let Some(dir) = dump.as_deref()
                && let Some(frame) = rig.last.lock().ok().and_then(|mut f| f.take())
            {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let mut ppm = format!("P6 {} {} 255\n", frame.width, frame.height).into_bytes();
                for pixel in frame.rgba.as_chunks::<4>().0 {
                    ppm.extend_from_slice(pixel.get(..3).unwrap_or_default());
                }
                let _ = std::fs::write(dir.join(format!("{name}.ppm")), ppm);
            }
            if round == 0 || rounds == 1 {
                println!(
                    "{:<44} {line}, rss {} MiB",
                    path.file_name()
                        .map(|n| n.to_string_lossy())
                        .unwrap_or_default(),
                    rss_kib() / 1024
                );
            }
        }
        println!(
            "round {round}: rss {} MiB (start {} MiB), threads {}",
            rss_kib() / 1024,
            start_rss / 1024,
            threads()
        );
    }
}
