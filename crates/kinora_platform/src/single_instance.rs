//! Single-instance mode (brief §5.1): when Kinora is already running, a second launch
//! hands its file over to the running window and exits.
//!
//! Transport: a local socket (Unix domain socket in the user's private runtime folder on
//! Linux, a per-user named pipe on Windows). Message: UTF-8 paths, one per line.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::PathBuf;

use interprocess::local_socket::{
    GenericFilePath, GenericNamespaced, ListenerOptions, Name, Stream, prelude::*,
};

fn socket_name() -> std::io::Result<Name<'static>> {
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default();
    let user: String = user.chars().filter(char::is_ascii_alphanumeric).collect();
    let runtime = crate::paths::runtime_dir()
        .or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from))
        .filter(|_| cfg!(unix));
    if let Some(dir) = runtime {
        let path = dir.join("kinora.sock");
        return path
            .into_os_string()
            .to_fs_name::<GenericFilePath>()
            .map(Name::into_owned);
    }
    format!("kinora-{user}.sock")
        .to_ns_name::<GenericNamespaced>()
        .map(Name::into_owned)
}

/// Outcome of trying to become the primary instance.
#[derive(Debug)]
pub enum Startup {
    /// Another instance accepted our files; this process should exit.
    Forwarded,
    /// We are the primary instance and listen for files from later launches.
    Primary(Server),
    /// IPC isn't available; run as a normal independent window.
    Standalone,
}

/// Keeps the listener thread alive.
#[derive(Debug)]
pub struct Server {
    _thread: std::thread::JoinHandle<()>,
}

/// Tries to forward `files` to a running instance; otherwise starts listening and calls
/// `on_files` (on a background thread) whenever a later launch sends files.
pub fn start(files: &[PathBuf], on_files: impl Fn(Vec<PathBuf>) + Send + 'static) -> Startup {
    let Ok(name) = socket_name() else {
        return Startup::Standalone;
    };
    if let Ok(mut stream) = Stream::connect(name.clone()) {
        let message: String = files
            .iter()
            .filter_map(|p| {
                std::path::absolute(p)
                    .ok()?
                    .to_str()
                    .map(|s| format!("{s}\n"))
            })
            .collect();
        let message = if message.is_empty() {
            String::from("\n")
        } else {
            message
        };
        if stream
            .write_all(message.as_bytes())
            .and_then(|()| stream.flush())
            .is_ok()
        {
            tracing::info!("handed files to the running instance");
            return Startup::Forwarded;
        }
    }
    let listener = match ListenerOptions::new()
        .name(name)
        .try_overwrite(true)
        .create_sync()
    {
        Ok(listener) => listener,
        Err(err) => {
            tracing::warn!(%err, "single-instance listener unavailable");
            return Startup::Standalone;
        }
    };
    let spawned = std::thread::Builder::new()
        .name("single-instance".into())
        .spawn(move || {
            for connection in listener.incoming().filter_map(Result::ok) {
                let files: Vec<PathBuf> = BufReader::new(connection)
                    .lines()
                    .take(1000)
                    .map_while(Result::ok)
                    .filter(|line| !line.is_empty())
                    .map(PathBuf::from)
                    .collect();
                on_files(files);
            }
        });
    match spawned {
        Ok(thread) => Startup::Primary(Server { _thread: thread }),
        Err(_) => Startup::Standalone,
    }
}
