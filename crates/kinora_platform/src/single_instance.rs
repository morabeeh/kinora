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
        return path_name(&socket_path_in(&dir)?);
    }
    format!("kinora-{user}.sock")
        .to_ns_name::<GenericNamespaced>()
        .map(Name::into_owned)
}

/// Returns the socket path inside `dir`, creating `dir` first if needed. The folder is
/// private to the user (mode 0700 on Unix): `directories` points at
/// `$XDG_RUNTIME_DIR/kinora`, which nothing else creates.
fn socket_path_in(dir: &std::path::Path) -> std::io::Result<PathBuf> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)?;
    Ok(dir.join("kinora.sock"))
}

fn path_name(path: &std::path::Path) -> std::io::Result<Name<'static>> {
    path.as_os_str()
        .to_fs_name::<GenericFilePath>()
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
    match socket_name() {
        Ok(name) => start_at(name, files, on_files),
        Err(err) => {
            tracing::warn!(%err, "single-instance socket name unavailable");
            Startup::Standalone
        }
    }
}

fn start_at(
    name: Name<'static>,
    files: &[PathBuf],
    on_files: impl Fn(Vec<PathBuf>) + Send + 'static,
) -> Startup {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_missing_private_runtime_folder() {
        let base = std::env::temp_dir().join(format!("kinora-si-dir-{}", std::process::id()));
        let dir = base.join("kinora");
        let _ = std::fs::remove_dir_all(&base);
        let path = socket_path_in(&dir).unwrap();
        assert_eq!(path, dir.join("kinora.sock"));
        assert!(dir.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn second_launch_forwards_files_to_the_primary() {
        use std::sync::mpsc;
        use std::time::Duration;

        let base = std::env::temp_dir().join(format!("kinora-si-rt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let path = socket_path_in(&base.join("kinora")).unwrap();
        let (tx, rx) = mpsc::channel();
        let primary = start_at(path_name(&path).unwrap(), &[], move |files| {
            let _ = tx.send(files);
        });
        assert!(matches!(primary, Startup::Primary(_)), "{primary:?}");

        let file = base.join("photo.jpg");
        let second = start_at(
            path_name(&path).unwrap(),
            std::slice::from_ref(&file),
            |_| {},
        );
        assert!(matches!(second, Startup::Forwarded), "{second:?}");
        let received = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(received, vec![file]);
        let _ = std::fs::remove_dir_all(&base);
    }
}
