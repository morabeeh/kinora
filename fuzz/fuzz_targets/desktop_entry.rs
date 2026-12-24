//! freedesktop `.desktop` parsing and `Exec` field-code expansion (Open with…, Linux).
#![no_main]

use std::path::Path;

use kinora_platform::open_with::desktop_entry::{
    command_for, file_uri, parse, split_exec, split_list, unescape_value,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(init: kinora_fuzz::init(), |data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else { return };
    let languages = ["de_DE@euro".to_owned(), "de_DE".to_owned(), "de".to_owned()];
    let file = Path::new("/home/user/Pictures/a b%c 'd\".jpg");
    if let Some(entry) = parse("fuzz.desktop", text, Path::new("/usr/share/applications/fuzz.desktop"), &languages) {
        let argv = command_for(&entry, file);
        assert!(!argv.is_empty(), "a parsed entry must give a command");
        let _ = entry.shown_in(&["GNOME".to_owned(), "X-Cinnamon".to_owned()]);
        let _ = entry.handles(&["image/jpeg", "image/*"]);
    }
    // The helpers on their own, on the raw text.
    let _ = split_exec(text);
    let _ = split_list(text);
    let _ = unescape_value(text);
    let _ = file_uri(Path::new(text));
});
