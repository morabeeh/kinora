//! `mimeapps.list` parsing and the association lookup on top of it.
#![no_main]

use std::path::Path;

use kinora_platform::open_with::desktop_entry::{
    MimeApps, associations, language_candidates, parse,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(init: kinora_fuzz::init(), |data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else { return };
    let apps = MimeApps::parse(text);
    // The same text as a desktop entry, so the lookup has something to match against.
    let entries: Vec<_> = parse("fuzz.desktop", text, Path::new("/x/fuzz.desktop"), &[]).into_iter().collect();
    let found = associations(&entries, &[apps.clone(), apps], &["image/jpeg", "image/png"], &[], |_| true);
    if let Some(default) = &found.default {
        assert_eq!(found.apps.first().map(|a| &a.id), Some(default), "the default comes first");
    }
    let _ = language_candidates(text);
});
