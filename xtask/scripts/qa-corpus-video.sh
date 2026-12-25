#!/usr/bin/env bash
# Generates the hostile VIDEO CORPUS for QA (docs/qa/review-video.md). Nothing is committed:
# every file is made here from ffmpeg test sources, so the corpus can be rebuilt anywhere.
# Usage: qa-corpus-video.sh <output dir> [--big]
#   --big also makes the slow ones (8K, 16385×16 wide strip, 300 tracks).
# Needs ffmpeg with libx264, libx265, libvpx-vp9 and libsvtav1 (Ubuntu 24.04 has them).
# Each file name says what it is; a file ffmpeg can't make is skipped with a note.
#
# Play mode (Linux, Xvfb + xdotool + ImageMagick):
#   qa-corpus-video.sh play <kinora binary> <corpus dir> <out dir> <texture|window|software> [rounds]
# opens the corpus folder in Kinora with that backend, steps through every file (screenshot
# and RSS per file), then switches quickly through it `rounds` times (default 3) and quits.
# Fails on a crash, a hang (no quit on Ctrl+Q) or a panic in the log.
if [ "${1:-}" = "play" ]; then
  set -euo pipefail
  BIN=$2; CORPUS=$3; OUT=$4; BACKEND=$5; ROUNDS=${6:-3}
  mkdir -p "$OUT"
  DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-97}
  Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp &
  XVFB=$!
  trap 'kill $XVFB 2>/dev/null || true' EXIT
  sleep 1
  export DISPLAY=$DISPLAY_NUM KINORA_VIDEO_BACKEND=$BACKEND KINORA_CONFIG_DIR="$OUT/config"
  rm -rf "$KINORA_CONFIG_DIR"
  ARGS=()
  # Backend A needs the GL renderer: Normal tier, hardware renderer (llvmpipe here).
  if [ "$BACKEND" = texture ]; then export KINORA_LITE_MODE=false; ARGS+=(--renderer=hardware); fi
  FIRST=$(find "$CORPUS" -maxdepth 1 -type f -name '*.png' | sort | head -1)
  [ -n "$FIRST" ] || { convert -size 64x64 xc:gray "$CORPUS/000-start.png"; FIRST="$CORPUS/000-start.png"; }
  "$BIN" --new-window "${ARGS[@]}" "$FIRST" > "$OUT/kinora.log" 2>&1 &
  APP=$!
  sleep 4
  WIN=$(xdotool search --sync --name Kinora | head -1)
  xdotool windowfocus --sync "$WIN" 2>/dev/null || true
  rss() { awk '/VmRSS/ {print int($2 / 1024)}' "/proc/$APP/status" 2>/dev/null || echo dead; }
  alive() { kill -0 $APP 2>/dev/null || { echo "CRASH: kinora exited at $1"; tail -40 "$OUT/kinora.log"; exit 1; }; }
  COUNT=$(find "$CORPUS" -maxdepth 1 -type f | wc -l)
  echo "step rss_mib" > "$OUT/rss.txt"
  for i in $(seq 1 "$COUNT"); do
    xdotool key Right; sleep 1.5
    alive "step $i"
    import -window root -resize 50% "$OUT/$(printf %03d "$i").png"
    echo "$i $(rss)" >> "$OUT/rss.txt"
  done
  for r in $(seq 1 "$ROUNDS"); do
    for i in $(seq 1 "$COUNT"); do xdotool key Left; sleep 0.08; done
    alive "fast round $r"
    echo "fast$r $(rss)" >> "$OUT/rss.txt"
  done
  sleep 2; import -window root -resize 50% "$OUT/zz-after-fast.png"
  xdotool key ctrl+q; sleep 3
  if kill -0 $APP 2>/dev/null; then echo "HANG: kinora did not quit on Ctrl+Q"; kill -9 $APP; exit 1; fi
  if grep -q "panicked" "$OUT/kinora.log"; then echo "PANIC in log"; grep -m3 panicked "$OUT/kinora.log"; exit 1; fi
  echo "play $BACKEND: $COUNT files, first frames $(grep -c 'video first frame' "$OUT/kinora.log"), failed $(grep -c 'video failed' "$OUT/kinora.log"), rss $(head -2 "$OUT/rss.txt" | tail -1 | cut -d' ' -f2) -> $(tail -1 "$OUT/rss.txt" | cut -d' ' -f2) MiB"
  exit 0
fi
set -uo pipefail
OUT=${1:?output dir}; BIG=${2:-}
mkdir -p "$OUT"
cd "$OUT"
FF=(ffmpeg -hide_banner -loglevel error -y)
# 2 s of moving test picture + a tone; short so the whole corpus builds in a few minutes.
V="testsrc2=size=640x360:rate=30:duration=2"
A="sine=frequency=440:duration=2"
made=0; skipped=0
mk() { # mk <name> <ffmpeg args…>
  local name=$1; shift
  if "${FF[@]}" "$@" "$name" 2>"$name.err"; then
    rm -f "$name.err"; made=$((made + 1))
  else
    echo "skipped $name: $(head -c 200 "$name.err")"; rm -f "$name" "$name.err"; skipped=$((skipped + 1))
  fi
}

# --- codecs × bit depth × containers ---
mk h264-8bit.mp4      -f lavfi -i "$V" -f lavfi -i "$A" -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -shortest
mk h264-10bit.mkv     -f lavfi -i "$V" -c:v libx264 -preset ultrafast -pix_fmt yuv420p10le
mk h264-444.mkv       -f lavfi -i "$V" -c:v libx264 -preset ultrafast -pix_fmt yuv444p
mk hevc-8bit.mp4      -f lavfi -i "$V" -f lavfi -i "$A" -c:v libx265 -preset ultrafast -x265-params log-level=error -tag:v hvc1 -c:a aac -shortest
mk hevc-10bit.mkv     -f lavfi -i "$V" -c:v libx265 -preset ultrafast -x265-params log-level=error -pix_fmt yuv420p10le
mk hevc-10bit-hdr.mkv -f lavfi -i "$V" -c:v libx265 -preset ultrafast -pix_fmt yuv420p10le \
  -x265-params "log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1):max-cll=1000,400"
mk vp9-8bit.webm      -f lavfi -i "$V" -f lavfi -i "$A" -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -b:v 1M -c:a libopus -shortest
mk vp9-10bit.webm     -f lavfi -i "$V" -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -b:v 1M -pix_fmt yuv420p10le -profile:v 2
mk av1-8bit.mkv       -f lavfi -i "$V" -c:v libsvtav1 -preset 12 -pix_fmt yuv420p
mk av1-10bit.mp4      -f lavfi -i "$V" -c:v libsvtav1 -preset 12 -pix_fmt yuv420p10le
mk mpeg4.avi          -f lavfi -i "$V" -f lavfi -i "$A" -c:v mpeg4 -q:v 5 -c:a mp3 -shortest 2>/dev/null || \
  mk mpeg4.avi        -f lavfi -i "$V" -c:v mpeg4 -q:v 5
mk h264.mov           -f lavfi -i "$V" -f lavfi -i "$A" -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -shortest
mk h264.ts            -f lavfi -i "$V" -f lavfi -i "$A" -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -shortest
mk mpeg2.mpg          -f lavfi -i "$V" -c:v mpeg2video -q:v 5
mk prores.mov         -f lavfi -i "$V" -c:v prores_ks -profile:v 0
mk mjpeg.avi          -f lavfi -i "$V" -c:v mjpeg -q:v 5
mk ffv1-rgb48.mkv     -f lavfi -i "$V" -c:v ffv1 -pix_fmt rgb48le
mk vp8.webm           -f lavfi -i "$V" -c:v libvpx -deadline realtime -b:v 1M
mk theora.ogv         -f lavfi -i "$V" -c:v libtheora -q:v 5

# --- rotation via the display matrix ---
for r in 90 180 270; do
  # ffmpeg's -display_rotation is counter-clockwise; players show 360-r clockwise.
  mk "rotated-$r.mp4" -display_rotation "$r" -i h264-8bit.mp4 -c copy
done
mk rotated-90-portrait.mp4 -display_rotation 90 -f lavfi -i "testsrc2=size=1080x1920:rate=30:duration=2" -c:v libx264 -preset ultrafast -pix_fmt yuv420p

# --- frame rate and timing ---
mk vfr.mkv            -f lavfi -i "testsrc2=size=640x360:rate=60:duration=3" -vf "select='if(lt(mod(n,60),30),1,not(mod(n,6)))'" -fps_mode vfr -c:v libx264 -preset ultrafast -pix_fmt yuv420p
mk 1fps.mp4           -f lavfi -i "testsrc2=size=640x360:rate=1:duration=4" -c:v libx264 -preset ultrafast -pix_fmt yuv420p
mk 240fps.mp4         -f lavfi -i "testsrc2=size=640x360:rate=240:duration=2" -c:v libx264 -preset ultrafast -pix_fmt yuv420p
mk 1-frame.mp4        -f lavfi -i "testsrc2=size=640x360:rate=30" -frames:v 1 -c:v libx264 -preset ultrafast -pix_fmt yuv420p
mk 1-frame.webm       -f lavfi -i "testsrc2=size=640x360:rate=30" -frames:v 1 -c:v libvpx-vp9 -deadline realtime
mk long-10min-tiny.mkv -f lavfi -i "color=c=blue:size=64x36:rate=1:duration=600" -c:v libx264 -preset ultrafast -pix_fmt yuv420p
mk start-offset-1h.ts -f lavfi -i "$V" -c:v libx264 -preset ultrafast -pix_fmt yuv420p -output_ts_offset 3600

# --- sizes ---
mk 4k.mp4             -f lavfi -i "testsrc2=size=3840x2160:rate=30:duration=2" -c:v libx264 -preset ultrafast -pix_fmt yuv420p
mk 4k-hevc-10bit.mkv  -f lavfi -i "testsrc2=size=3840x2160:rate=30:duration=2" -c:v libx265 -preset ultrafast -x265-params log-level=error -pix_fmt yuv420p10le
mk size-1x1.mkv       -f lavfi -i "color=c=red:size=16x16:rate=30:duration=1" -vf scale=1:1 -c:v libx264 -preset ultrafast -pix_fmt yuv444p
mk size-2x2.mp4       -f lavfi -i "color=c=red:size=2x2:rate=30:duration=1" -c:v libx264 -preset ultrafast -pix_fmt yuv420p
mk size-17x9.mkv      -f lavfi -i "testsrc2=size=17x9:rate=30:duration=1" -c:v libx264 -preset ultrafast -pix_fmt yuv444p
mk size-16x4096.mkv   -f lavfi -i "testsrc2=size=16x4096:rate=5:duration=1" -c:v libx264 -preset ultrafast -pix_fmt yuv420p
mk anamorphic-sar.mkv -f lavfi -i "$V" -vf setsar=4/1 -c:v libx264 -preset ultrafast -pix_fmt yuv420p
if [ "$BIG" = "--big" ]; then
  mk 8k.mp4           -f lavfi -i "testsrc2=size=7680x4320:rate=30:duration=1" -c:v libx264 -preset ultrafast -pix_fmt yuv420p
  mk 8k-hevc.mkv      -f lavfi -i "testsrc2=size=7680x4320:rate=30:duration=1" -c:v libx265 -preset ultrafast -x265-params log-level=error -pix_fmt yuv420p
  mk size-16385x16.mkv -f lavfi -i "testsrc2=size=16385x16:rate=5:duration=1" -c:v ffv1
  mk size-16384x16.mkv -f lavfi -i "testsrc2=size=16384x16:rate=5:duration=1" -c:v libx264 -preset ultrafast -pix_fmt yuv444p
fi

# --- audio / tracks ---
mk audio-only.m4a     -f lavfi -i "sine=frequency=440:duration=3" -c:a aac
mk audio-only.mka     -f lavfi -i "sine=frequency=440:duration=3" -c:a libopus
mk audio-only-video-ext.mp4 -f lavfi -i "sine=frequency=440:duration=3" -c:a aac
mk audio-with-cover.mp4 -f lavfi -i "sine=frequency=440:duration=3" -f lavfi -i "color=c=green:size=300x300:duration=1" \
  -map 0 -map 1 -c:a aac -c:v mjpeg -frames:v 1 -disposition:v attached_pic
mk no-audio.mp4       -f lavfi -i "$V" -c:v libx264 -preset ultrafast -pix_fmt yuv420p
# 8 audio + 12 subtitle tracks with languages and titles.
srt=$(mktemp --suffix=.srt); printf '1\n00:00:00,000 --> 00:00:02,000\nSubtitle line\n' > "$srt"
args=(-f lavfi -i "$V"); maps=(-map 0:v)
for i in $(seq 1 8); do args+=(-f lavfi -i "sine=frequency=$((200 + i * 50)):duration=2"); maps+=(-map "$i:a"); done
for i in $(seq 1 12); do args+=(-i "$srt"); maps+=(-map "$((8 + i)):s"); done
meta=(); for i in $(seq 0 7); do meta+=(-metadata:s:a:$i "language=l$i" -metadata:s:a:$i "title=Audio $i ünïcödé"); done
for i in $(seq 0 11); do meta+=(-metadata:s:s:$i "language=s$i" -metadata:s:s:$i "title=Sub $i 字幕"); done
mk many-tracks.mkv "${args[@]}" "${maps[@]}" "${meta[@]}" -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a libopus -c:s srt -shortest
if [ "$BIG" = "--big" ]; then
  # 300 subtitle tracks (beyond Player::tracks' clamp of 256 entries).
  args=(-f lavfi -i "$V"); maps=(-map 0:v)
  for i in $(seq 1 300); do args+=(-i "$srt"); maps+=(-map "$i:s"); done
  mk 300-subtitle-tracks.mkv "${args[@]}" "${maps[@]}" -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:s srt
fi
mk 6ch-audio.mkv      -f lavfi -i "$V" -f lavfi -i "sine=frequency=440:duration=2" -filter_complex "[1:a]pan=5.1|c0=c0|c1=c0|c2=c0|c3=c0|c4=c0|c5=c0[a]" -map 0:v -map "[a]" -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a ac3
cp h264-8bit.mp4 external-subs.mp4 && cp "$srt" external-subs.srt
rm -f "$srt"

# --- broken / hostile containers ---
: > zero-bytes.mp4
: > zero-bytes.mkv
head -c 4096 h264-8bit.mp4 > truncated-4k.mp4
head -c 20000 h264-8bit.mp4 > truncated-20k.mp4
head -c 30000 vp9-8bit.webm > truncated.webm
head -c 30000 h264.ts > truncated.ts
python3 -I - <<'EOF'
import os, random
random.seed(7)
data = bytearray(open("h264-8bit.mp4", "rb").read())
# Corrupt bytes after the header: the decoder gets garbage slices.
for i in range(200):
    p = random.randrange(2000, len(data)); data[p] = random.randrange(256)
open("bitflips.mp4", "wb").write(data)
mkv = bytearray(open("hevc-10bit.mkv", "rb").read())
for i in range(100):
    p = random.randrange(100, len(mkv)); mkv[p] = random.randrange(256)
open("bitflips.mkv", "wb").write(mkv)
open("random-bytes.mkv", "wb").write(bytes(random.randrange(256) for _ in range(100000)))
# An MP4 'moov' box claiming a 2^62-byte size, and a box size of 1 (64-bit) pointing past EOF.
open("huge-box.mp4", "wb").write(b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isomiso2" +
    b"\x00\x00\x00\x01moov" + (2**62).to_bytes(8, "big") + b"\x00" * 64)
# A Matroska header with an EBML element of "unknown" (all-ones) size.
open("ebml-unknown-size.mkv", "wb").write(bytes.fromhex("1A45DFA3") + b"\x01\xff\xff\xff\xff\xff\xff\xff" + b"\x00" * 64)
EOF
# Very long duration in the header: patch the mvhd duration of a valid MP4 to ~68 years.
python3 -I - <<'EOF'
data = bytearray(open("h264-8bit.mp4", "rb").read())
i = data.find(b"mvhd")
if i > 0:
    version = data[i + 4]
    if version == 0:
        # timescale at +16, duration at +20 (32-bit each)
        data[i + 20:i + 24] = (0xFFFFFFF0).to_bytes(4, "big")
open("huge-duration.mp4", "wb").write(data)
EOF
cp h264-8bit.mp4 wrong-ext-mp4-as.mkv
cp vp9-8bit.webm wrong-ext-webm-as.mp4
cp hevc-10bit.mkv wrong-ext-mkv-as.avi
cp h264.ts wrong-ext-ts-as.mov
cp audio-only.m4a wrong-ext-audio-as.webm
# Not videos at all, but with video extensions.
printf 'Hello, I am a text file\n' > text-as.mp4
printf '#EXTM3U\n#EXTINF:1,x\nh264-8bit.mp4\n' > playlist-as.mp4
printf '# mpv EDL v0\nh264-8bit.mp4,0,1\nvp9-8bit.webm,0,1\n' > edl-as.mkv
cp "$(ls /usr/share/icons/hicolor/48x48/apps/*.png 2>/dev/null | head -1 || echo /dev/null)" png-as.mp4 2>/dev/null || true
# Files that point at the network (Kinora makes no network calls, brief §3): run a local
# listener on $QA_NET_PORT (default 8765) and check that nothing connects to it.
PORT=${QA_NET_PORT:-8765}
printf '#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-VERSION:3\n#EXTINF:2.0,\nhttp://127.0.0.1:%s/hls-seg.ts\n#EXT-X-ENDLIST\n' "$PORT" > net-hls-as.mp4
cp net-hls-as.mp4 net-hls.m3u8
printf '#EXTM3U\n#EXTINF:1,x\nhttp://127.0.0.1:%s/m3u-entry.mp4\n' "$PORT" > net-m3u-as.mkv
printf '# mpv EDL v0\nhttp://127.0.0.1:%s/edl-entry.mp4,0,1\n' "$PORT" > net-edl-as.mkv
printf "ffconcat version 1.0\nfile 'http://127.0.0.1:%s/concat-entry.mp4'\n" "$PORT" > net-ffconcat-as.mp4
printf '<?xml version="1.0"?><MPD xmlns="urn:mpeg:dash:schema:mpd:2011" type="static" mediaPresentationDuration="PT2S" minBufferTime="PT1S" profiles="urn:mpeg:dash:profile:isoff-on-demand:2011"><Period><AdaptationSet mimeType="video/mp4"><Representation id="1" bandwidth="1000" codecs="avc1.4d401e" width="640" height="360"><BaseURL>http://127.0.0.1:%s/dash-entry.mp4</BaseURL></Representation></AdaptationSet></Period></MPD>\n' "$PORT" > net-dash-as.mp4
cp net-dash-as.mp4 net-dash.mpd
# Hostile names.
cp h264-8bit.mp4 "name with spaces, commas & 'quotes'.mp4"
cp h264-8bit.mp4 -- "-dash-first.mp4"
cp h264-8bit.mp4 "ünïcödé 視頻.mp4"
cp h264-8bit.mp4 "$(printf 'non-utf8-\xff\xfe.mp4')"
cp h264-8bit.mp4 'av:\\x.mp4' 2>/dev/null || true
cp h264-8bit.mp4 "file:x.mp4"
cp h264-8bit.mp4 "http:x.mp4"
echo "corpus: $made made, $skipped skipped, $(ls | wc -l) files in $OUT"
