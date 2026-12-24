# Screenshots

Screenshots of the real app for the README, made in the cloud container under Xvfb at 1366×740 with a release build, the Normal look (`--renderer=hardware`, `lite-mode = false`) on Mesa llvmpipe, and cropped to the window.

All pictures shown are our own: synthetic photos and a video drawn by [`make-media.py`](make-media.py) (CC0-1.0), plus the fixtures from `test_data/` (the small gradient thumbnails are the HEIC/AVIF/JPEG XL test files). The EXIF camera "KinoraTest Synthetic 1" and the GPS position are made up.

| File | Made by |
|---|---|
| `viewer.png`, `info-panel.png`, `shortcuts.png`, `settings-performance.png`, `video.png` | `headless-ui-shots.sh` (dark theme, video backend B): shots 02, 05, 07, 11, 16 |
| `light-filmstrip.png` | the same with `KINORA_THEME=light`: shot 04 |
| `edit-crop.png`, `edit-adjust.png` | edit mode on `hills-morning.jpg`: dragging the top-left crop handle (the rule-of-thirds grid shows while dragging), then Brightness and Contrast in Adjust |

## Re-create

```bash
cargo build --release -p kinora_app
python3 docs/screenshots/make-media.py ~/Pictures/Holidays      # needs Pillow and ffmpeg
KINORA_VIDEO_BACKEND=window KINORA_THEME=dark KINORA_LITE_MODE=false \
  bash xtask/scripts/headless-ui-shots.sh target/release/kinora ~/Pictures/Holidays out/dark --renderer=hardware
KINORA_VIDEO_BACKEND=window KINORA_THEME=light KINORA_LITE_MODE=false \
  bash xtask/scripts/headless-ui-shots.sh target/release/kinora ~/Pictures/Holidays out/light --renderer=hardware
# crop to the window and shrink:
convert out/dark/02-image.png -crop 1366x740+0+0 +repage -strip viewer.png
pngquant 256 --quality=90-100 --speed 1 --nofs --force --output viewer.png viewer.png
```

The info panel shows the folder path, so use a neutral one (here `/home/user/Pictures/Holidays`). Backend B is used for the video shot because backend A on llvmpipe showed "0:00 / 0:00" in the transport bar during the run (backend A isn't chosen automatically on a software OpenGL driver).

Edit mode was driven by hand with `xdotool` (same coordinates as `xtask/scripts/headless-edit.sh`: a 3:2 photo is shown 930×620 at (58, 72); press `E`, drag from (58, 72) to (170, 150), take the shot before releasing; then `A`, drag Brightness (y = 137) and Contrast (y = 255) to the right).
