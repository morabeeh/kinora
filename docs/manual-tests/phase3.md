# Phase 3 manual checklist — video playback

☁️ = already verified in the cloud container (Linux, Xvfb, no GPU, no audio device) on 2026-12-22. Everything else needs a real PC. Run from a release build (`cargo build --release`, then `target/release/kinora <file>`). Test files: `test_data/videos/` (run `test_data/generate.sh` first) plus a few real files of your own (phone video, a 4K file, an MKV with several audio/subtitle tracks).

## Every platform
- [ ] ☁️ Open a folder with photos and videos: photo → video → photo with ←/→. The previous photo stays until the first video frame (no black flash), and the video stops when you leave it.
- [ ] ☁️ Video starts playing by itself (autoplay). Space / K pause and resume; after the end Space starts again from 0.
- [ ] ☁️ J/L and Shift+←/→ skip 10 s; `,` / `.` step one frame while paused; ↑/↓ change the volume; M mutes.
- [ ] ☁️ Click on the seek bar jumps there (exact unless Lite); dragging scrubs; hovering shows the time.
- [ ] ☁️ Volume slider and mute; after restarting Kinora the volume and mute are remembered.
- [ ] ☁️ Speed button → inline row 0.25×–2×; Loop button; Audio / Subtitles buttons list the tracks (an external `.srt` next to the video appears as "(file)" and is shown by default).
- [ ] ☁️ 📷 saves `<name> frame m-ss.png` next to the video at full resolution; a toast confirms. Try it in a read-only folder: a toast says it couldn't save.
- [ ] Double-click on the video and F11 toggle full screen; Esc leaves it. The controls stay usable in full screen.
- [ ] ☁️ A damaged or truncated file plays what it can or shows the error card. The app never freezes.
- [ ] Audio is heard (the cloud has no sound device), and A/V stay in sync for 1 minute.
- [ ] Resize the window while playing: no crash; the picture follows (A settles after ~150 ms).
- [ ] Screen reader (Orca / Narrator): the transport buttons and the seek and volume sliders are announced.

## Linux Mint (X11, Intel iGPU) — the main target
- [ ] Log (`~/.local/share/kinora/logs/`): which backend started (`video backend started`), `video decoder` (`vaapi` expected for H.264/HEVC), `video first frame ms=…`.
- [ ] Compare `KINORA_VIDEO_BACKEND=texture` (A) and `=window` (B) with a 1080p and a 4K file: smoothness, CPU (`top`), resize. This decides the Linux default (ADR 0002).
- [ ] Wayland session (if you use one): A or C is used, never B.
- [ ] `--lite` with a 4K HEVC file: the "may stutter" hint appears; "Open with VLC" opens VLC (or says it isn't installed); ✕ hides it.

## Windows 11
- [ ] B is used (`window (B)`), with `gpu-next`/D3D11; the video sits between the top bar and the controls; the menus aren't hidden.
- [ ] `KINORA_VIDEO_BACKEND=texture` (A on Skia): the picture is upright and fills its area.
- [ ] Without a GPU (VM with the Basic Display Adapter): it still plays (B with `profile=fast`, or C).

## macOS (when there is a Mac)
- [ ] A (or C) plays; B is never tried.
