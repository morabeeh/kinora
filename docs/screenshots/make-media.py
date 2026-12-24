#!/usr/bin/env python3
"""Generates the synthetic photos and the video used for the README screenshots.

Everything is drawn here (no third-party content; CC0-1.0, like test_data/).
Usage: python3 docs/screenshots/make-media.py <output folder>
Needs Pillow; the video needs ffmpeg (skipped without it).
"""
import math
import random
import shutil
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

W, H = 3000, 2000
OUT = Path(sys.argv[1])
OUT.mkdir(parents=True, exist_ok=True)
HERE = Path(__file__).resolve().parent
TEST_DATA = HERE.parent.parent / "test_data"


def lerp(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def vgradient(img, top, bottom, y0=0, y1=None):
    d = ImageDraw.Draw(img)
    y1 = img.height if y1 is None else y1
    for y in range(y0, y1):
        d.line([(0, y), (img.width, y)], fill=lerp(top, bottom, (y - y0) / max(1, y1 - y0 - 1)))


def ridge(d, base, amp, waves, colour, seed):
    rnd = random.Random(seed)
    phases = [rnd.uniform(0, math.tau) for _ in waves]
    pts = [(0, H)]
    for x in range(0, W + 20, 20):
        y = base + sum(amp / (i + 1) * math.sin(x / w + p) for i, (w, p) in enumerate(zip(waves, phases)))
        pts.append((x, y))
    pts.append((W, H))
    d.polygon(pts, fill=colour)


def exif(model, date, iso, exposure, fnumber, focal, gps=None):
    ex = Image.Exif()
    ex[0x010F] = "KinoraTest"  # Make
    ex[0x0110] = model  # Model
    ex[0x0112] = 1  # Orientation
    ex[0x0132] = date
    sub = {
        0x9003: date,  # DateTimeOriginal
        0x8827: iso,  # ISO
        0x829A: exposure,  # ExposureTime
        0x829D: fnumber,  # FNumber
        0x920A: focal,  # FocalLength
        0x9209: 16,  # Flash: did not fire
        0xA434: "Synthetic 24-70 mm",  # LensModel
    }
    ex[0x8769] = sub
    if gps:
        ex[0x8825] = gps
    return ex


def sunset():
    img = Image.new("RGB", (W, H))
    vgradient(img, (58, 36, 92), (250, 150, 80), 0, 1250)
    d = ImageDraw.Draw(img)
    d.ellipse([1350, 900, 1750, 1300], fill=(255, 214, 120))
    vgradient(img, (230, 130, 90), (40, 60, 110), 1250, 1650)
    d = ImageDraw.Draw(img)
    for y in range(1270, 1650, 14):  # sun glitter on the water
        half = 260 * (1 - (y - 1270) / 420)
        d.line([(1550 - half, y), (1550 + half, y)], fill=(255, 200, 130), width=3)
    vgradient(img, (214, 180, 130), (170, 130, 90), 1650, H)
    return img.filter(ImageFilter.GaussianBlur(1.2))


def hills():
    img = Image.new("RGB", (W, H))
    vgradient(img, (120, 170, 230), (220, 235, 245))
    d = ImageDraw.Draw(img)
    d.ellipse([2200, 250, 2500, 550], fill=(255, 244, 200))
    ridge(d, 1050, 120, [400, 170, 90], (120, 150, 170), 1)
    ridge(d, 1250, 140, [520, 210, 80], (80, 140, 90), 2)
    ridge(d, 1500, 120, [610, 260, 120], (60, 120, 60), 3)
    ridge(d, 1750, 90, [700, 300, 140], (40, 95, 45), 4)
    return img.filter(ImageFilter.GaussianBlur(1.5))


def night():
    img = Image.new("RGB", (W, H))
    vgradient(img, (8, 12, 35), (30, 50, 90), 0, 1300)
    d = ImageDraw.Draw(img)
    rnd = random.Random(7)
    for _ in range(900):
        x, y, r = rnd.randrange(W), rnd.randrange(1250), rnd.choice([1, 1, 2, 3])
        g = rnd.randrange(150, 255)
        d.ellipse([x - r, y - r, x + r, y + r], fill=(g, g, min(255, g + 20)))
    d.ellipse([600, 280, 860, 540], fill=(240, 240, 220))
    ridge(d, 1250, 80, [300, 120, 60], (12, 18, 30), 5)
    vgradient(img, (25, 40, 75), (6, 10, 25), 1330, H)
    d = ImageDraw.Draw(img)
    for y in range(1360, H, 18):
        half = 90 * (1 - (y - 1360) / (H - 1360)) + 10
        d.line([(730 - half, y), (730 + half, y)], fill=(170, 170, 160), width=2)
    return img.filter(ImageFilter.GaussianBlur(1.0))


def dunes():
    img = Image.new("RGB", (W, H))
    vgradient(img, (90, 150, 210), (235, 215, 190))
    d = ImageDraw.Draw(img)
    ridge(d, 1100, 160, [500, 230, 110], (220, 160, 100), 8)
    ridge(d, 1400, 180, [650, 300, 140], (200, 135, 80), 9)
    ridge(d, 1700, 150, [800, 340, 160], (175, 110, 65), 10)
    return img.filter(ImageFilter.GaussianBlur(1.5))


gps = {1: "N", 2: (52.0, 22.0, 1.0), 3: "E", 4: (4.0, 53.0, 30.0)}
sunset().save(OUT / "beach-sunset.jpg", quality=90,
              exif=exif("Synthetic 1", "2026:08:14 20:41:07", 100, (1, 250), (8, 1), (35, 1), gps))
hills().save(OUT / "hills-morning.jpg", quality=90,
             exif=exif("Synthetic 1", "2026:09:02 08:15:30", 200, (1, 500), (11, 1), (24, 1)))
night().save(OUT / "lake-night.jpg", quality=90,
             exif=exif("Synthetic 2", "2026:10:21 23:02:44", 3200, (1, 15), (28, 10), (50, 1)))
dunes().save(OUT / "dunes.webp", quality=90)
# Our test fixtures, to show other formats in the filmstrip.
for name in ("photo.heic", "photo.avif", "photo.jxl"):
    shutil.copy(TEST_DATA / "images" / name, OUT / name)
# One broken file just before the video (headless-ui-shots.sh shows its error card).
shutil.copy(TEST_DATA / "images" / "truncated-photo.jxl", OUT / "y-broken.jxl")

if shutil.which("ffmpeg"):
    hills().resize((1920, 1280)).save(OUT / "_frame.png")
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-loop", "1", "-i", str(OUT / "_frame.png"),
         "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100",
         "-vf", "scale=1280:-2,zoompan=z='1+0.002*on':d=1:s=1280x852:fps=25",
         "-t", "20", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p",
         "-c:a", "aac", "-b:a", "48k", "-shortest", str(OUT / "z-video.mp4")],
        check=True,
    )
    (OUT / "_frame.png").unlink()
print(f"media in {OUT}")
