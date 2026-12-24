//! EXIF reading (kamadak-exif behind our wrappers): summary with orientation, the info
//! panel's details, and the embedded thumbnail (which is decoded and oriented).
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(init: kinora_fuzz::init(), |data: &[u8]| {
    let summary = kinora_decode::read_exif_summary(data);
    let _ = summary.orientation;
    let details = kinora_decode::read_exif_details(data);
    if let Some((lat, lon)) = details.gps {
        let _ = kinora_decode::format_gps(lat, lon);
    }
    if let Some(thumb) = kinora_decode::embedded_thumbnail(data) {
        assert_eq!(thumb.pixels.len() as u64, u64::from(thumb.width) * u64::from(thumb.height) * 4);
    }
});
