use aether_engine::{EngineCommand, EngineHandle};
use std::path::PathBuf;
use tracing::{info, warn};

#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

fn socket_path() -> PathBuf {
    std::env::temp_dir().join("aether-player-ipc.sock")
}

/// Attempts to forward a file/URL open request to an already-running Aether instance.
/// Returns `true` if another instance accepted the request (caller should exit).
#[cfg(unix)]
pub fn try_forward_to_existing(uri: &str, start_secs: Option<f64>) -> bool {
    let path = socket_path();
    let Ok(mut stream) = UnixStream::connect(&path) else {
        return false;
    };
    let payload = match start_secs {
        Some(secs) => format!("LOAD_AT {secs:.3} {uri}\n"),
        None => format!("LOAD {uri}\n"),
    };
    if stream.write_all(payload.as_bytes()).is_ok() {
        info!(%uri, "Forwarded media target to existing Aether Player instance");
        return true;
    }
    false
}

#[cfg(not(unix))]
pub fn try_forward_to_existing(_uri: &str, _start_secs: Option<f64>) -> bool {
    false
}

/// Starts a background listener thread that routes OS file-open requests into `engine`.
#[cfg(unix)]
pub fn spawn_listener(engine: EngineHandle) {
    let path = socket_path();
    if path.exists() {
        let _ = std::fs::remove_file(&path);
    }
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(err) => {
            warn!(%err, "unable to bind single-instance IPC socket");
            return;
        }
    };

    let _ = std::thread::Builder::new()
        .name("aether-ipc".into())
        .spawn(move || {
            for conn in listener.incoming().flatten() {
                let mut reader = BufReader::new(conn);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok() {
                    let trimmed = line.trim();
                    if let Some(rest) = trimmed.strip_prefix("LOAD_AT ") {
                        if let Some((secs_str, uri)) = rest.split_once(' ') {
                            let start_secs = secs_str.parse::<f64>().ok();
                            let _ = engine.try_send(EngineCommand::Load {
                                uri: uri.to_string(),
                                start_secs,
                            });
                        }
                    } else if let Some(uri) = trimmed.strip_prefix("LOAD ") {
                        let _ = engine.try_send(EngineCommand::Load {
                            uri: uri.to_string(),
                            start_secs: None,
                        });
                    }
                }
            }
        });
}

#[cfg(not(unix))]
pub fn spawn_listener(_engine: EngineHandle) {}
