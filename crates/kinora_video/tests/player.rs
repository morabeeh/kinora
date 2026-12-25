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
    let player = Player::new(&options, move |_, e| {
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
    player.load(&videos().join("clip.mp4"), false).unwrap();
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
    player.load(&videos().join("clip-hevc.mkv"), false).unwrap();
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
    player.load(&videos().join("clip.mp4"), false).unwrap();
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
        player.load(&path, false).unwrap();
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
    player
        .load(&videos().join("truncated-clip.mp4"), false)
        .unwrap();
    wait(&rx, |e| {
        matches!(e, Event::FileLoaded | Event::EndFile(_)).then_some(())
    });
    player.load(&videos().join("clip.mp4"), false).unwrap();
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
        ("access-references", "no"),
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
    player.load(&videos().join("clip.mp4"), false).unwrap();
    wait(&rx, |e| (*e == Event::PlaybackRestart).then_some(()));
    let started = Instant::now();
    drop(player);
    assert!(started.elapsed() < Duration::from_secs(3));
}

/// QA VID-NET: a local file that is really a playlist, EDL, HLS/DASH manifest or ffconcat
/// list must not make libmpv connect anywhere (brief §3: no network calls).
#[test]
fn files_that_point_at_the_network_are_not_followed() {
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let url = format!("http://127.0.0.1:{port}");
    let dir = std::env::temp_dir().join(format!("kinora-video-net-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files = [
        (
            "hls.mp4",
            format!(
                "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-VERSION:3\n#EXTINF:2.0,\n{url}/seg.ts\n#EXT-X-ENDLIST\n"
            ),
        ),
        (
            "m3u.mkv",
            format!("#EXTM3U\n#EXTINF:1,x\n{url}/entry.mp4\n"),
        ),
        ("edl.mkv", format!("# mpv EDL v0\n{url}/edl.mp4,0,1\n")),
        (
            "concat.mp4",
            format!("ffconcat version 1.0\nfile '{url}/concat.mp4'\n"),
        ),
        (
            "dash.mp4",
            format!(
                "<?xml version=\"1.0\"?><MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" type=\"static\" \
                 mediaPresentationDuration=\"PT2S\" minBufferTime=\"PT1S\" \
                 profiles=\"urn:mpeg:dash:profile:isoff-on-demand:2011\"><Period><AdaptationSet \
                 mimeType=\"video/mp4\"><Representation id=\"1\" bandwidth=\"1000\" \
                 codecs=\"avc1.4d401e\" width=\"640\" height=\"360\"><BaseURL>{url}/dash.mp4\
                 </BaseURL></Representation></AdaptationSet></Period></MPD>\n"
            ),
        ),
    ];
    let (player, rx) = player();
    for (name, body) in &files {
        let path = dir.join(name);
        std::fs::write(&path, body).unwrap();
        player.load(&path, false).unwrap();
        wait(&rx, |e| matches!(e, Event::EndFile(_)).then_some(()));
    }
    // Give a late fetch a moment, then check that nobody knocked.
    std::thread::sleep(Duration::from_millis(500));
    let knocked = listener.accept().is_ok();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!knocked, "libmpv connected to {url}");
}

/// QA VID-STALE / VID-PROPS / VID-AUTOPLAY: switching straight from one finished video to
/// another of the same size. Every event names its file; the new file gets its size and
/// end flag reported again although the values equal the previous file's; and it plays
/// although the previous one paused itself at its end.
#[test]
fn events_name_their_file_and_each_file_reports_its_own_values() {
    let (tx, rx) = channel();
    let options = PlayerOptions {
        output: VideoOutput::Null,
        hardware_decoding: false,
        lite: false,
        volume: 0.0,
        software_scaler: false,
    };
    let player = Player::new(&options, move |id, e| {
        let _ = tx.send((id, e));
    })
    .unwrap();
    player.set("speed", "4").unwrap();
    let mut previous = None;
    for round in 0..6 {
        let id = player.load(&videos().join("clip.mp4"), false).unwrap();
        assert_ne!(Some(id), previous, "each load has its own id");
        let (mut width, mut eof, mut paused) = (None, false, false);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !eof {
            let left = deadline.saturating_duration_since(Instant::now());
            let (from, event) = rx.recv_timeout(left).unwrap_or_else(|_| {
                panic!("round {round}: no end of file (width {width:?}, paused {paused})")
            });
            if from != id {
                // The previous file (or the idle player before the first one).
                continue;
            }
            match event {
                Event::Property(Property::Width(Some(w))) => width = Some(w),
                Event::Property(Property::EofReached(true)) => eof = true,
                Event::Property(Property::Pause(true)) if !eof => paused = true,
                _ => {}
            }
        }
        assert_eq!(
            width,
            Some(160),
            "round {round}: the size is reported for every file"
        );
        assert!(!paused, "round {round}: paused before the end");
        previous = Some(id);
    }
}

/// QA VID-PROPS: right after a switch mpv still reports the previous video's size; such
/// values used to reach the app tagged with the new file (a tall strip's height gave the
/// next video a "may stutter" hint). Every size of the new file must be its own.
#[test]
fn a_new_file_never_reports_the_previous_files_size() {
    let (tx, rx) = channel();
    let options = PlayerOptions {
        output: VideoOutput::Null,
        hardware_decoding: false,
        lite: false,
        volume: 0.0,
        software_scaler: false,
    };
    let player = Player::new(&options, move |id, e| {
        let _ = tx.send((id, e));
    })
    .unwrap();
    player.set("speed", "4").unwrap();
    for round in 0..4 {
        // 160×90, then the same clip rotated: 90×160.
        for (name, size) in [("clip.mp4", (160, 90)), ("clip-rotated-90.mp4", (90, 160))] {
            let id = player.load(&videos().join(name), false).unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            let (mut width, mut height) = (None, None);
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                let (from, event) = rx
                    .recv_timeout(left)
                    .unwrap_or_else(|_| panic!("round {round} {name}: {width:?}×{height:?}"));
                if from != id {
                    continue;
                }
                match event {
                    Event::Property(Property::Width(Some(w))) => {
                        assert_eq!(w, size.0, "round {round} {name}: width");
                        width = Some(w);
                    }
                    Event::Property(Property::Height(Some(h))) => {
                        assert_eq!(h, size.1, "round {round} {name}: height");
                        height = Some(h);
                    }
                    Event::Property(Property::EofReached(true)) => break,
                    _ => {}
                }
            }
            assert_eq!((width, height), (Some(size.0), Some(size.1)), "{name}");
        }
    }
}
