"""Hostile image corpus generator, driven by qa-corpus-images.sh (see docs/qa/corpus.md).

Writes <out>/files/* and <out>/expect.tsv (name, expectation, note). Expectations, joined
with ';': ok | err | any | quad=TL,TR,BL,BR | rgb=R,G,B | frames=N | frames>=N | size=WxH |
msg~text | maxms=N. Everything is synthetic (no third-party content).
"""

import gzip
import io
import os
import random
import shutil
import struct
import subprocess
import sys
import zlib

import numpy as np
from PIL import Image

OUT = sys.argv[1]
FILES = os.path.join(OUT, "files")
WORK = os.path.join(OUT, "work")
PROBE = os.environ.get("QA_PROBE", "qa_probe")
SEEDS = int(os.environ.get("QA_SEEDS", "12"))
EXPECT = []
SKIPPED = []
BASES = []  # valid files used for truncation / bit flips

QUAD = "quad=r,g,b,w"


def path(name):
    return os.path.join(FILES, name)


def add(name, expect, note="", base=False):
    EXPECT.append((name, expect, note))
    if base:
        BASES.append(name)


def write(name, data, expect, note="", base=False):
    with open(path(name), "wb") as f:
        f.write(data)
    add(name, expect, note, base)


def tool(name, args, expect, note="", base=False, cwd=None):
    """Runs a CLI tool that writes files/<name>; records a skip if it is missing/fails."""
    exe = shutil.which(args[0])
    if not exe:
        SKIPPED.append(f"{name}: {args[0]} not installed")
        return False
    r = subprocess.run(args, cwd=cwd or WORK, capture_output=True, timeout=600)
    if r.returncode != 0 or not os.path.exists(path(name)):
        SKIPPED.append(f"{name}: {' '.join(args)} failed: {r.stderr[-300:]!r}")
        return False
    add(name, expect, note, base)
    return True


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)


# --------------------------------------------------------------------------------------
# The display-correct reference picture: quadrants red | green / blue | white.
def quad_image(w=64, h=48, mode="RGB"):
    a = np.zeros((h, w, 3), np.uint8)
    a[: h // 2, : w // 2] = (255, 0, 0)
    a[: h // 2, w // 2 :] = (0, 255, 0)
    a[h // 2 :, : w // 2] = (0, 0, 255)
    a[h // 2 :, w // 2 :] = (255, 255, 255)
    img = Image.fromarray(a, "RGB")
    return img.convert(mode) if mode != "RGB" else img


T = Image.Transpose
# Stored = inverse(orientation) applied to the display picture.
INVERSE = {
    1: None,
    2: T.FLIP_LEFT_RIGHT,
    3: T.ROTATE_180,
    4: T.FLIP_TOP_BOTTOM,
    5: T.TRANSPOSE,
    6: T.ROTATE_90,  # PIL rotates counter-clockwise; tag 6 means "rotate 90° CW to view"
    7: T.TRANSVERSE,
    8: T.ROTATE_270,
}


def stored_for(orientation, img):
    op = INVERSE.get(orientation)
    return img.transpose(op) if op is not None else img


def exif_bytes(orientation):
    ex = Image.Exif()
    ex[0x0112] = orientation
    return ex.tobytes()


def save(img, name, expect, note="", base=False, **kw):
    img.save(path(name), **kw)
    add(name, expect, note, base)


# --------------------------------------------------------------------------------------
def basics():
    q = quad_image()
    save(q, "basic.png", QUAD, base=True)
    save(q, "basic.jpg", QUAD, quality=92, base=True)
    save(q, "basic.gif", QUAD, base=True)
    save(q, "basic.webp", QUAD, lossless=True, base=True)
    save(q, "basic-lossy.webp", QUAD, quality=90)
    save(q, "basic.bmp", QUAD, base=True)
    save(q, "basic.tiff", QUAD, base=True)
    save(q, "basic-lzw.tiff", QUAD, compression="tiff_lzw")
    save(q, "basic-deflate.tiff", QUAD, compression="tiff_adobe_deflate")
    save(q, "basic-jpeg.tiff", QUAD, compression="jpeg", note="JPEG-in-TIFF")
    save(q, "basic.tga", QUAD, base=True)
    save(q, "basic-rle.tga", QUAD, compression="tga_rle")
    save(q, "basic.ppm", QUAD, base=True)
    save(q.convert("L"), "basic.pgm", "ok")
    save(q.convert("1"), "basic.pbm", "ok")
    save(q, "basic.ico", QUAD, base=True, sizes=[(64, 48)])
    save(q.convert("RGBA"), "basic-dxt5.dds", QUAD, pixel_format="DXT5", base=True)
    save(q.convert("RGB"), "basic-dxt1.dds", QUAD, pixel_format="DXT1")
    save(q.convert("RGBA"), "basic-rgba.dds", QUAD)
    q.save(os.path.join(WORK, "q.png"))
    for ext in ("exr", "qoi", "hdr", "pam"):
        name = f"basic.{ext}"
        r = subprocess.run([PROBE, "encode", os.path.join(WORK, "q.png"), path(name)], capture_output=True)
        if r.returncode == 0:
            # Float formats hold linear light: tone mapping makes white grey-ish but keeps hue.
            add(name, "ok" if ext in ("exr", "hdr") else QUAD, base=True)
        else:
            SKIPPED.append(f"{name}: {r.stdout!r}")
    tool("basic.heic", ["heif-enc", "-q", "90", "-o", path("basic.heic"), "q.png"], QUAD, base=True)
    tool("basic.avif", ["avifenc", "-q", "90", "q.png", path("basic.avif")], QUAD, base=True)
    tool("basic.jxl", ["cjxl", "-d", "1", "--quiet", "q.png", path("basic.jxl")], QUAD, base=True)
    tool("basic-lossless.jxl", ["cjxl", "-d", "0", "--quiet", "q.png", path("basic-lossless.jxl")], QUAD)
    svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48">'
        '<rect width="32" height="24" fill="red"/><rect x="32" width="32" height="24" fill="lime"/>'
        '<rect y="24" width="32" height="24" fill="blue"/><rect x="32" y="24" width="32" height="24" fill="white"/></svg>'
    )
    write("basic.svg", svg.encode(), QUAD, base=True)
    write("basic.svgz", gzip.compress(svg.encode()), QUAD)
    # 1×1 in every format.
    one = Image.new("RGB", (1, 1), (255, 0, 0))
    for ext, kw in [("png", {}), ("jpg", {}), ("gif", {}), ("webp", {"lossless": True}), ("bmp", {}),
                    ("tiff", {}), ("tga", {}), ("ppm", {}), ("ico", {}), ("dds", {})]:
        save(one if ext != "dds" else one.convert("RGBA"), f"one-pixel.{ext}", "size=1x1", **kw)
    one.save(os.path.join(WORK, "one.png"))
    for ext in ("exr", "qoi", "hdr"):
        name = f"one-pixel.{ext}"
        if subprocess.run([PROBE, "encode", os.path.join(WORK, "one.png"), path(name)]).returncode == 0:
            add(name, "size=1x1")
    tool("one-pixel.heic", ["heif-enc", "-o", path("one-pixel.heic"), "one.png"], "any", "HEVC needs even sizes")
    tool("one-pixel.avif", ["avifenc", "one.png", path("one-pixel.avif")], "size=1x1")
    tool("one-pixel.jxl", ["cjxl", "--quiet", "one.png", path("one-pixel.jxl")], "size=1x1")
    write("one-pixel.svg", b'<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><rect width="1" height="1" fill="red"/></svg>', "size=1x1")
    # Odd sizes around the 8/16 MCU boundaries (scaled JPEG decode edge cases).
    for w, h in [(17, 9), (1, 4000), (4000, 1), (9, 17)]:
        save(quad_image(w, h), f"odd-{w}x{h}.jpg", "ok")
        save(quad_image(w, h), f"odd-{w}x{h}.png", "ok")


# --------------------------------------------------------------------------------------
def orientations():
    q = quad_image()
    for o in list(range(0, 10)) + [65535]:
        s = stored_for(o, q)
        ex = exif_bytes(o)
        note = f"EXIF orientation {o}" + (" (invalid → as stored)" if o in (0, 9, 65535) else "")
        save(s, f"orient-{o}.jpg", QUAD, note, quality=92, exif=ex)
        save(s, f"orient-{o}.png", QUAD, note + " (eXIf chunk)", exif=ex)
        save(s, f"orient-{o}.webp", QUAD, note + " (EXIF chunk)", lossless=True, exif=ex)
        save(s, f"orient-{o}.tiff", QUAD, note, tiffinfo={274: o} if o < 65536 else {})
        if 1 <= o <= 8:
            # A large photo, decoded scaled for a small screen (the DCT-scaling path).
            big = stored_for(o, quad_image(1600, 1200))
            big.save(path(f"orient-{o}-big.jpg"), quality=85, exif=ex)
            add(f"orient-{o}-big.jpg", QUAD, note + " (scaled decode with --target)")
    # HEIC/AVIF: rotation lives in irot/imir; EXIF orientation must NOT be applied twice.
    q.save(os.path.join(WORK, "q.png"))
    for angle in range(4):
        # irot ANGLE = ANGLE×90° anti-clockwise. Store the inverse so the display is the reference.
        s = q.rotate(-90 * angle, expand=True)  # clockwise storage
        s.save(os.path.join(WORK, f"irot{angle}.png"))
        tool(f"avif-irot{angle}.avif", ["avifenc", "--irot", str(angle), f"irot{angle}.png", path(f"avif-irot{angle}.avif")],
             QUAD, f"AVIF irot={angle}")
    for axis in (0, 1):
        s = q.transpose(T.FLIP_TOP_BOTTOM if axis == 0 else T.FLIP_LEFT_RIGHT)
        s.save(os.path.join(WORK, f"imir{axis}.png"))
        tool(f"avif-imir{axis}.avif", ["avifenc", "--imir", str(axis), f"imir{axis}.png", path(f"avif-imir{axis}.avif")],
             QUAD, f"AVIF imir={axis}")
    # HEIC with an EXIF orientation 6 but pixels stored upright (HEIF: irot wins, EXIF ignored).
    q.save(os.path.join(WORK, "q6.jpg"), quality=95, exif=exif_bytes(6))
    tool("heic-exif6-upright.heic", ["heif-enc", "-q", "90", "-o", path("heic-exif6-upright.heic"), "q6.jpg"],
         "any", "heif-enc may bake the EXIF rotation into irot; record what we show")
    # JPEG with two EXIF blocks / garbage EXIF / EXIF IFD loop.
    j = io.BytesIO()
    q.save(j, "JPEG", quality=92)
    data = j.getvalue()
    bad_exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\x00\x08"  # IFD1 offset loops to IFD0
    app1 = b"\xff\xe1" + struct.pack(">H", len(bad_exif) + 2) + bad_exif
    write("exif-ifd-loop.jpg", data[:2] + app1 + data[2:], "ok", "IFD chain points back to itself")
    trunc_exif = b"Exif\0\0II\x2a\0\x08\0\0\0\xff\xff"  # 65535 entries, none present
    app1 = b"\xff\xe1" + struct.pack(">H", len(trunc_exif) + 2) + trunc_exif
    write("exif-truncated.jpg", data[:2] + app1 + data[2:], QUAD, "IFD claims 65535 entries")


# --------------------------------------------------------------------------------------
def jpeg_variants():
    q = quad_image(64, 48)
    q.save(os.path.join(WORK, "q.ppm"))
    q.save(os.path.join(WORK, "q.png"))
    save(q.convert("CMYK"), "cmyk.jpg", QUAD, "Adobe CMYK (inverted)", quality=92, base=True)
    tool("ycck.jpg", ["convert", "q.png", "-colorspace", "CMYK", "-define", "jpeg:colorspace=5", path("ycck.jpg")],
         QUAD, "YCCK (Adobe transform 2)")
    tool("cmyk-im.jpg", ["convert", "q.png", "-colorspace", "CMYK", path("cmyk-im.jpg")], QUAD, "CMYK by ImageMagick")
    tool("progressive.jpg", ["cjpeg", "-progressive", "-outfile", path("progressive.jpg"), "q.ppm"], QUAD, base=True)
    tool("arithmetic.jpg", ["cjpeg", "-arithmetic", "-outfile", path("arithmetic.jpg"), "q.ppm"],
         "err;msg~arithmetic;msg~support", "arithmetic coding: a clear 'not supported' message")
    tool("arithmetic-progressive.jpg", ["cjpeg", "-arithmetic", "-progressive", "-outfile",
         path("arithmetic-progressive.jpg"), "q.ppm"], "any", "")
    tool("restart.jpg", ["cjpeg", "-restart", "1B", "-outfile", path("restart.jpg"), "q.ppm"], QUAD, "restart markers")
    tool("gray.jpg", ["cjpeg", "-grayscale", "-outfile", path("gray.jpg"), "q.ppm"], "ok")
    tool("s444.jpg", ["cjpeg", "-sample", "1x1", "-outfile", path("s444.jpg"), "q.ppm"], QUAD)
    tool("s411.jpg", ["cjpeg", "-sample", "4x1", "-outfile", path("s411.jpg"), "q.ppm"], QUAD)
    tool("rgb-jfif.jpg", ["cjpeg", "-rgb", "-outfile", path("rgb-jfif.jpg"), "q.ppm"], QUAD, "RGB colour space (no YCbCr)")
    tool("lossless-sof3.jpg", ["cjpeg", "-lossless", "1", "-outfile", path("lossless-sof3.jpg"), "q.ppm"],
         "any", "lossless JPEG (SOF3): libjpeg-turbo ≥ 3 only")
    tool("q12.jpg", ["cjpeg", "-precision", "12", "-outfile", path("q12.jpg"), "q.ppm"], "any", "12-bit JPEG")
    # 12-bit by hand is not possible without an encoder; JPEG with SOF1 marker (extended).
    j = io.BytesIO()
    q.save(j, "JPEG", quality=90)
    d = bytearray(j.getvalue())
    i = d.find(b"\xff\xc0")
    if i > 0:
        e = bytearray(d)
        e[i + 1] = 0xC1
        write("sof1-extended.jpg", bytes(e), QUAD, "baseline data under an SOF1 (extended) marker")
        e = bytearray(d)
        e[i + 4] = 12  # precision byte
        write("sof0-precision12.jpg", bytes(e), "err", "SOF0 claiming 12-bit precision")
        e = bytearray(d)
        e[i + 1] = 0xC3
        write("sof3-fake.jpg", bytes(e), "err", "Huffman data under a lossless SOF3 marker")
        e = bytearray(d)
        e[i + 9] = 9  # component count
        write("sof-components9.jpg", bytes(e), "err", "9 components")
        e = bytearray(d)
        e[i + 1] = 0xC9
        write("sof9-fake.jpg", bytes(e), "err;msg~arithmetic", "arithmetic SOF9 marker")
    write("jpeg-garbage-after-eoi.jpg", bytes(d) + os.urandom(5000), QUAD)
    write("jpeg-no-eoi.jpg", bytes(d[:-2]), QUAD)
    write("jpeg-double-soi.jpg", bytes(d[:2]) + bytes(d), "any")
    write("jpeg-only-soi.jpg", b"\xff\xd8\xff", "err")
    # MPO: two JPEGs back to back (camera stereo / iPhone depth).
    write("mpo-two-frames.jpg", bytes(d) + bytes(d), QUAD)
    # Big ICC split across many APP2 chunks, and a broken ICC chunk sequence.
    icc = os.path.join(WORK, "p3.icc")
    subprocess.run([PROBE, "icc", "p3", icc], check=False)
    if os.path.exists(icc):
        prof = open(icc, "rb").read()
        save(q, "icc-p3-tagged.jpg", "ok", quality=92, icc_profile=prof)
        icc_seg = b"ICC_PROFILE\0\x02\x01" + prof[: len(prof) // 2]  # chunk 1 of 2, second missing
        app2 = b"\xff\xe2" + struct.pack(">H", len(icc_seg) + 2) + icc_seg
        write("icc-missing-chunk.jpg", bytes(d[:2]) + app2 + bytes(d[2:]), QUAD, "ICC chunk 1 of 2 only")
        icc_seg = b"ICC_PROFILE\0\x01\x01" + prof[:100]
        app2 = b"\xff\xe2" + struct.pack(">H", len(icc_seg) + 2) + icc_seg
        write("icc-truncated.jpg", bytes(d[:2]) + app2 + bytes(d[2:]), QUAD, "ICC cut at 100 bytes")
        icc_seg = b"ICC_PROFILE\0\x01\x01" + os.urandom(3000)
        app2 = b"\xff\xe2" + struct.pack(">H", len(icc_seg) + 2) + icc_seg
        write("icc-random.jpg", bytes(d[:2]) + app2 + bytes(d[2:]), QUAD, "ICC = random bytes")
        bad = bytearray(prof)
        struct.pack_into(">I", bad, 0, 0xFFFFFFF0)  # header size lies
        icc_seg = b"ICC_PROFILE\0\x01\x01" + bytes(bad)
        app2 = b"\xff\xe2" + struct.pack(">H", len(icc_seg) + 2) + icc_seg
        write("icc-size-lies.jpg", bytes(d[:2]) + app2 + bytes(d[2:]), QUAD, "ICC header size = 4 GB")
        bad = bytearray(prof)
        struct.pack_into(">I", bad, 128, 0x7FFFFFFF)  # tag count
        icc_seg = b"ICC_PROFILE\0\x01\x01" + bytes(bad)
        app2 = b"\xff\xe2" + struct.pack(">H", len(icc_seg) + 2) + icc_seg
        write("icc-tagcount-lies.jpg", bytes(d[:2]) + app2 + bytes(d[2:]), QUAD, "ICC tag count = 2^31")


# --------------------------------------------------------------------------------------
def colour_profiles():
    for prof in ("p3", "adobe", "bt2020", "prophoto"):
        for ext in ("png", "jpg"):
            name = f"icc-{prof}.{ext}"
            r = subprocess.run([PROBE, "iccimg", prof, path(name)], capture_output=True)
            if r.returncode == 0:
                add(name, "rgb=200,100,50", f"sRGB (200,100,50) stored in {prof}, profile embedded")
    for prof, ext in (("gray22", "png"), ("gray10", "png"), ("gray10", "jpg")):
        name = f"icc-{prof}.{ext}"
        r = subprocess.run([PROBE, "iccimg", prof, path(name), "128", "128", "128"], capture_output=True)
        if r.returncode == 0:
            add(name, "rgb=128,128,128", f"sRGB grey 128 stored in {prof}, profile embedded")
    # PNG gAMA / cHRM / sRGB chunks without ICC.
    q = quad_image()
    raw = b"".join(b"\0" + q.tobytes()[y * 64 * 3:(y + 1) * 64 * 3] for y in range(48))
    ihdr = struct.pack(">IIBBBBB", 64, 48, 8, 2, 0, 0, 0)
    sig = b"\x89PNG\r\n\x1a\n"
    idat = chunk(b"IDAT", zlib.compress(raw))
    for g, label in ((100000, "gama-1.0"), (10000, "gama-0.1"), (0, "gama-0"), (45455, "gama-2.2")):
        write(f"png-{label}.png", sig + chunk(b"IHDR", ihdr) + chunk(b"gAMA", struct.pack(">I", g)) + idat + chunk(b"IEND", b""),
              "ok" if g else "ok", "gAMA chunk (ignored by Kinora: browsers honour it)")
    write("png-iccp-garbage.png", sig + chunk(b"IHDR", ihdr) + chunk(b"iCCP", b"x\0\0" + b"not zlib at all") + idat + chunk(b"IEND", b""),
          QUAD, "iCCP with invalid zlib")
    bomb = zlib.compress(b"\0" * (200 * 1024 * 1024), 9)
    write("png-iccp-bomb.png", sig + chunk(b"IHDR", ihdr) + chunk(b"iCCP", b"x\0\0" + bomb) + idat + chunk(b"IEND", b""),
          QUAD + ";maxms=3000", "iCCP decompresses to 200 MB")


# --------------------------------------------------------------------------------------
def png_variants():
    q = quad_image()
    save(q.convert("RGBA"), "png-rgba.png", QUAD)
    a16 = (np.asarray(q, np.uint16) * 257).astype(">u2")
    for mode, n in (("I;16B", 1),):
        pass
    save(q.convert("P", palette=Image.Palette.ADAPTIVE, colors=4), "png-palette.png", QUAD)
    pal = q.convert("P", palette=Image.Palette.ADAPTIVE, colors=4)
    pal.info["transparency"] = 0
    save(pal, "png-palette-trns.png", "ok", transparency=0)
    save(q.convert("L"), "png-gray.png", "ok")
    save(q.convert("LA"), "png-gray-alpha.png", "ok")
    save(q.convert("1"), "png-1bit.png", "ok")
    save(q, "png-rgb-trns.png", QUAD, transparency=(255, 255, 255))
    save(q, "png-interlaced.png", QUAD)
    tool("png-adam7.png", ["convert", os.path.join(WORK, "q.png") if os.path.exists(os.path.join(WORK, "q.png")) else "q.png",
                           "-interlace", "PNG", path("png-adam7.png")], QUAD, "Adam7 interlaced")
    tool("png-16bit.png", ["convert", "q.png", "-depth", "16", "PNG48:" + path("png-16bit.png")], QUAD, "16-bit RGB")
    tool("png-16bit-rgba.png", ["convert", "q.png", "-alpha", "on", "-depth", "16", "PNG64:" + path("png-16bit-rgba.png")], QUAD)
    tool("png-16bit-gray.png", ["convert", "q.png", "-colorspace", "gray", "-depth", "16", path("png-16bit-gray.png")], "ok")
    for bits in (2, 4):
        tool(f"png-gray{bits}.png", ["convert", "q.png", "-colorspace", "gray", "-depth", str(bits), path(f"png-gray{bits}.png")], "ok")
    # IHDR with an invalid bit depth / colour type, a missing IDAT, a CRC error.
    sig = b"\x89PNG\r\n\x1a\n"
    raw = b"".join(b"\0" + q.tobytes()[y * 192:(y + 1) * 192] for y in range(48))
    idat = chunk(b"IDAT", zlib.compress(raw))
    write("png-bitdepth-7.png", sig + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, 48, 7, 2, 0, 0, 0)) + idat + chunk(b"IEND", b""), "err")
    write("png-colortype-5.png", sig + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, 48, 8, 5, 0, 0, 0)) + idat + chunk(b"IEND", b""), "err")
    write("png-no-idat.png", sig + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, 48, 8, 2, 0, 0, 0)) + chunk(b"IEND", b""), "err")
    bad = bytearray(sig + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, 48, 8, 2, 0, 0, 0)) + idat + chunk(b"IEND", b""))
    bad[29] ^= 0xFF  # IHDR CRC
    write("png-bad-crc.png", bytes(bad), "any", "IHDR CRC mismatch")
    write("png-idat-short.png", sig + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, 48, 8, 2, 0, 0, 0))
          + chunk(b"IDAT", zlib.compress(raw[: len(raw) // 3])) + chunk(b"IEND", b""), "any", "IDAT has 1/3 of the rows")
    write("png-filter-type-9.png", sig + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, 48, 8, 2, 0, 0, 0))
          + chunk(b"IDAT", zlib.compress(b"".join(b"\x09" + q.tobytes()[y * 192:(y + 1) * 192] for y in range(48))))
          + chunk(b"IEND", b""), "err", "row filter 9")
    # Palette index beyond the palette.
    rawp = b"".join(b"\0" + bytes([200] * 64) for _ in range(48))
    write("png-palette-oob.png", sig + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, 48, 8, 3, 0, 0, 0))
          + chunk(b"PLTE", b"\xff\0\0\0\xff\0") + chunk(b"IDAT", zlib.compress(rawp)) + chunk(b"IEND", b""), "any", "indices past PLTE")


# --------------------------------------------------------------------------------------
def animations():
    frames = [quad_image(32, 24), quad_image(32, 24).transpose(T.ROTATE_180), quad_image(32, 24)]
    for label, ms in (("0ms", 0), ("1ms", 1), ("10ms", 10), ("20ms", 20), ("huge", 655350)):
        frames[0].save(path(f"gif-delay-{label}.gif"), save_all=True, append_images=frames[1:], duration=ms, loop=0)
        add(f"gif-delay-{label}.gif", "frames=3;" + QUAD, f"GIF frame delay {ms} ms")
        dur = max(ms, 1)
        frames[0].save(path(f"apng-delay-{label}.png"), save_all=True, append_images=frames[1:], duration=ms, loop=0)
        add(f"apng-delay-{label}.png", "frames=3;" + QUAD, f"APNG delay {ms} ms")
        frames[0].save(path(f"webp-delay-{label}.webp"), save_all=True, append_images=frames[1:], duration=dur if ms else 0,
                       loop=0, lossless=True)
        add(f"webp-delay-{label}.webp", "frames=3;" + QUAD, f"animated WebP delay {ms} ms")
    BASES.extend(["gif-delay-20ms.gif", "apng-delay-20ms.png", "webp-delay-20ms.webp"])
    # ICC-tagged animations: every frame must be converted like the first (judged on the
    # last frame's centre colour).
    icc = os.path.join(WORK, "p3.icc")
    if subprocess.run([PROBE, "icc", "p3", icc], capture_output=True).returncode == 0:
        prof = open(icc, "rb").read()
        p3 = [Image.new("RGB", (16, 16), (187, 105, 62)) for _ in range(3)]  # sRGB (200,100,50) in P3
        for i, f in enumerate(p3):
            f.putpixel((0, 0), (i * 100, 0, 0))  # frames must differ, or Pillow merges them
        for ext, kw in (("png", {}), ("webp", {"lossless": True})):
            p3[0].save(path(f"anim-icc-p3.{ext}"), save_all=True, append_images=p3[1:], duration=100, loop=0,
                       icc_profile=prof, **kw)
            add(f"anim-icc-p3.{ext}", "rgb=200,100,50;last=200,100,50", "animated + P3 ICC: all frames converted")
    # Thousands of frames.
    many = [Image.new("RGB", (16, 16), (i % 256, (i * 7) % 256, 0)) for i in range(5000)]
    many[0].save(path("gif-5000-frames.gif"), save_all=True, append_images=many[1:], duration=20, loop=0)
    add("gif-5000-frames.gif", "frames>=2000;maxms=8000", "5000 frames (capped at 2000)")
    many[0].save(path("apng-3000-frames.png"), save_all=True, append_images=many[1:3000], duration=20, loop=0)
    add("apng-3000-frames.png", "frames>=2000;maxms=8000", "3000 frames")
    many[0].save(path("webp-3000-frames.webp"), save_all=True, append_images=many[1:3000], duration=20, loop=0, lossless=True)
    add("webp-3000-frames.webp", "frames>=2000;maxms=8000", "3000 frames")
    # Big canvas × many frames: memory cap must stop it.
    big = [Image.new("RGB", (2000, 2000), (i * 40 % 256, 0, 0)) for i in range(2)]
    big[0].save(path("gif-big-canvas-frames.gif"), save_all=True, append_images=big[1:] * 300, duration=50, loop=0)
    add("gif-big-canvas-frames.gif", "ok;maxms=10000", "2000×2000 × 301 frames = 4.8 GB of RGBA")
    # GIF logical screen 65535×65535 with a 1×1 frame.
    g = io.BytesIO()
    Image.new("P", (1, 1)).save(g, "GIF")
    gd = bytearray(g.getvalue())
    struct.pack_into("<HH", gd, 6, 65535, 65535)
    write("gif-screen-65535.gif", bytes(gd), "any;maxms=5000", "logical screen 65535² with a 1×1 frame")
    # GIF frame placed outside the logical screen.
    gd = bytearray(g.getvalue())
    j = gd.find(b"\x2c")
    if j > 0:
        struct.pack_into("<HH", gd, j + 1, 60000, 60000)
        write("gif-frame-outside.gif", bytes(gd), "any", "image descriptor at (60000, 60000)")
    write("gif-header-only.gif", b"GIF89a\x10\x00\x10\x00\x00\x00\x00;", "err")
    # APNG whose second frame lies outside the canvas (fcTL x_offset huge).
    frames[0].save(path("apng-tmp.png"), save_all=True, append_images=frames[1:], duration=50)
    d = bytearray(open(path("apng-tmp.png"), "rb").read())
    os.remove(path("apng-tmp.png"))
    idx = [i for i in range(len(d)) if d[i:i + 4] == b"fcTL"]
    if len(idx) >= 2:
        k = idx[1]
        struct.pack_into(">I", d, k + 4 + 12, 100000)  # x_offset
        crc = zlib.crc32(bytes(d[k:k + 4 + 26])) & 0xFFFFFFFF
        struct.pack_into(">I", d, k + 4 + 26, crc)
        write("apng-frame-outside.png", bytes(d), "ok", "fcTL x_offset = 100000 (first frame still shows)")
    # APNG delay denominator 0 (means 1/100 s per the spec).
    frames[0].save(path("apng-tmp.png"), save_all=True, append_images=frames[1:], duration=50)
    d = bytearray(open(path("apng-tmp.png"), "rb").read())
    os.remove(path("apng-tmp.png"))
    for k in [i for i in range(len(d)) if d[i:i + 4] == b"fcTL"]:
        struct.pack_into(">HH", d, k + 4 + 20, 5, 0)
        crc = zlib.crc32(bytes(d[k:k + 4 + 26])) & 0xFFFFFFFF
        struct.pack_into(">I", d, k + 4 + 26, crc)
    write("apng-delay-den0.png", bytes(d), "frames=3", "delay 5/0 → 5/100 s per APNG spec")
    # WebP VP8X canvas 16384² with one tiny frame (animated).
    tool("webp-anim-img2webp.webp", ["img2webp", "-loop", "0", "-d", "0", os.path.join(WORK, "q.png"),
                                     os.path.join(WORK, "q.png"), "-o", path("webp-anim-img2webp.webp")], "any", "img2webp -d 0")
    # Animated AVIF / JXL.
    for i, f in enumerate(frames):
        f.save(os.path.join(WORK, f"f{i}.png"))
    tool("avif-animated.avif", ["avifenc", "--fps", "5", "f0.png", "f1.png", "f2.png", path("avif-animated.avif")],
         "err;msg~animation", "animated AVIF (avis): clear 'not supported' message, not 'damaged'")
    frames[0].save(os.path.join(WORK, "anim.gif"), save_all=True, append_images=frames[1:], duration=200, loop=0)
    tool("jxl-animated.jxl", ["cjxl", "--quiet", "anim.gif", path("jxl-animated.jxl")], "ok;" + QUAD,
         "animated JXL (at least first frame)")


# --------------------------------------------------------------------------------------
def png_bytes(w, h, color_type=2, depth=8, idat=None):
    sig = b"\x89PNG\r\n\x1a\n"
    ihdr = chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, depth, color_type, 0, 0, 0))
    if idat is None:
        idat = zlib.compress(b"\0" * 64)
    return sig + ihdr + chunk(b"IDAT", idat) + chunk(b"IEND", b"")


def zero_and_huge():
    for w, h, label in ((0, 0, "0x0"), (0, 10, "0x10"), (65535, 65535, "65535"), (100000, 100000, "100000"),
                        (2**31 - 1, 2**31 - 1, "2^31"), (1, 2**31 - 1, "1x2^31"), (2**32 - 1, 1, "2^32x1")):
        write(f"png-claims-{label}.png", png_bytes(w, h), "err;maxms=2000", f"PNG IHDR {w}×{h}, tiny IDAT")
    # GIF
    for w, h, label in ((0, 0, "0x0"), (65535, 65535, "65535")):
        g = bytearray(b"GIF89a" + struct.pack("<HH", w, h) + b"\x00\x00\x00" + b"\x2c" + struct.pack("<HHHH", 0, 0, w, h)
                      + b"\x00\x02\x02\x4c\x01\x00\x3b")
        write(f"gif-claims-{label}.gif", bytes(g), "err;maxms=3000", f"GIF frame {w}×{h}")
    # BMP
    def bmp(w, h, bpp=24, comp=0, data=b"\0" * 64):
        hdr = struct.pack("<IiiHHIIiiII", 40, w, h, 1, bpp, comp, len(data), 2835, 2835, 0, 0)
        return b"BM" + struct.pack("<IHHI", 14 + 40 + len(data), 0, 0, 54) + hdr + data
    for w, h, label in ((0, 0, "0x0"), (65535, 65535, "65535"), (2**31 - 1, 1, "2^31x1"), (1, -(2**31 - 1), "negative-2^31"),
                        (-5, 5, "negative-width"), (100000, 100000, "100000")):
        write(f"bmp-claims-{label}.bmp", bmp(w, h), "err;maxms=2000", f"BMP {w}×{h}")
    write("bmp-bpp-0.bmp", bmp(4, 4, bpp=0), "err")
    write("bmp-bpp-7.bmp", bmp(4, 4, bpp=7), "err")
    write("bmp-rle8-overrun.bmp", bmp(4, 4, bpp=8, comp=1, data=b"\0" * 1024 + b"\xff\x01" * 400), "any", "RLE8 run longer than the image")
    write("bmp-rle4-overrun.bmp", bmp(4, 4, bpp=4, comp=2, data=b"\0" * 64 + b"\xff\x11" * 400), "any")
    write("bmp-header-only.bmp", b"BM" + b"\0" * 12, "err")
    # JPEG SOF claiming huge sizes.
    j = io.BytesIO()
    quad_image(16, 16).save(j, "JPEG")
    d = j.getvalue()
    i = d.find(b"\xff\xc0")
    for w, h, label in ((0, 0, "0x0"), (65535, 65535, "65535"), (65500, 1, "65500x1"), (1, 65500, "1x65500")):
        e = bytearray(d)
        struct.pack_into(">HH", e, i + 5, h, w)
        write(f"jpeg-claims-{label}.jpg", bytes(e), "err;maxms=3000" if w * h > 10**6 or w * h == 0 else "any;maxms=3000",
              f"SOF0 {w}×{h} on a 16×16 scan")
    # TIFF: tags claiming huge sizes.
    t = io.BytesIO()
    quad_image(16, 16).save(t, "TIFF")
    td = t.getvalue()
    for w, h, label in ((0, 0, "0x0"), (65535, 65535, "65535"), (2**32 - 1, 2**32 - 1, "2^32")):
        e = bytearray(td)
        # Patch ImageWidth (256) / ImageLength (257) entries in IFD0 (little endian).
        off = struct.unpack_from("<I", e, 4)[0]
        n = struct.unpack_from("<H", e, off)[0]
        for k in range(n):
            p = off + 2 + 12 * k
            tag, typ = struct.unpack_from("<HH", e, p)
            if tag in (256, 257):
                struct.pack_into("<HHII", e, p, tag, 4, 1, w if tag == 256 else h)
        write(f"tiff-claims-{label}.tiff", bytes(e), "err;maxms=2000", f"TIFF {w}×{h}")
    # QOI
    for w, h, label in ((0, 0, "0x0"), (2**32 - 1, 2**32 - 1, "2^32"), (65535, 65535, "65535")):
        write(f"qoi-claims-{label}.qoi", b"qoif" + struct.pack(">IIBB", w, h, 4, 0) + b"\0" * 7 + b"\1", "err;maxms=2000")
    write("qoi-channels-9.qoi", b"qoif" + struct.pack(">IIBB", 1, 1, 9, 0) + b"\xfe\1\2\3" + b"\0" * 7 + b"\1", "err")
    # PNM
    write("pnm-claims-0x0.ppm", b"P6\n0 0\n255\n", "err")
    write("pnm-claims-65535.ppm", b"P6\n65535 65535\n255\n" + b"\0" * 100, "err;maxms=2000")
    write("pnm-claims-2^32.ppm", b"P6\n4294967295 4294967295\n255\n\0", "err")
    write("pnm-claims-overflow.ppm", b"P6\n99999999999999999999 1\n255\n\0", "err")
    write("pnm-maxval-0.ppm", b"P6\n1 1\n0\n\0\0\0", "err")
    write("pnm-maxval-65535.ppm", b"P6\n2 1\n65535\n" + b"\xff\xff\0\0\0\0" + b"\0\0\0\0\xff\xff", "ok")
    write("pnm-maxval-70000.ppm", b"P6\n1 1\n70000\n\0\0\0\0\0\0", "err")
    write("pnm-ascii.ppm", b"P3\n# comment\n2 1\n255\n255 0 0  0 255 0\n", "ok")
    write("pnm-ascii-huge-number.pgm", b"P2\n1 1\n255\n9999999999999999\n", "err")
    write("pnm-comments.pgm", b"P5\n#a\n#b\n2#c\n#d\n1\n255\n\x10\x20", "any")
    write("pam-graya.pam", b"P7\nWIDTH 2\nHEIGHT 1\nDEPTH 2\nMAXVAL 255\nTUPLTYPE GRAYSCALE_ALPHA\nENDHDR\n\x80\xff\x80\x00", "ok")
    write("pam-depth-0.pam", b"P7\nWIDTH 2\nHEIGHT 1\nDEPTH 0\nMAXVAL 255\nENDHDR\n", "err")
    write("pam-no-endhdr.pam", b"P7\nWIDTH 2\nHEIGHT 1\nDEPTH 3\nMAXVAL 255\n" + b"\0" * 6, "err")
    write("pbm-ascii-short.pbm", b"P1\n100 100\n1 0 1", "err")
    # TGA
    def tga(w, h, itype=2, bpp=24, desc=0, data=b"\0" * 64, idlen=0, cmap=(0, 0, 0)):
        return struct.pack("<BBBHHBHHHHBB", idlen, 1 if cmap[1] else 0, itype, cmap[0], cmap[1], cmap[2], 0, 0, w, h, bpp, desc) + b"I" * idlen + data
    for w, h, label in ((0, 0, "0x0"), (65535, 65535, "65535")):
        write(f"tga-claims-{label}.tga", tga(w, h), "err;maxms=2000")
    write("tga-rle-overrun.tga", tga(4, 4, itype=10, data=b"\xff\x01\x02\x03" * 200), "any", "RLE packets past the end")
    write("tga-bpp-7.tga", tga(4, 4, bpp=7), "err")
    write("tga-cmap-huge.tga", tga(4, 4, itype=1, bpp=8, cmap=(0, 65535, 24)), "err", "colour map 65535 entries, no data")
    write("tga-idlen-255.tga", tga(2, 2, idlen=255, data=b"\0" * 12), "ok")
    # Top-left origin TGA must not be flipped.
    q = quad_image()
    raw = bytes(np.asarray(q)[:, :, ::-1].tobytes())  # BGR, top-to-bottom
    write("tga-origin-top-left.tga", tga(64, 48, desc=0x20, data=raw), QUAD, "descriptor bit 5 = top-left origin")
    raw = bytes(np.asarray(q.transpose(T.FLIP_TOP_BOTTOM))[:, :, ::-1].tobytes())
    write("tga-origin-bottom-left.tga", tga(64, 48, desc=0x00, data=raw), QUAD, "bottom-left origin (default)")
    raw = bytes(np.asarray(q.transpose(T.FLIP_LEFT_RIGHT))[:, :, ::-1].tobytes())
    write("tga-origin-top-right.tga", tga(64, 48, desc=0x30, data=raw), QUAD, "right-to-left (bit 4)")
    # DDS
    def dds(w, h, fourcc=b"DXT1", flags=0x4, mips=0, data=b"\0" * 64):
        hdr = bytearray(124)
        struct.pack_into("<IIIIIII", hdr, 0, 124, 0x1007 | 0x20000 * (mips > 0), h, w, 0, 0, mips)
        struct.pack_into("<II4s", hdr, 72, 32, flags, fourcc)
        return b"DDS " + bytes(hdr) + data
    for w, h, label in ((0, 0, "0x0"), (65535, 65535, "65535"), (2**31, 2**31, "2^31")):
        write(f"dds-claims-{label}.dds", dds(w, h), "err;maxms=2000")
    write("dds-mips-255.dds", dds(4, 4, mips=255, data=b"\0" * 8), "any")
    write("dds-fourcc-unknown.dds", dds(4, 4, fourcc=b"ZZZZ"), "err")
    write("dds-dx10-unsupported.dds", dds(4, 4, fourcc=b"DX10", data=struct.pack("<IIIII", 98, 3, 0, 1, 0) + b"\0" * 64),
          "err;msg~support", "DX10 header, BC7 (format 98)")
    write("dds-odd-size.dds", dds(5, 3, data=b"\0" * 32), "any", "DXT1 5×3 (not a multiple of 4)")
    # HDR (Radiance)
    write("hdr-claims-65535.hdr", b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 65535 +X 65535\n" + b"\0" * 100, "err;maxms=3000")
    write("hdr-claims-0.hdr", b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 0 +X 0\n", "err")
    write("hdr-bad-axes.hdr", b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n+X 2 -Y 2\n" + b"\x80\x80\x80\x80" * 4, "any")
    write("hdr-endless-header.hdr", b"#?RADIANCE\n" + b"A" * 2_000_000, "err;maxms=3000", "2 MB header line, no newline")
    # SVG sizes
    write("svg-zero.svg", b'<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0"/>', "err")
    write("svg-huge.svg", b'<svg xmlns="http://www.w3.org/2000/svg" width="1e9" height="1e9"><rect width="1e9" height="1e9" fill="red"/></svg>',
          "ok;maxms=5000", "1e9 × 1e9 user units (capped at 8192)")
    write("svg-huge-viewbox.svg", b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1e30 1e30"><circle r="1e29" cx="5e29" cy="5e29"/></svg>',
          "any;maxms=5000")
    write("svg-thin.svg", b'<svg xmlns="http://www.w3.org/2000/svg" width="100000" height="1"><rect width="100000" height="1" fill="red"/></svg>',
          "ok;maxms=3000", "100000 × 1")
    write("svg-negative.svg", b'<svg xmlns="http://www.w3.org/2000/svg" width="-10" height="-10"/>', "any")
    write("svg-nan.svg", b'<svg xmlns="http://www.w3.org/2000/svg" width="NaN" height="inf" viewBox="0 0 NaN 1"/>', "any")


# --------------------------------------------------------------------------------------
def bombs():
    # PNG: 30000×30000 gray, all zero → 900 MB raw, 3.6 GB RGBA; rejected by size.
    def zero_rows(w, h, bpp_bytes):
        c = zlib.compressobj(9)
        row = b"\0" * (1 + w * bpp_bytes)
        out = []
        for _ in range(h):
            out.append(c.compress(row))
        out.append(c.flush())
        return b"".join(out)
    write("bomb-png-30000.png", png_bytes(30000, 30000, 0, 8, zero_rows(30000, 30000, 1)), "err;maxms=3000",
          "30000² gray zeros (900 KB file, 3.6 GB RGBA)")
    write("bomb-png-16000.png", png_bytes(16000, 16000, 0, 8, zero_rows(16000, 16000, 1)), "any;maxms=10000",
          "16000² gray zeros: 1 GB RGBA, fits 1.5 GB default; must not take forever")
    write("bomb-png-16000-rgba16.png", png_bytes(16000, 16000, 6, 16, zero_rows(16000, 16000, 8)), "any;maxms=10000",
          "16000² RGBA16: 2 GB of 16-bit samples behind a 1 GB RGBA8 check")
    write("bomb-png-8000-1bit.png", png_bytes(19000, 19000, 0, 1, zero_rows(19000 // 8 + 1, 19000, 1)), "any;maxms=10000",
          "19000² 1-bit: tiny file, 1.4 GB RGBA")
    # A PNG whose IDAT stream never ends (data after the image) — zlib trailing garbage.
    write("bomb-png-zlib-trailing.png", png_bytes(64, 48, 2, 8, zero_rows(64, 48, 3) + zlib.compress(b"\0" * 50_000_000)),
          "any;maxms=3000", "50 MB of extra zlib data after the rows")
    # TIFF deflate bomb (PIL writes a real 20000×20000 zero image).
    Image.new("L", (20000, 20000)).save(path("bomb-tiff-20000.tiff"), compression="tiff_adobe_deflate")
    add("bomb-tiff-20000.tiff", "any;maxms=10000", "20000² gray deflate zeros, 1.6 GB RGBA (over the 1.5 GB default)")
    Image.new("L", (15000, 15000)).save(path("bomb-tiff-15000.tiff"), compression="tiff_adobe_deflate")
    add("bomb-tiff-15000.tiff", "any;maxms=10000", "15000² gray deflate zeros, 900 MB RGBA")
    # GIF bomb: 10000×10000 single frame, LZW of zeros.
    Image.new("P", (10000, 10000)).save(path("bomb-gif-10000.gif"))
    add("bomb-gif-10000.gif", "any;maxms=10000", "10000² GIF, 400 MB RGBA")
    # WebP lossless 16383² constant colour.
    try:
        Image.new("RGB", (16383, 16383), (10, 20, 30)).save(path("bomb-webp-16383.webp"), lossless=True, method=0)
        add("bomb-webp-16383.webp", "any;maxms=10000", "16383² lossless WebP, 1 GB RGBA")
    except Exception as e:  # noqa: BLE001
        SKIPPED.append(f"bomb-webp-16383.webp: {e}")
    # JPEG: 20000×20000 flat grey (a few hundred KB, ~1.6 GB RGBA).
    Image.new("L", (20000, 20000), 128).save(path("bomb-jpeg-20000-gray.jpg"), quality=50)
    add("bomb-jpeg-20000-gray.jpg", "ok;maxms=10000", "20000² flat grey: reduced decode expected, not 'damaged'")
    Image.new("RGB", (12000, 9000), (128, 128, 128)).save(path("flat-jpeg-12000x9000.jpg"), quality=90)
    add("flat-jpeg-12000x9000.jpg", "ok;maxms=10000", "legit flat 108 Mpx JPEG (scanner-like white page)")
    tool("flat-jpeg-progressive.jpg", ["jpegtran", "-progressive", "-outfile", path("flat-jpeg-progressive.jpg"),
                                       path("flat-jpeg-12000x9000.jpg")], "ok;maxms=10000",
         "same, progressive: EOB runs make it tiny; must not be called 'damaged'")
    # EXR with a huge data window (header patch).
    exr = path("basic.exr")
    if os.path.exists(exr):
        d = bytearray(open(exr, "rb").read())
        k = d.find(b"dataWindow\0box2i\0")
        if k > 0:
            p = k + len(b"dataWindow\0box2i\0") + 4
            e = bytearray(d)
            struct.pack_into("<iiii", e, p, 0, 0, 2**30, 2**30)
            write("exr-datawindow-2^30.exr", bytes(e), "err;maxms=2000", "dataWindow 2^30 × 2^30")
            e = bytearray(d)
            struct.pack_into("<iiii", e, p, 0, 0, -5, -5)
            write("exr-datawindow-negative.exr", bytes(e), "err", "dataWindow max < min")
            e = bytearray(d)
            struct.pack_into("<iiii", e, p, -2**31, -2**31, 2**31 - 1, 2**31 - 1)
            write("exr-datawindow-full-i32.exr", bytes(e), "err;maxms=2000", "dataWindow spans all of i32")
            e = bytearray(d)
            struct.pack_into("<iiii", e, p, 0, 0, 16000, 16000)
            write("exr-datawindow-16000.exr", bytes(e), "err;maxms=5000", "16001² EXR but data for 64×48")
    # EXR with NaN / Inf / negative values: build a float image through PIL? No EXR writer;
    # the probe writes linear EXR from a PNG, so craft values via an HDR file instead.
    # Radiance RGBE: exponent 255 → huge values, 0 → black.
    hdr = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 2\n" + bytes([255, 255, 255, 255, 128, 0, 0, 129, 0, 0, 0, 0, 1, 1, 1, 1])
    write("hdr-extreme-exponents.hdr", hdr, "ok", "RGBE exponents 255 / 129 / 0 / 1")
    # SVGZ bomb: 1 GB of whitespace gzip-compressed (~1 MB).
    c = zlib.compressobj(9, zlib.DEFLATED, 31)
    head = b'<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><!--'
    parts = [c.compress(head)]
    chunk_ = b" " * (1 << 20)
    for _ in range(1024):
        parts.append(c.compress(chunk_))
    parts.append(c.compress(b"--></svg>"))
    parts.append(c.flush())
    write("bomb-svgz-1gb.svgz", b"".join(parts), "err;maxms=5000", "svgz that inflates to 1 GB (capped at 128 MB)")
    write("svg-ext-dev-zero.svg", b'<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="red"/>'
          b'<image href="/dev/zero" width="8" height="8"/></svg>', "rgb=255,0,0;maxms=3000", "image href=/dev/zero must not be read")


# --------------------------------------------------------------------------------------
def svg_hostile():
    canary = os.path.join(WORK, "svg-canary.png")
    Image.new("RGB", (8, 8), (0, 255, 0)).save(canary)
    canary_svg = os.path.join(WORK, "svg-canary.svg")
    open(canary_svg, "w").write('<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="lime"/></svg>')
    port = int(os.environ.get("QA_HTTP_PORT", "18733"))
    head = '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="64" height="48">'
    red_bg = '<rect width="64" height="48" fill="red"/>'
    tail = "</svg>"
    # If any external reference loads, the centre turns green: the test wants it to stay red.
    cases = {
        "svg-ext-file-abs.svg": f'<image href="{canary}" width="64" height="48"/>',
        "svg-ext-file-url.svg": f'<image href="file://{canary}" width="64" height="48"/>',
        "svg-ext-xlink.svg": f'<image xlink:href="{canary}" width="64" height="48"/>',
        "svg-ext-svg.svg": f'<image href="{canary_svg}" width="64" height="48"/>',
        "svg-ext-relative.svg": '<image href="../work/svg-canary.png" width="64" height="48"/>',
        "svg-ext-http.svg": f'<image href="http://127.0.0.1:{port}/canary.png" width="64" height="48"/>',
        "svg-ext-https.svg": f'<image href="https://127.0.0.1:{port}/canary.png" width="64" height="48"/>',
        "svg-ext-css-import.svg": f'<style>@import url(http://127.0.0.1:{port}/x.css);</style>',
        "svg-ext-css-url.svg": f'<style>rect.c {{ fill: url(http://127.0.0.1:{port}/p.svg#g) }}</style><rect class="c" width="1" height="1"/>',
        "svg-ext-use.svg": f'<use href="{canary_svg}#x"/><use href="http://127.0.0.1:{port}/u.svg#x"/>',
        "svg-ext-font.svg": f'<style>@font-face {{ font-family: X; src: url(http://127.0.0.1:{port}/f.ttf) }}</style><text font-family="X" y="20">hi</text>',
        "svg-ext-feimage.svg": f'<filter id="f"><feImage href="{canary}"/></filter><rect width="64" height="48" filter="url(#f)"/>',
        "svg-script.svg": '<script>while(true){}</script><script href="http://127.0.0.1/evil.js"/>',
        "svg-foreignobject.svg": '<foreignObject width="64" height="48"><iframe xmlns="http://www.w3.org/1999/xhtml" src="file:///etc/passwd"/></foreignObject>',
    }
    for name, body in cases.items():
        write(name, (head + red_bg + body + tail).encode(), "rgb=255,0,0", "external reference must NOT load (centre stays red)")
    # Self reference (recursion through <image>).
    write("svg-self-image.svg", (head + red_bg + '<image href="svg-self-image.svg" width="64" height="48"/>' + tail).encode(),
          "rgb=255,0,0;maxms=3000", "image href to itself")
    # XML entity attacks.
    write("svg-xxe.svg", (f'<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY x SYSTEM "file:///etc/passwd">]>{head}{red_bg}<text y="20">&x;</text>{tail}').encode(),
          "any", "external entity")
    lol = '<!ENTITY a0 "lollollollollollollollollollol">' + "".join(
        f'<!ENTITY a{i} "{("&a%d;" % (i - 1)) * 10}">' for i in range(1, 10))
    write("svg-billion-laughs.svg", (f'<?xml version="1.0"?><!DOCTYPE svg [{lol}]>{head}<text y="20">&a9;</text>{tail}').encode(),
          "any;maxms=3000", "billion laughs")
    # Deep nesting, many elements, expensive filters.
    write("svg-deep-nesting.svg", (head + "<g>" * 100000 + red_bg + "</g>" * 100000 + tail).encode(), "any;maxms=5000", "100 000 nested <g>")
    write("svg-deep-use.svg", (head + '<defs><rect id="u0" width="1" height="1"/>' + "".join(
        f'<g id="u{i}"><use href="#u{i-1}"/><use href="#u{i-1}"/></g>' for i in range(1, 40)) + '</defs><use href="#u39"/>' + tail).encode(),
        "any;maxms=5000", "exponential <use> fan-out (2^39)")
    write("svg-use-cycle.svg", (head + '<g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g>' + tail).encode(), "any;maxms=3000")
    write("svg-many-rects.svg", (head + "".join(f'<rect x="{i % 64}" y="{i % 48}" width="1" height="1"/>' for i in range(200000)) + tail).encode(),
          "ok;maxms=8000", "200 000 rects")
    write("svg-huge-blur.svg", ('<svg xmlns="http://www.w3.org/2000/svg" width="4000" height="4000"><filter id="f" x="-10" y="-10" width="20" height="20">'
                                '<feGaussianBlur stdDeviation="100000"/></filter><rect width="4000" height="4000" fill="red" filter="url(#f)"/></svg>').encode(),
          "any;maxms=10000", "blur σ=100000 on a 4000² canvas, filter region ×20")
    write("svg-filter-chain.svg", ('<svg xmlns="http://www.w3.org/2000/svg" width="2000" height="2000"><filter id="f">' +
                                   '<feMorphology radius="500"/>' * 50 + '</filter><rect width="2000" height="2000" filter="url(#f)"/></svg>').encode(),
          "any;maxms=10000", "50 × feMorphology radius 500")
    write("svg-pattern-recursion.svg", (head + '<pattern id="p" width="1" height="1" patternUnits="userSpaceOnUse"><rect width="1" height="1" fill="url(#p)"/></pattern>'
                                        '<rect width="64" height="48" fill="url(#p)"/>' + tail).encode(), "any;maxms=3000")
    write("svg-tiny-pattern.svg", (head + '<pattern id="p" width="0.0001" height="0.0001" patternUnits="userSpaceOnUse"><rect width="0.00005" height="0.00005"/></pattern>'
                                   '<rect width="64" height="48" fill="url(#p)"/>' + tail).encode(), "any;maxms=5000", "pattern tile 1e-4")
    write("svg-text.svg", (head + red_bg + '<text x="2" y="30" font-size="20">Kinora ÄÖÜ 日本</text>' + tail).encode(), "ok;maxms=8000",
          "text: loads system fonts")
    write("svg-not-xml.svg", b"<svg this is not xml", "err")
    write("svg-utf16.svg", ('\ufeff' + head + red_bg + tail).encode("utf-16"), "any", "UTF-16 with BOM")
    write("svg-html-named.svg", b"<html><body>hi</body></html>", "err")
    write("svg-huge-path.svg", (head + '<path d="M0 0' + " L1 1 L2 0" * 500000 + '"/>' + tail).encode(), "any;maxms=8000", "1M path segments")
    write("svg-svgz-not-gzip.svgz", b"\x1f\x8b" + os.urandom(500), "err")


# --------------------------------------------------------------------------------------
def heif_avif_jxl():
    q = quad_image(64, 48)
    q.save(os.path.join(WORK, "q.png"))
    q.convert("RGBA").save(os.path.join(WORK, "qa.png"))
    a = np.asarray(q.convert("RGBA")).copy()
    a[:, :, 3] = np.linspace(0, 255, 64, dtype=np.uint8)[None, :]
    Image.fromarray(a, "RGBA").save(os.path.join(WORK, "alpha.png"))
    tool("heic-alpha.heic", ["heif-enc", "-q", "90", "-o", path("heic-alpha.heic"), "alpha.png"], "ok", "HEIC with alpha")
    tool("heic-10bit.heic", ["heif-enc", "-b", "10", "-q", "90", "-o", path("heic-10bit.heic"),
                             "q16.png"] if False else ["true"], "any")
    tool("heic-lossless.heic", ["heif-enc", "-L", "-o", path("heic-lossless.heic"), "q.png"], QUAD, "lossless HEVC")
    tool("heic-avc-4k.heic", ["heif-enc", "-q", "50", "-o", path("heic-avc-4k.heic"), "q.png"], QUAD)
    big = quad_image(4096, 3072)
    big.save(os.path.join(WORK, "big.png"))
    tool("heic-big.heic", ["heif-enc", "-q", "40", "-o", path("heic-big.heic"), "big.png"], QUAD, "4096×3072 (grid in recent libheif)")
    q16 = os.path.join(WORK, "q16.png")
    subprocess.run(["convert", "q.png", "-depth", "16", "PNG48:" + q16], cwd=WORK, check=False)
    tool("heic-10bit-real.heic", ["heif-enc", "-b", "10", "-q", "90", "-o", path("heic-10bit-real.heic"), "q16.png"], QUAD, "10-bit HEVC")
    tool("heic-12bit.heic", ["heif-enc", "-b", "12", "-q", "90", "-o", path("heic-12bit.heic"), "q16.png"], "any", "12-bit HEVC")
    tool("heic-thumb.heic", ["heif-enc", "-t", "32", "-q", "90", "-o", path("heic-thumb.heic"), "q.png"], QUAD, "with thumbnail")
    # ispe patched to huge.
    for src, dst in (("basic.heic", "heic-ispe-65535.heic"), ("basic.avif", "avif-ispe-65535.avif")):
        if os.path.exists(path(src)):
            d = bytearray(open(path(src), "rb").read())
            k = d.find(b"ispe")
            if k > 0:
                struct.pack_into(">II", d, k + 8, 65535, 65535)
                write(dst, bytes(d), ("err" if dst.endswith(".avif") else "any") + ";maxms=5000",
                      "ispe claims 65535² (bitstream is 64×48)")
                struct.pack_into(">II", d, k + 8, 0, 0)
                write(dst.replace("65535", "0"), bytes(d), "any", "ispe claims 0×0 (decoders may trust the bitstream)")
    # AVIF depths / HDR / alpha / grid / monochrome.
    tool("avif-10bit.avif", ["avifenc", "-d", "10", "q16.png", path("avif-10bit.avif")], QUAD)
    tool("avif-12bit.avif", ["avifenc", "-d", "12", "q16.png", path("avif-12bit.avif")], QUAD)
    tool("avif-alpha.avif", ["avifenc", "alpha.png", path("avif-alpha.avif")], "ok", "alpha gradient")
    tool("avif-premul.avif", ["avifenc", "--premultiply", "alpha.png", path("avif-premul.avif")], "any", "premultiplied alpha")
    tool("avif-yuv444.avif", ["avifenc", "-y", "444", "q.png", path("avif-yuv444.avif")], QUAD)
    tool("avif-yuv400.avif", ["avifenc", "-y", "400", "q.png", path("avif-yuv400.avif")], "ok", "monochrome")
    tool("avif-grid.avif", ["avifenc", "-g", "2x2", "q.png", path("avif-grid.avif")], QUAD, "2×2 grid")
    tool("avif-pq-bt2020.avif", ["avifenc", "-d", "10", "--cicp", "9/16/9", "q16.png", path("avif-pq-bt2020.avif")],
         "any", "HDR: BT.2020 + PQ (needs tone mapping to look right)")
    tool("avif-hlg.avif", ["avifenc", "-d", "10", "--cicp", "9/18/9", "q16.png", path("avif-hlg.avif")], "any", "HDR: HLG")
    tool("avif-limited-range.avif", ["avifenc", "-r", "limited", "q.png", path("avif-limited-range.avif")], QUAD)
    tool("avif-identity-matrix.avif", ["avifenc", "-y", "444", "--cicp", "1/13/0", "q.png", path("avif-identity-matrix.avif")], QUAD,
         "matrix coefficients 0 (GBR)")
    icc = os.path.join(WORK, "p3.icc")
    if os.path.exists(icc):
        tool("avif-icc-p3.avif", ["avifenc", "--icc", icc, "q.png", path("avif-icc-p3.avif")], "ok", "ICC (P3) in colr box")
        tool("heic-icc-p3.heic", ["heif-enc", "-q", "90", "-o", path("heic-icc-p3.heic"), os.path.join(WORK, "p3-pic.png")]
             if os.path.exists(os.path.join(WORK, "p3-pic.png")) else ["true"], "any")
    # P3 picture with embedded ICC → HEIC / AVIF / JXL (should come back as the sRGB colour).
    r = subprocess.run([PROBE, "iccimg", "p3", os.path.join(WORK, "p3-pic.png")], capture_output=True)
    if r.returncode == 0:
        tool("heic-p3-icc.heic", ["heif-enc", "-q", "95", "-o", path("heic-p3-icc.heic"), "p3-pic.png"], "rgb=200,100,50",
             "P3 pixels + P3 ICC")
        tool("avif-p3-icc.avif", ["avifenc", "-q", "95", "p3-pic.png", path("avif-p3-icc.avif")], "rgb=200,100,50", "P3 pixels + P3 ICC")
        tool("jxl-p3-icc.jxl", ["cjxl", "--quiet", "-d", "0", "p3-pic.png", path("jxl-p3-icc.jxl")], "rgb=200,100,50", "P3 pixels + P3 ICC")
        tool("webp-p3-icc.webp", ["cwebp", "-quiet", "-lossless", "-metadata", "icc", "p3-pic.png", "-o", path("webp-p3-icc.webp")],
             "rgb=200,100,50", "P3 pixels + P3 ICC")
    # nclx P3 (no ICC): AVIF cicp 12/13/6 with P3 pixel values.
    if os.path.exists(os.path.join(WORK, "p3-pic.png")):
        subprocess.run(["convert", "p3-pic.png", "+profile", "*", "p3-noicc.png"], cwd=WORK, check=False)
        tool("avif-nclx-p3.avif", ["avifenc", "-q", "95", "--cicp", "12/13/6", "p3-noicc.png", path("avif-nclx-p3.avif")],
             "rgb=200,100,50", "P3 primaries signalled by nclx only")
        tool("heic-nclx-p3.heic", ["heif-enc", "-q", "95", "--colour_primaries", "12", "--transfer_characteristic", "13",
                                   "--matrix_coefficients", "6", "-o", path("heic-nclx-p3.heic"), "p3-noicc.png"],
             "rgb=200,100,50", "P3 primaries signalled by nclx only")
    # JXL
    tool("jxl-alpha.jxl", ["cjxl", "--quiet", "alpha.png", path("jxl-alpha.jxl")], "ok")
    tool("jxl-16bit.jxl", ["cjxl", "--quiet", "-d", "0", "q16.png", path("jxl-16bit.jxl")], QUAD)
    tool("jxl-progressive.jxl", ["cjxl", "--quiet", "-p", "q.png", path("jxl-progressive.jxl")], QUAD)
    tool("jxl-from-jpeg.jxl", ["cjxl", "--quiet", path("basic.jpg"), path("jxl-from-jpeg.jxl")], QUAD, "lossless JPEG transcode")
    tool("jxl-from-jpeg-orient6.jxl", ["cjxl", "--quiet", path("orient-6.jpg"), path("jxl-from-jpeg-orient6.jxl")], QUAD,
         "JPEG with EXIF orientation 6 transcoded")
    tool("jxl-modular-e1.jxl", ["cjxl", "--quiet", "-m", "1", "-e", "1", "big.png", path("jxl-modular-e1.jxl")], QUAD, "4096×3072 modular")
    tool("jxl-pq.jxl", ["cjxl", "--quiet", "-x", "color_space=RGB_D65_202_Rel_PeQ", "q16.png", path("jxl-pq.jxl")], "any", "PQ tagged")
    write("jxl-bare-signature.jxl", b"\xff\x0a", "err")
    write("jxl-container-only.jxl", b"\0\0\0\x0cJXL \r\n\x87\n", "err")
    # ftyp-only files and an MP4 named .heic.
    write("heic-ftyp-only.heic", b"\0\0\0\x18ftypheic\0\0\0\0mif1heic", "err")
    write("avif-ftyp-only.avif", b"\0\0\0\x18ftypavif\0\0\0\0mif1avif", "err")
    write("heic-box-size-huge.heic", b"\xff\xff\xff\xffftypheic\0\0\0\0mif1heic" + b"\0" * 100, "err")
    write("heic-box-size-zero.heic", b"\0\0\0\x18ftypheic\0\0\0\0mif1heic\0\0\0\0meta" + b"\0" * 100, "err")


# --------------------------------------------------------------------------------------
def ico_variants():
    q = quad_image(32, 32)
    png = io.BytesIO()
    q.save(png, "PNG")
    png = png.getvalue()
    def ico(entries, payloads, kind=1):
        hdr = struct.pack("<HHH", 0, kind, len(entries))
        offset = 6 + 16 * len(entries)
        out_e = b""
        for (w, h, bpp, size, off) in entries:
            out_e += struct.pack("<BBBBHHII", w, h, 0, 0, 1, bpp, size, offset if off is None else off)
            offset += size
        return hdr + out_e + b"".join(payloads)
    write("ico-png-entry.ico", ico([(32, 32, 32, len(png), None)], [png]), "ok")
    write("ico-size-0-means-256.ico", ico([(0, 0, 32, len(png), None)], [png]), "ok", "entry 0×0 = 256 but PNG is 32×32")
    write("ico-offset-past-eof.ico", ico([(32, 32, 32, len(png), 10**9)], [png]), "err")
    write("ico-size-past-eof.ico", ico([(32, 32, 32, 10**9, None)], [png]), "any")
    write("ico-255-entries.ico", ico([(32, 32, 32, len(png), 6 + 16 * 255)] * 255, [png]), "ok")
    write("cur-type2.cur", ico([(32, 32, 32, len(png), None)], [png], kind=2), "ok", "cursor")
    write("ico-overlapping-header.ico", ico([(32, 32, 32, 22, 0)], [png]), "err", "entry points at the header")
    huge_png = png_bytes(65535, 65535)
    write("ico-huge-png.ico", ico([(0, 0, 32, len(huge_png), None)], [huge_png]), "err;maxms=2000")
    bmp_dib = struct.pack("<IiiHHIIiiII", 40, 32, 64, 1, 32, 0, 0, 0, 0, 0, 0) + b"\x80" * (32 * 32 * 4) + b"\0" * (32 * 4)
    write("ico-bmp-entry.ico", ico([(32, 32, 32, len(bmp_dib), None)], [bmp_dib]), "ok")
    bad_dib = struct.pack("<IiiHHIIiiII", 40, 32, 65535 * 2, 1, 32, 0, 0, 0, 0, 0, 0) + b"\0" * 64
    write("ico-bmp-huge.ico", ico([(32, 32, 32, len(bad_dib), None)], [bad_dib]), "err;maxms=2000")


# --------------------------------------------------------------------------------------
def tiff_variants():
    q = quad_image()
    q.save(path("tiff-multipage.tiff"), save_all=True, append_images=[q.transpose(T.ROTATE_180)] * 3)
    add("tiff-multipage.tiff", QUAD, "4 pages (first shown)")
    save(q.convert("CMYK"), "tiff-cmyk.tiff", QUAD, "CMYK TIFF")
    save(q.convert("L"), "tiff-gray.tiff", "ok")
    save(q.convert("1"), "tiff-g4.tiff", "any", "CCITT G4 (fax)", compression="group4")
    save(q.convert("RGBA"), "tiff-rgba.tiff", QUAD)
    tool("tiff-16bit.tiff", ["convert", os.path.join(WORK, "q.png"), "-depth", "16", path("tiff-16bit.tiff")], QUAD)
    tool("tiff-float.tiff", ["convert", os.path.join(WORK, "q.png"), "-depth", "32", "-define", "quantum:format=floating-point",
                             path("tiff-float.tiff")], "any", "32-bit float")
    tool("tiff-tiled.tiff", ["convert", os.path.join(WORK, "q.png"), "-define", "tiff:tile-geometry=16x16", path("tiff-tiled.tiff")], QUAD)
    tool("tiff-planar.tiff", ["convert", os.path.join(WORK, "q.png"), "-interlace", "plane", path("tiff-planar.tiff")], "any;" + QUAD, "planar config 2")
    tool("tiff-ycbcr-jpeg.tiff", ["convert", os.path.join(WORK, "q.png"), "-compress", "JPEG", path("tiff-ycbcr-jpeg.tiff")], "any", "JPEG-compressed TIFF")
    tool("tiff-bigtiff.tiff", ["convert", os.path.join(WORK, "q.png"), "TIFF64:" + path("tiff-bigtiff.tiff")], "any", "BigTIFF")
    tool("tiff-msb2lsb-bilevel.tiff", ["convert", os.path.join(WORK, "q.png"), "-monochrome", "-compress", "fax", path("tiff-msb2lsb-bilevel.tiff")],
         "any", "CCITT G3")
    tool("tiff-palette.tiff", ["convert", os.path.join(WORK, "q.png"), "-type", "palette", path("tiff-palette.tiff")], QUAD)
    # Strip offsets past EOF / strip count huge.
    t = io.BytesIO()
    q.save(t, "TIFF")
    d = bytearray(t.getvalue())
    off = struct.unpack_from("<I", d, 4)[0]
    n = struct.unpack_from("<H", d, off)[0]
    e = bytearray(d)
    for k in range(n):
        p = off + 2 + 12 * k
        tag = struct.unpack_from("<H", e, p)[0]
        if tag == 273:  # StripOffsets
            struct.pack_into("<HHII", e, p, 273, 4, 1, 0xFFFFFF00)
    write("tiff-strip-past-eof.tiff", bytes(e), "err")
    e = bytearray(d)
    for k in range(n):
        p = off + 2 + 12 * k
        tag = struct.unpack_from("<H", e, p)[0]
        if tag == 273 or tag == 279:
            struct.pack_into("<HHII", e, p, tag, 4, 0x3FFFFFFF, 8)
    write("tiff-strip-count-huge.tiff", bytes(e), "err;maxms=2000", "StripOffsets count 2^30")
    e = bytearray(d)
    struct.pack_into("<I", e, 4, len(e) + 1000)
    write("tiff-ifd-past-eof.tiff", bytes(e), "err")
    e = bytearray(d)
    struct.pack_into("<I", e, off + 2 + 12 * n, off)  # next IFD = itself
    write("tiff-ifd-loop.tiff", bytes(e), "any;maxms=2000", "IFD chain loops")
    e = bytearray(d)
    for k in range(n):
        p = off + 2 + 12 * k
        if struct.unpack_from("<H", e, p)[0] == 258:  # BitsPerSample
            struct.pack_into("<HHIHH", e, p, 258, 3, 1, 3, 0)
    write("tiff-bps-3.tiff", bytes(e), "err", "BitsPerSample 3")


# --------------------------------------------------------------------------------------
def wrong_names():
    pairs = [("basic.png", "png-as.jpg"), ("basic.jpg", "jpg-as.png"), ("basic.webp", "webp-as.gif"), ("basic.heic", "heic-as.jpg"),
             ("basic.avif", "avif-as.heic"), ("basic.jxl", "jxl-as.png"), ("basic.svg", "svg-as.png"), ("basic.jpg", "jpg-as.tga"),
             ("basic.tga", "tga-as.jpg"), ("basic.png", "png-no-ext"), ("basic.tga", "tga-as.png")]
    for src, dst in pairs:
        if os.path.exists(path(src)):
            shutil.copy(path(src), path(dst))
            expect = QUAD if not dst.startswith("tga-as") else "any"
            add(dst, expect, f"{src} with a wrong/missing extension")
    write("random-as.tga", os.urandom(4096), "any", "random bytes named .tga")
    write("text-as.jpg", b"hello, I am a text file\n" * 10, "err;msg~support")
    write("mp4-as.heic", b"\0\0\0\x18ftypmp42\0\0\0\0isommp42" + os.urandom(2000), "err")
    write("html-as.svg", b"<!DOCTYPE html><html><svg></svg></html>", "any")
    write("pdf-as.png", b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n" + os.urandom(500), "err")
    write("zip-as.jpg", b"PK\x03\x04" + os.urandom(500), "err")
    for ext in ("jpg", "png", "gif", "webp", "heic", "avif", "jxl", "bmp", "ico", "tiff", "tga", "ppm", "qoi", "dds", "hdr", "exr", "svg", "svgz"):
        write(f"empty.{ext}", b"", "err;msg~empty")
    # Magic bytes only.
    magics = {"jpg": b"\xff\xd8\xff", "png": b"\x89PNG\r\n\x1a\n", "gif": b"GIF89a", "webp": b"RIFF\0\0\0\0WEBP", "bmp": b"BM",
              "tiff": b"II*\0", "qoi": b"qoif", "dds": b"DDS ", "exr": b"\x76\x2f\x31\x01", "hdr": b"#?", "ppm": b"P6",
              "ico": b"\0\0\1\0\1\0", "jxl": b"\xff\x0a", "heic": b"\0\0\0\x18ftypheic"}
    for ext, m in magics.items():
        write(f"magic-only.{ext}", m, "err")


# --------------------------------------------------------------------------------------
def truncations_and_flips():
    rng = random.Random(20261224)
    for name in BASES[:]:
        p = path(name)
        if not os.path.exists(p):
            continue
        data = open(p, "rb").read()
        stem, ext = os.path.splitext(name)
        for frac in (0.1, 0.5, 0.9, 0.99):
            cut = max(1, int(len(data) * frac))
            write(f"trunc-{stem}-{int(frac * 100)}{ext}", data[:cut], "any", f"{name} cut at {cut}/{len(data)} bytes")
        for seed in range(SEEDS):
            d = bytearray(data)
            r = random.Random(rng.random())
            for _ in range(r.choice((1, 2, 4, 16))):
                i = r.randrange(len(d))
                d[i] ^= 1 << r.randrange(8)
            write(f"flip-{stem}-{seed:02d}{ext}", bytes(d), "any", f"{name} with random bit flips")


def main():
    for f in (basics, orientations, jpeg_variants, colour_profiles, png_variants, animations, zero_and_huge, bombs,
              svg_hostile, heif_avif_jxl, ico_variants, tiff_variants, wrong_names, truncations_and_flips):
        try:
            f()
        except Exception as e:  # noqa: BLE001 — one broken section must not stop the corpus
            SKIPPED.append(f"section {f.__name__} failed: {e!r}")
            import traceback
            traceback.print_exc()
    with open(os.path.join(OUT, "expect.tsv"), "w") as f:
        for name, expect, note in EXPECT:
            f.write(f"{name}\t{expect}\t{note}\n")
    with open(os.path.join(OUT, "skipped.txt"), "w") as f:
        f.write("\n".join(SKIPPED) + "\n")
    print(f"{len(EXPECT)} files, {len(SKIPPED)} skipped (see skipped.txt)")


main()
