use aether_core::{AetherConfig, AetherError, PlaybackSnapshot, PlaybackStatus, Result};
use tokio::sync::{broadcast, mpsc, watch};
use tracing::{debug, info, warn};

use crate::{EngineCommand, EngineEvent, VideoFrameBuffer};

/// Cloneable async handle used by the UI and IPC layers to drive `AetherEngine`.
#[derive(Debug, Clone)]
pub struct EngineHandle {
    cmd_tx: mpsc::Sender<EngineCommand>,
    state_rx: watch::Receiver<PlaybackSnapshot>,
    event_tx: broadcast::Sender<EngineEvent>,
    frame_buffer: VideoFrameBuffer,
}

impl EngineHandle {
    pub async fn send(&self, cmd: EngineCommand) -> Result<()> {
        self.cmd_tx
            .send(cmd)
            .await
            .map_err(|_| AetherError::ChannelClosed("engine command channel"))
    }

    pub fn try_send(&self, cmd: EngineCommand) -> Result<()> {
        self.cmd_tx
            .try_send(cmd)
            .map_err(|_| AetherError::ChannelClosed("engine command channel"))
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        self.state_rx.borrow().clone()
    }

    pub fn subscribe_state(&self) -> watch::Receiver<PlaybackSnapshot> {
        self.state_rx.clone()
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<EngineEvent> {
        self.event_tx.subscribe()
    }

    pub fn frame_buffer(&self) -> &VideoFrameBuffer {
        &self.frame_buffer
    }
}

/// Async-friendly actor owning the `libmpv` instance on a dedicated worker thread.
#[derive(Debug)]
pub struct AetherEngine;

impl AetherEngine {
    pub fn spawn(config: AetherConfig) -> Result<EngineHandle> {
        let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCommand>(128);
        let initial = PlaybackSnapshot {
            volume: config.default_volume,
            ..PlaybackSnapshot::default()
        };
        let (state_tx, state_rx) = watch::channel(initial.clone());
        let (event_tx, _) = broadcast::channel(64);
        let frame_buffer = VideoFrameBuffer::new();

        let event_tx_worker = event_tx.clone();
        let frame_buffer_worker = frame_buffer.clone();
        std::thread::Builder::new()
            .name("aether-engine".into())
            .spawn(move || {
                let mut snapshot = initial;

                #[cfg(feature = "mpv")]
                match crate::mpv_backend::MpvBackend::new(&config) {
                    Ok(mut backend) => {
                        backend.run_loop(
                            cmd_rx,
                            &state_tx,
                            &event_tx_worker,
                            &frame_buffer_worker,
                            &mut snapshot,
                        );
                        return;
                    }
                    Err(err) => {
                        warn!(%err, "failed to initialize libmpv; falling back to mock engine");
                        let _ = event_tx_worker.send(EngineEvent::Toast {
                            message: format!("Media engine fallback: {err}"),
                            is_error: true,
                        });
                    }
                }

                run_mock_loop(cmd_rx, &state_tx, &event_tx_worker, &config, &mut snapshot);
            })?;

        Ok(EngineHandle {
            cmd_tx,
            state_rx,
            event_tx,
            frame_buffer,
        })
    }
}

fn run_mock_loop(
    mut cmd_rx: mpsc::Receiver<EngineCommand>,
    state_tx: &watch::Sender<PlaybackSnapshot>,
    event_tx: &broadcast::Sender<EngineEvent>,
    config: &AetherConfig,
    snapshot: &mut PlaybackSnapshot,
) {
    info!("AetherEngine mock loop started");
    while let Some(cmd) = cmd_rx.blocking_recv() {
        debug!(?cmd, "mock engine received command");
        match cmd {
            EngineCommand::Load { uri, start_secs } => {
                let title = std::path::Path::new(&uri)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&uri)
                    .to_string();
                snapshot.media_uri = Some(uri.clone());
                snapshot.media_title = Some(title.clone());
                snapshot.position_secs = start_secs.unwrap_or(0.0);
                snapshot.status = PlaybackStatus::Playing;
                let _ = state_tx.send(snapshot.clone());
                let _ = event_tx.send(EngineEvent::FileLoaded { uri, title });
            }
            EngineCommand::TogglePause => {
                snapshot.status = match snapshot.status {
                    PlaybackStatus::Playing => PlaybackStatus::Paused,
                    PlaybackStatus::Paused | PlaybackStatus::Loading => PlaybackStatus::Playing,
                    other => other,
                };
                let _ = state_tx.send(snapshot.clone());
            }
            EngineCommand::SetPaused(paused) => {
                snapshot.status = if paused {
                    PlaybackStatus::Paused
                } else {
                    PlaybackStatus::Playing
                };
                let _ = state_tx.send(snapshot.clone());
            }
            EngineCommand::Stop => {
                snapshot.status = PlaybackStatus::Idle;
                snapshot.position_secs = 0.0;
                let _ = state_tx.send(snapshot.clone());
            }
            EngineCommand::SetVolume(vol) => {
                snapshot.volume = vol.clamp(0.0, config.max_volume);
                let _ = state_tx.send(snapshot.clone());
            }
            EngineCommand::SetMuted(muted) => {
                snapshot.muted = muted;
                let _ = state_tx.send(snapshot.clone());
            }
            EngineCommand::SetSpeed(speed) => {
                snapshot.speed = speed.clamp(0.25, 4.0);
                let _ = state_tx.send(snapshot.clone());
            }
            EngineCommand::Shutdown => break,
            _ => {}
        }
    }
}
