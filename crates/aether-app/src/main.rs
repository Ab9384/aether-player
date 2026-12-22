mod ipc;

use aether_core::AetherConfig;
use aether_engine::AetherEngine;
use aether_ui::LaunchOptions;
use anyhow::Result;
use clap::Parser;
use tracing::info;
use tracing_subscriber::EnvFilter;

/// Aether Player — Ultra-fast, hardware-accelerated media player with Liquid Glass UI.
#[derive(Debug, Parser)]
#[command(name = "aether", version, about)]
struct Cli {
    /// Local media file path or network stream URL (HTTP/S, RTSP, HLS, etc.)
    target: Option<String>,

    /// Launch directly in fullscreen mode
    #[arg(short, long)]
    fullscreen: bool,

    /// Start playback at a timestamp (e.g. `00:02:15` or seconds `135`)
    #[arg(long)]
    start_time: Option<String>,

    /// Disable hardware-accelerated video decoding
    #[arg(long)]
    no_hwdec: bool,

    /// Force a new window instead of routing to an existing instance
    #[arg(long)]
    new_instance: bool,
}

fn parse_timestamp(input: &str) -> Option<f64> {
    if let Ok(secs) = input.parse::<f64>() {
        return Some(secs.max(0.0));
    }
    let parts: Vec<&str> = input.split(':').collect();
    match parts.as_slice() {
        [m, s] => Some(m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?),
        [h, m, s] => Some(
            h.parse::<f64>().ok()? * 3600.0
                + m.parse::<f64>().ok()? * 60.0
                + s.parse::<f64>().ok()?,
        ),
        _ => None,
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let start_secs = cli.start_time.as_deref().and_then(parse_timestamp);

    if !cli.new_instance {
        if let Some(uri) = cli.target.as_deref() {
            if ipc::try_forward_to_existing(uri, start_secs) {
                return Ok(());
            }
        }
    }

    let mut config = AetherConfig::default_path()
        .and_then(|path| AetherConfig::load(&path))
        .unwrap_or_default();

    if cli.no_hwdec {
        config.hardware_decoding = false;
    }

    info!(
        target = ?cli.target,
        fullscreen = cli.fullscreen,
        hwdec = config.hardware_decoding,
        "Launching Aether Player"
    );

    let engine = AetherEngine::spawn(config.clone())?;
    ipc::spawn_listener(engine.clone());

    let launch = LaunchOptions {
        initial_uri: cli.target,
        start_secs,
        fullscreen: cli.fullscreen,
    };

    aether_ui::run(config, engine, launch)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::parse_timestamp;

    #[test]
    fn parses_seconds_and_hms() {
        assert_eq!(parse_timestamp("135"), Some(135.0));
        assert_eq!(parse_timestamp("02:15"), Some(135.0));
        assert_eq!(parse_timestamp("01:02:15"), Some(3735.0));
        assert_eq!(parse_timestamp("invalid"), None);
    }
}
