//! macOS (v1.1): only the default application, through `open`. Launch Services
//! enumeration (`LSCopyApplicationURLsForURL`) comes with the macOS release.

use std::path::Path;

use super::{App, AppList, OpenWithError};

const DEFAULT: &str = "default";

pub(super) fn apps_for(_file: &Path) -> AppList {
    AppList {
        apps: vec![App {
            id: DEFAULT.to_owned(),
            name: "Default app".to_owned(),
        }],
        default: Some(DEFAULT.to_owned()),
        can_choose_other: false,
    }
}

pub(super) fn launch(id: &str, file: &Path) -> Result<(), OpenWithError> {
    let mut cmd = std::process::Command::new("open");
    if id != DEFAULT {
        cmd.arg("-a").arg(id);
    }
    cmd.arg(file);
    super::spawn_detached(cmd)
}
