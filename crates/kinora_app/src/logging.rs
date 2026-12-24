//! Logging: `tracing` to stderr plus a daily-rotating log file in the OS log folder
//! (7 files kept). Level from `RUST_LOG`, default `info`.

use anyhow::Context as _;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, Layer as _};

/// Keeps the background log writer alive; drop it last (it flushes on drop).
pub type Guard = Option<tracing_appender::non_blocking::WorkerGuard>;

/// Initialises logging. A missing/unwritable log folder only disables the file log.
pub fn init() -> anyhow::Result<Guard> {
    let filter = || EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // Colours only on a terminal: redirected to a file or a pipe they came out as raw
    // escape codes (QA ORCH-3).
    let colour = std::io::IsTerminal::is_terminal(&std::io::stderr());
    let stderr = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(colour)
        .with_target(false)
        .with_filter(filter());
    let (file_layer, guard) = match file_appender() {
        Some(appender) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            let layer = tracing_subscriber::fmt::layer()
                .with_writer(writer)
                .with_ansi(false)
                .with_filter(filter());
            (Some(layer), Some(guard))
        }
        None => (None, None),
    };
    tracing_subscriber::registry()
        .with(stderr)
        .with(file_layer)
        .try_init()
        .context("could not initialise logging")?;
    // A panic anywhere (UI thread included) is logged before the default handler runs.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(%info, "panic");
        default_hook(info);
    }));
    Ok(guard)
}

fn file_appender() -> Option<tracing_appender::rolling::RollingFileAppender> {
    let dir = kinora_platform::paths::log_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("kinora")
        .filename_suffix("log")
        .max_log_files(7)
        .build(dir)
        .ok()
}
