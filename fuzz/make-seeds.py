#!/usr/bin/env python3
"""Regenerates the committed seed corpus under fuzz/corpus/ and the hand-made corrupt
files under test_data/corrupt/. Everything is synthetic (CC0-1.0, see test_data/SOURCES.md).

Needs Python 3 with Pillow (dev machine only; nothing here ships). Run from anywhere:
    python3 fuzz/make-seeds.py
"""
import io
import shutil
import struct
import zlib
from pathlib import Path

from PIL import Image, ImageCms
from PIL.TiffImagePlugin import IFDRational as R

ROOT = Path(__file__).resolve().parent.parent
CORPUS = ROOT / "fuzz" / "corpus"
CORRUPT = ROOT / "test_data" / "corrupt"
IMAGES = ROOT / "test_data" / "images"


def picture(w=16, h=12, mode="RGB"):
    img = Image.new("RGB", (w, h))
    for y in range(h):
        for x in range(w):
            img.putpixel((x, y), (x * 255 // max(w - 1, 1), y * 255 // max(h - 1, 1), 128))
    img.putpixel((0, 0), (255, 0, 0))
    return img.convert(mode)


def encode(img, fmt, **kw):
    buf = io.BytesIO()
    img.save(buf, fmt, **kw)
    return buf.getvalue()


def exif_block(orientation=6, gps=True, thumb=True):
    ex = Image.Exif()
    ex[0x0112] = orientation
    ex[0x010F] = "KinoraCam"
    ex[0x0110] = "Fuzz 1"
    ex[0x0132] = "2024:05:01 12:30:00"
    sub = ex.get_ifd(0x8769)
    sub[0x829A] = R(1, 250)
    sub[0x829D] = R(17, 10)
    sub[0x8827] = 100
    sub[0x9003] = "2024:05:01 12:30:00"
    sub[0xA002] = 16
    sub[0xA003] = 12
    if gps:
        g = ex.get_ifd(0x8825)
        g[1] = "N"
        g[2] = (R(52, 1), R(22, 1), R(1234, 100))
        g[3] = "E"
        g[4] = (R(4, 1), R(53, 1), R(0, 1))
    data = ex.tobytes()  # b"Exif\0\0" + TIFF
    if thumb:
        data = add_thumbnail(data[6:])
        return b"Exif\0\0" + data
    return data


def add_thumbnail(tiff):
    """Appends IFD1 with a JPEG thumbnail to a big/little-endian TIFF block."""
    endian = "<" if tiff[:2] == b"II" else ">"
    thumb = encode(picture(8, 6), "JPEG", quality=50)
    ifd0 = struct.unpack(endian + "I", tiff[4:8])[0]
    count = struct.unpack(endian + "H", tiff[ifd0:ifd0 + 2])[0]
    next_ptr = ifd0 + 2 + 12 * count
    body = bytearray(tiff)
    if len(body) % 2:
        body.append(0)
    ifd1 = len(body)
    thumb_at = ifd1 + 2 + 2 * 12 + 4
    body += struct.pack(endian + "H", 2)
    body += struct.pack(endian + "HHII", 0x0201, 4, 1, thumb_at)
    body += struct.pack(endian + "HHII", 0x0202, 4, 1, len(thumb))
    body += struct.pack(endian + "I", 0)
    body += thumb
    body[next_ptr:next_ptr + 4] = struct.pack(endian + "I", ifd1)
    return bytes(body)


def srgb_icc():
    return ImageCms.ImageCmsProfile(ImageCms.createProfile("sRGB")).tobytes()


XMP = (b'<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/">'
       b'<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description '
       b'xmlns:tiff="http://ns.adobe.com/tiff/1.0/" tiff:Orientation="6"/></rdf:RDF>'
       b'</x:xmpmeta><?xpacket end="w"?>')


def jpeg_with(exif=None, xmp=None, icc=None, progressive=False, mode="RGB", size=(16, 12)):
    data = encode(picture(*size, mode=mode), "JPEG", quality=60, progressive=progressive,
                  **({"exif": exif} if exif else {}), **({"icc_profile": icc} if icc else {}))
    if xmp:
        seg = b"http://ns.adobe.com/xap/1.0/\0" + xmp
        data = data[:2] + b"\xff\xe1" + struct.pack(">H", len(seg) + 2) + seg + data[2:]
    return data


def png_chunk(kind, payload):
    return struct.pack(">I", len(payload)) + kind + payload + struct.pack(">I", zlib.crc32(kind + payload))


def png_with_meta():
    png = encode(picture(), "PNG", exif=exif_block(3, thumb=False), icc_profile=srgb_icc())
    itxt = png_chunk(b"iTXt", b"XML:com.adobe.xmp\0\0\0\0\0" + XMP)
    at = png.index(b"IDAT") - 4
    return png[:at] + itxt + png[at:]


def write(target, name, data):
    d = CORPUS / target
    d.mkdir(parents=True, exist_ok=True)
    (d / f"seed-{name}").write_bytes(data)


def images():
    pic = picture()
    rgba = picture(mode="RGBA")
    out = {
        "plain.jpg": jpeg_with(),
        "exif6-xmp-icc.jpg": jpeg_with(exif_block(6), XMP, srgb_icc()),
        "exif8-progressive.jpg": jpeg_with(exif_block(8, gps=False), progressive=True),
        "gray.jpg": jpeg_with(mode="L"),
        "cmyk.jpg": jpeg_with(mode="CMYK"),
        "big-scaled.jpg": jpeg_with(exif_block(5, thumb=False), size=(160, 120)),
        "meta.png": png_with_meta(),
        "rgba.png": encode(rgba, "PNG"),
        "16bit.png": encode(Image.new("I;16", (8, 8), 4000), "PNG"),
        "palette.gif": encode(pic.convert("P"), "GIF"),
        "anim.gif": encode(pic.convert("P"), "GIF", save_all=True,
                           append_images=[picture(16, 12).rotate(90).convert("P")], duration=40, loop=0),
        "lossy.webp": encode(pic, "WEBP", quality=50, exif=exif_block(6, thumb=False)),
        "lossless.webp": encode(rgba, "WEBP", lossless=True, icc_profile=srgb_icc()),
        "rgb.bmp": encode(pic, "BMP"),
        "icon.ico": encode(picture(16, 16, "RGBA"), "ICO", sizes=[(16, 16)]),
        "lzw.tif": encode(pic, "TIFF", compression="tiff_lzw"),
        "plain.tif": encode(pic, "TIFF"),
        "rle.tga": encode(pic, "TGA", compression="tga_rle"),
        "p6.ppm": encode(pic, "PPM"),
        "p5.pgm": encode(pic.convert("L"), "PPM"),
        "dxt.dds": encode(rgba, "DDS"),
        "qoi.qoi": encode(rgba, "QOI") if "QOI" in Image.SAVE else b"qoif",
        "tiny.svg": (b'<svg xmlns="http://www.w3.org/2000/svg" width="16" height="12">'
                     b'<rect width="8" height="6" fill="red"/><circle cx="12" cy="8" r="3" fill="#00f"/>'
                     b'<text x="1" y="11" font-size="4">K</text></svg>'),
        "tiny.svgz": zlib.compress(b'<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>', wbits=31),
        "tiny.hdr": hdr(),
    }
    for f in sorted(IMAGES.iterdir()):
        out[f.name] = f.read_bytes()
    return out


def hdr():
    head = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 2\n"
    return head + bytes([128, 64, 32, 129] * 4)


def corrupt():
    """Small hand-made damaged files (also used by decode regression tests)."""
    jpg = jpeg_with(exif_block(6))
    png = encode(picture(), "PNG")
    gif = encode(picture().convert("P"), "GIF")
    files = {
        "jpeg-truncated-scan.jpg": jpg[: len(jpg) * 2 // 3],
        "jpeg-header-only.jpg": jpg[: jpg.index(b"\xff\xda") + 2],
        "jpeg-bomb-65500x65500.jpg": jpeg_bomb(),
        "jpeg-exif-ifd-loop.jpg": jpeg_with(b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\x08"),
        "jpeg-app1-len-past-end.jpg": b"\xff\xd8\xff\xe1\xff\xffExif\0\0MM\0*",
        "png-bad-crc.png": png[:29] + b"\0\0\0\0" + png[33:],
        "png-truncated-idat.png": png[: len(png) - 20],
        "png-huge-ihdr.png": b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", struct.pack(">IIBBBBB", 0x7FFFFFFF, 0x7FFFFFFF, 8, 6, 0, 0, 0)),
        "gif-zero-size.gif": gif[:6] + b"\0\0\0\0" + gif[10:],
        "gif-truncated.gif": gif[: len(gif) // 2],
        "bmp-negative-huge.bmp": b"BM" + struct.pack("<IHHI", 70, 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, 0x7FFFFFFF, -0x7FFFFFFF, 1, 24, 0, 0, 0, 0, 0, 0) + b"\0" * 16,
        "tiff-ifd-self-loop.tif": b"II*\0\x08\0\0\0\x01\0\x00\x01\x03\0\x01\0\0\0\x10\0\0\0\x08\0\0\0",
        "webp-riff-len-lies.webp": b"RIFF\xff\xff\xff\x7fWEBPVP8 \x10\0\0\0" + b"\0" * 8,
        "heif-ftyp-only.heic": b"\0\0\0\x18ftypheic\0\0\0\0mif1heic",
        "avif-ftyp-only.avif": b"\0\0\0\x1cftypavif\0\0\0\0avifmif1miaf",
        "jxl-codestream-garbage.jxl": b"\xff\x0a" + bytes(range(64)),
        "svg-unclosed.svg": b"<svg xmlns='http://www.w3.org/2000/svg' width='1e30' height='1e30'><g><g><rect",
        "ico-count-lies.ico": b"\0\0\x01\0\xff\0" + b"\x10\x10\0\0\x01\0\x20\0\xff\xff\xff\x7f\x16\0\0\0",
        "empty.bin": b"",
    }
    CORRUPT.mkdir(parents=True, exist_ok=True)
    for name, data in files.items():
        (CORRUPT / name).write_bytes(data)
    return files


def jpeg_bomb():
    """A valid little JPEG whose SOF claims 65500×65500 pixels."""
    jpg = bytearray(jpeg_with())
    sof = jpg.index(b"\xff\xc0")
    jpg[sof + 5:sof + 9] = struct.pack(">HH", 65500, 65500)
    return bytes(jpg)


DESKTOP = {
    "eog.desktop": "[Desktop Entry]\nType=Application\nName=Image Viewer\nName[de]=Bildbetrachter\nExec=eog %U\nTryExec=eog\nMimeType=image/jpeg;image/png;\nIcon=org.gnome.eog\nOnlyShowIn=GNOME;X-Cinnamon;\n",
    "quoted.desktop": '[Desktop Entry]\nType=Application\nName=Quoted\\sApp\nExec="/opt/My App/bin/app" --title "%c" --icon %i -- %f %%\nIcon=app\nPath=/opt/My App\nTerminal=false\nNoDisplay=false\n',
    "escapes.desktop": '[Desktop Entry]\nType=Application\nName=Esc\nExec=sh -c "echo \\\\"hi\\\\" \\\\$HOME \\\\`id\\\\`" %u %k %F\nMimeType=image/*\\;x;;\n[Desktop Action new]\nExec=other\n',
    "hidden.desktop": "[Desktop Entry]\nType=Application\nName=H\nHidden=true\nExec=h\n",
    "unterminated.desktop": '[Desktop Entry]\nType=Application\nName=U\nExec="never closed %f\n',
}
MIMEAPPS = {
    "user.list": "[Default Applications]\nimage/jpeg=fuzz.desktop;eog.desktop;\nimage/png=fuzz.desktop\n\n[Added Associations]\nimage/jpeg=gimp.desktop;\n[Removed Associations]\nimage/png=eog.desktop;fuzz.desktop;\n",
    "odd.list": "# comment\n[Default Applications]\n image/jpeg = a\\;b.desktop ; ;\n[Unknown]\nimage/jpeg=x\n=empty-key\n[Added Associations]\nnoequals\n",
}


def main():
    if CORPUS.exists():
        for d in CORPUS.iterdir():
            for f in d.glob("seed-*"):
                f.unlink()
    imgs = images()
    bad = corrupt()
    for name, data in {**imgs, **{f"corrupt-{k}": v for k, v in bad.items()}}.items():
        if data:
            write("decode", name, data)
            write("sniff", name, data[:64])
    for name, data in imgs.items():
        if any(name.endswith(e) for e in (".jpg", ".png", ".webp", ".tif", ".heic", ".avif")):
            write("exif", name, data)
            write("edit_metadata", name, data)
        if name.endswith(".jpg"):
            write("edit_jpeg", name, data)
            write("lossless_rotate", name, data)
        if name.endswith(".png"):
            write("edit_png", name, data)
    for name in ("jpeg-exif-ifd-loop.jpg", "jpeg-app1-len-past-end.jpg", "jpeg-header-only.jpg"):
        for target in ("exif", "edit_jpeg", "edit_metadata"):
            write(target, f"corrupt-{name}", bad[name])
    for o in (1, 3, 6, 8):
        write("edit_tiff", f"exif-o{o}.tiff", exif_block(o)[6:])
    write("edit_tiff", "exif-no-orientation.tiff", b"MM\0\x2a\0\0\0\x08\0\x01\x01\x0f\0\x02\0\0\0\x04ABC\0\0\0\0\0")
    write("edit_tiff", "ifd-loop.tiff", bad["tiff-ifd-self-loop.tif"])
    write("edit_tiff", "xmp.xml", XMP)
    for name, text in DESKTOP.items():
        write("desktop_entry", name, text.encode())
        write("mimeapps", name, text.encode())
    for name, text in MIMEAPPS.items():
        write("mimeapps", name, text.encode())
    total = sum(f.stat().st_size for f in CORPUS.rglob("seed-*"))
    print(f"corpus: {total / 1024:.0f} KiB in {len(list(CORPUS.rglob('seed-*')))} files")


if __name__ == "__main__":
    main()
