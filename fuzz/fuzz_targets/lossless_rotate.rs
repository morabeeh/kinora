//! Decode → lossless JPEG rotation round trip (`kinora_edit::export` with an
//! orientation-only edit): must never panic, and a lossless result must keep the image
//! data and decode again with the new orientation's size.
#![no_main]

use std::path::Path;

use kinora_edit::{
    CancelToken, EditState, Orient, OutputFormat, RenderOptions, SaveMethod, Source, export,
};
use kinora_fuzz::{MAX_BYTES, pick};
use libfuzzer_sys::fuzz_target;

const EDITS: [Orient; 4] = [
    Orient::ROTATE_RIGHT,
    Orient::ROTATE_LEFT,
    Orient::FLIP_HORIZONTAL,
    Orient::FLIP_VERTICAL,
];

fuzz_target!(init: kinora_fuzz::init(), |data: &[u8]| {
    if kinora_decode::sniff(data, None) != Some(kinora_decode::Format::Jpeg) {
        return;
    }
    // Keep each run short: the re-encode fallback renders and encodes the whole image.
    let Ok(source) = Source::from_bytes(Path::new("fuzz.jpg"), data.to_vec(), MAX_BYTES / 16) else { return };
    let edit = EDITS[usize::try_from(pick(data, 3) % 4).unwrap_or(0)];
    let state = EditState { orient: edit, ..EditState::default() };
    let options = RenderOptions { threads: 1, max_bytes: MAX_BYTES / 16 };
    let Ok(out) = export(&source, &state, OutputFormat::Jpeg { quality: 50 }, options, &CancelToken::new(), &|_| {}) else { return };
    if out.method == SaveMethod::LosslessJpeg {
        let (w, h) = (source.image().width, source.image().height);
        let expect = if edit.swaps_axes() { (h, w) } else { (w, h) };
        let again = Source::from_bytes(Path::new("fuzz.jpg"), out.bytes, MAX_BYTES / 16)
            .expect("a losslessly rotated JPEG must decode again");
        assert_eq!((again.image().width, again.image().height), expect);
    }
});
