//! Thin entry points into the crate-private metadata parsers, for the fuzz targets in
//! `fuzz/` (Phase 8). Not a stable API: hidden from the docs and used nowhere else.

use crate::jpeg::Jpeg;
use crate::tiff::Tiff;

/// EXIF block, XMP packet, ICC profile.
pub type JpegMetadata<'a> = (Option<&'a [u8]>, Option<&'a [u8]>, Option<Vec<u8>>);

/// What [`Jpeg::parse`] found: the EXIF block, the XMP packet and the reassembled ICC
/// profile. `None` when the bytes are not a JPEG header.
#[must_use]
pub fn jpeg_metadata(bytes: &[u8]) -> Option<JpegMetadata<'_>> {
    let jpeg = Jpeg::parse(bytes)?;
    Some((jpeg.exif(), jpeg.xmp(), jpeg.icc()))
}

/// Parses `bytes` and rebuilds the file with `exif` / `xmp` replaced.
#[must_use]
pub fn jpeg_rebuild(bytes: &[u8], exif: Option<&[u8]>, xmp: Option<&[u8]>) -> Option<Vec<u8>> {
    Jpeg::parse(bytes)?.rebuild(exif, xmp)
}

/// The orientation tag of an EXIF (TIFF) block.
#[must_use]
pub fn tiff_orientation(data: &[u8]) -> Option<u16> {
    Tiff::parse(data)?.orientation()
}

/// The EXIF block with its orientation set to `value` (what a lossless rotation writes).
#[must_use]
pub fn tiff_set_orientation(data: &[u8], value: u16) -> Option<Vec<u8>> {
    let mut tiff = Tiff::parse(data)?;
    tiff.set_orientation(value)?;
    Some(tiff.into_bytes())
}

/// The EXIF block prepared for a re-encoded `width × height` image.
#[must_use]
pub fn tiff_prepare_for_reencode(data: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let mut tiff = Tiff::parse(data)?;
    tiff.prepare_for_reencode(width, height)?;
    Some(tiff.into_bytes())
}

/// [`crate::tiff::xmp_set_orientation`].
#[must_use]
pub fn xmp_set_orientation(xmp: &[u8], value: u16) -> Vec<u8> {
    crate::tiff::xmp_set_orientation(xmp, value)
}

/// [`crate::png_chunks::insert_xmp`].
#[must_use]
pub fn png_insert_xmp(png: &[u8], xmp: &[u8]) -> Option<Vec<u8>> {
    crate::png_chunks::insert_xmp(png, xmp)
}
