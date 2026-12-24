//! Content sniffing, with every extension hint the sniffer looks at.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(init: kinora_fuzz::init(), |data: &[u8]| {
    for ext in [None, Some("tga"), Some("svgz"), Some("TGA"), Some("png")] {
        let _ = kinora_decode::sniff(data, ext);
    }
});
