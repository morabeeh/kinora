//! Integration tests against the real libmpv, without video or audio output.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a panic is a test failure"
)]

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use kinora_video::{EndReason, Event, Player, PlayerOptions, Property, TrackKind, VideoOutput};

fn videos() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test_data/videos")
}

fn player() -> (Player, Receiver<Event>) {
    let (tx, rx) = channel();
    let options = PlayerOptions {
        output: VideoOutput::Null,
        hardware_decoding: false,
        lite: false,
        volume: 50.0,
        software_scaler: false,
    };
    let player = Player::new(&options, move |e| {
        let _ = tx.send(e);
    })
    .expect("libmpv starts");
    (player, rx)
}

/// Waits until `pick` returns `Some` for an event, or fails after 10 s.
fn wait<T>(rx: &Receiver<Event>, mut pick: impl FnMut(&Event) -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let event = rx.recv_timeout(left).expect("event before timeout");
        if let Some(found) = pick(&event) {
            return found;
        }
    }
}

#[test]
fn loads_reports_duration_and_tracks_including_external_subtitles() {
    let (player, rx) = player();
    player.load(&videos().join("clip.mp4")).unwrap();
    wait(&rx, |e| (*e == Event::FileLoaded).then_some(()));
    let duration = wait(&rx, |e| match e {
        Event::Property(Property::Duration(Some(d))) => Some(*d),
        _ => None,
    });
    assert!((duration - 2.0).abs() < 0.1, "duration {duration}");
    let tracks = player.tracks();
    let count = |k| tracks.iter().filter(|t| t.kind == k).count();
    assert_eq!(count(TrackKind::Video), 1, "{tracks:?}");
    assert_eq!(count(TrackKind::Audio), 1, "{tracks:?}");
    let sub = tracks
        .iter()
        .find(|t| t.kind == TrackKind::Subtitle)
        .expect("clip.srt is loaded automatically");
    assert!(sub.external);
    assert!(
        sub.selected,
        "external subtitles are shown by default: {sub:?}"
    );
}

#[test]
fn embedded_tracks_carry_language_and_selection() {
    let (player, rx) = player();
    player.load(&videos().join("clip-hevc.mkv")).unwrap();
    wait(&rx, |e| (*e == Event::FileLoaded).then_some(()));
    let tracks = player.tracks();
    let audio = tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap();
    assert_eq!(audio.lang.as_deref(), Some("eng"));
    assert!(audio.selected);
    assert!(
        tracks
            .iter()
            .any(|t| t.kind == TrackKind::Subtitle && !t.external)
    );
    player.set("sid", "no").unwrap();
    wait(&rx, |e| {
        (*e == Event::Property(Property::Subtitle(None))).then_some(())
    });
}

#[test]
fn seek_pause_and_end_of_file() {
    let (player, rx) = player();
    player.load(&videos().join("clip.mp4")).unwrap();
    wait(&rx, |e| (*e == Event::PlaybackRestart).then_some(()));
    player.set("pause", "yes").unwrap();
    wait(&rx, |e| {
        (*e == Event::Property(Property::Pause(true))).then_some(())
    });
    player
        .command(&["seek", "1.5", "absolute", "exact"])
        .unwrap();
    let pos = wait(&rx, |e| match e {
        Event::Property(Property::TimePos(Some(t))) if *t > 1.0 => Some(*t),
        _ => None,
    });
    assert!((pos - 1.5).abs() < 0.2, "position {pos}");
    player.set("pause", "no").unwrap();
    // keep-open: the end is signalled by eof-reached, the file stays loaded.
    wait(&rx, |e| {
        (*e == Event::Property(Property::EofReached(true))).then_some(())
    });
}

#[test]
fn broken_and_missing_files_end_with_an_error_and_the_player_survives() {
    let dir = std::env::temp_dir().join(format!("kinora-video-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let garbage = dir.join("garbage.mp4");
    std::fs::write(
        &garbage,
        (0..50_000_u32)
            .map(|i| u8::try_from(i * 7919 % 251).unwrap())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let (player, rx) = player();
    for path in [garbage, dir.join("missing.mkv")] {
        player.load(&path).unwrap();
        let reason = wait(&rx, |e| match e {
            Event::EndFile(r) => Some(r.clone()),
            _ => None,
        });
        assert!(
            matches!(reason, EndReason::Error(_)),
            "{path:?}: {reason:?}"
        );
    }
    // Still usable afterwards; a truncated file must not hang or crash either.
    player.load(&videos().join("truncated-clip.mp4")).unwrap();
    wait(&rx, |e| {
        matches!(e, Event::FileLoaded | Event::EndFile(_)).then_some(())
    });
    player.load(&videos().join("clip.mp4")).unwrap();
    wait(&rx, |e| (*e == Event::FileLoaded).then_some(()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hardening_options_are_in_effect() {
    let (player, _rx) = player();
    for (name, expected) in [
        ("ytdl", "no"),
        ("config", "no"),
        ("load-scripts", "no"),
        ("osc", "no"),
        ("input-default-bindings", "no"),
        ("keep-open", "yes"),
    ] {
        assert_eq!(
            player.get_string(&format!("options/{name}")).as_deref(),
            Some(expected),
            "{name}"
        );
    }
}

#[test]
fn dropping_while_playing_returns_promptly() {
    let (player, rx) = player();
    player.load(&videos().join("clip.mp4")).unwrap();
    wait(&rx, |e| (*e == Event::PlaybackRestart).then_some(()));
    let started = Instant::now();
    drop(player);
    assert!(started.elapsed() < Duration::from_secs(3));
}
