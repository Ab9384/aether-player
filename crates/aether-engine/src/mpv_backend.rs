use aether_core::{
    AetherConfig, AetherError, AspectRatio, MediaTrack, PlaybackSnapshot, PlaybackStatus, Result,
    TrackKind, VideoAdjustments,
};
use libmpv2::events::{Event, PropertyData};
use libmpv2::mpv_node::MpvNode;
use libmpv2::{Format, Mpv};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, watch};
use tracing::{debug, info, warn};

use crate::render::SwRenderContext;
use crate::{EngineCommand, EngineEvent, SeekMode, VideoFrameBuffer};

const EQ_FREQUENCIES: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/// Quotes an argument safely for `mpv_command_string`.
fn quote_mpv_arg(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

pub struct MpvBackend {
    mpv: Mpv,
    render_ctx: SwRenderContext,
    render_width: u32,
    render_height: u32,
    max_volume: f64,
    last_stats_poll: Instant,
}

impl MpvBackend {
    pub fn new(config: &AetherConfig) -> Result<Self> {
        let hwdec_value = if config.hardware_decoding {
            "auto-safe"
        } else {
            "no"
        };

        let mpv = Mpv::with_initializer(|init| {
            init.set_option("vo", "libmpv")?;
            init.set_option("hwdec", hwdec_value)?;
            init.set_option("keep-open", "yes")?;
            init.set_option("audio-pitch-correction", "yes")?;
            init.set_option("ytdl", "yes")?;
            init.set_option("sub-auto", "fuzzy")?;
            init.set_option("volume-max", config.max_volume)?;
            init.set_option("volume", config.default_volume)?;
            init.set_option("sub-font-size", i64::from(config.subtitle_font_size))?;
            init.set_option("osc", "no")?;
            init.set_option("osd-level", 0_i64)?;
            Ok(())
        })
        .map_err(|err| AetherError::Engine(format!("failed to initialize libmpv: {err}")))?;

        let render_ctx = SwRenderContext::new(mpv.ctx.as_ptr())?;

        // Observe core playback properties for reactive UI updates.
        let ev = mpv.event_context();
        let _ = ev.observe_property("time-pos", Format::Double, 1);
        let _ = ev.observe_property("duration", Format::Double, 2);
        let _ = ev.observe_property("pause", Format::Flag, 3);
        let _ = ev.observe_property("paused-for-cache", Format::Flag, 4);
        let _ = ev.observe_property("volume", Format::Double, 5);
        let _ = ev.observe_property("mute", Format::Flag, 6);
        let _ = ev.observe_property("speed", Format::Double, 7);
        let _ = ev.observe_property("media-title", Format::String, 8);
        let _ = ev.observe_property("audio-delay", Format::Double, 9);
        let _ = ev.observe_property("sub-delay", Format::Double, 10);
        let _ = ev.observe_property("track-list", Format::Node, 11);

        info!(hwdec = hwdec_value, "libmpv backend initialized");

        Ok(Self {
            mpv,
            render_ctx,
            render_width: 1280,
            render_height: 720,
            max_volume: config.max_volume,
            last_stats_poll: Instant::now(),
        })
    }

    pub fn run_loop(
        &mut self,
        mut cmd_rx: mpsc::Receiver<EngineCommand>,
        state_tx: &watch::Sender<PlaybackSnapshot>,
        event_tx: &broadcast::Sender<EngineEvent>,
        frame_buffer: &VideoFrameBuffer,
        snapshot: &mut PlaybackSnapshot,
    ) {
        loop {
            // 1. Drain all queued UI commands without blocking.
            let mut should_shutdown = false;
            loop {
                match cmd_rx.try_recv() {
                    Ok(EngineCommand::Shutdown) => {
                        should_shutdown = true;
                        break;
                    }
                    Ok(cmd) => {
                        self.handle_command(cmd, snapshot, event_tx);
                    }
                    Err(mpsc::error::TryRecvError::Empty) => break,
                    Err(mpsc::error::TryRecvError::Disconnected) => {
                        should_shutdown = true;
                        break;
                    }
                }
            }
            if should_shutdown {
                info!("libmpv backend shutting down");
                break;
            }

            // 2. Drain mpv events (brief wait of 4ms keeps CPU idle low while maintaining 120Hz responsiveness).
            let mut state_dirty = false;
            let mut timeout = if self.render_ctx.has_pending_frame() {
                0.0
            } else {
                0.004
            };
            while let Some(ev_res) = self.mpv.event_context_mut().wait_event(timeout) {
                timeout = 0.0;
                match ev_res {
                    Ok(ev) => {
                        if handle_mpv_event(ev, snapshot, event_tx) {
                            state_dirty = true;
                        }
                    }
                    Err(err) => {
                        warn!(?err, "mpv event error");
                    }
                }
            }

            // 3. Render new video frame into shared RGBA buffer for wgpu upload.
            if self.render_ctx.render_if_ready(
                self.render_width,
                self.render_height,
                frame_buffer,
            ) {
                let ambient = frame_buffer.ambient_rgb();
                if ambient != snapshot.ambient_rgb {
                    snapshot.ambient_rgb = ambient;
                    state_dirty = true;
                }
                let _ = event_tx.send(EngineEvent::FrameReady);
            }

            // 4. Refresh codec/FPS/bitrate stats at ~2Hz while active.
            if self.last_stats_poll.elapsed() >= Duration::from_millis(500)
                && matches!(
                    snapshot.status,
                    PlaybackStatus::Playing | PlaybackStatus::Paused | PlaybackStatus::Buffering
                )
            {
                self.poll_media_stats(snapshot);
                self.last_stats_poll = Instant::now();
                state_dirty = true;
            }

            if state_dirty {
                let _ = state_tx.send(snapshot.clone());
            }
        }
    }

    fn handle_command(
        &mut self,
        cmd: EngineCommand,
        snapshot: &mut PlaybackSnapshot,
        event_tx: &broadcast::Sender<EngineEvent>,
    ) {
        debug!(?cmd, "mpv executing command");
        let res: std::result::Result<(), String> = match cmd {
            EngineCommand::Load { uri, start_secs } => {
                snapshot.media_uri = Some(uri.clone());
                snapshot.status = PlaybackStatus::Loading;
                let quoted = quote_mpv_arg(&uri);
                let load_res = self
                    .mpv
                    .command("loadfile", &[&quoted, "replace"])
                    .map_err(|e| format!("failed to load media: {e}"));
                if load_res.is_ok() {
                    let _ = self.mpv.set_property("pause", false);
                    if let Some(secs) = start_secs.filter(|s| *s > 0.0) {
                        let secs_str = format!("{secs:.3}");
                        let _ = self.mpv.command("seek", &[&secs_str, "absolute"]);
                    }
                }
                load_res
            }
            EngineCommand::TogglePause => self
                .mpv
                .command("cycle", &["pause"])
                .map_err(|e| e.to_string()),
            EngineCommand::SetPaused(paused) => self
                .mpv
                .set_property("pause", paused)
                .map_err(|e| e.to_string()),
            EngineCommand::Stop => {
                snapshot.status = PlaybackStatus::Idle;
                snapshot.position_secs = 0.0;
                self.mpv.command("stop", &[]).map_err(|e| e.to_string())
            }
            EngineCommand::Seek { seconds, mode } => {
                let mode_str = match mode {
                    SeekMode::Relative => "relative",
                    SeekMode::Absolute => "absolute",
                    SeekMode::Exact => "absolute+exact",
                };
                let secs_str = format!("{seconds:.3}");
                self.mpv
                    .command("seek", &[&secs_str, mode_str])
                    .map_err(|e| e.to_string())
            }
            EngineCommand::FrameStepForward => self
                .mpv
                .command("frame-step", &[])
                .map_err(|e| e.to_string()),
            EngineCommand::FrameStepBackward => self
                .mpv
                .command("frame-back-step", &[])
                .map_err(|e| e.to_string()),
            EngineCommand::SetVolume(vol) => self
                .mpv
                .set_property("volume", vol.clamp(0.0, self.max_volume))
                .map_err(|e| e.to_string()),
            EngineCommand::SetMuted(muted) => self
                .mpv
                .set_property("mute", muted)
                .map_err(|e| e.to_string()),
            EngineCommand::SetSpeed(speed) => self
                .mpv
                .set_property("speed", speed.clamp(0.25, 4.0))
                .map_err(|e| e.to_string()),
            EngineCommand::SetAbLoopA => self
                .mpv
                .set_property("ab-loop-a", snapshot.position_secs)
                .map_err(|e| e.to_string()),
            EngineCommand::SetAbLoopB => self
                .mpv
                .set_property("ab-loop-b", snapshot.position_secs)
                .map_err(|e| e.to_string()),
            EngineCommand::ClearAbLoop => {
                let _ = self.mpv.set_property("ab-loop-a", "no");
                self.mpv
                    .set_property("ab-loop-b", "no")
                    .map_err(|e| e.to_string())
            }
            EngineCommand::SelectAudioTrack(id) => {
                self.mpv.set_property("aid", id).map_err(|e| e.to_string())
            }
            EngineCommand::SelectSubtitleTrack(Some(id)) => {
                self.mpv.set_property("sid", id).map_err(|e| e.to_string())
            }
            EngineCommand::SelectSubtitleTrack(None) => self
                .mpv
                .set_property("sid", "no")
                .map_err(|e| e.to_string()),
            EngineCommand::AddExternalSubtitle(path) => {
                let quoted = quote_mpv_arg(&path.to_string_lossy());
                self.mpv
                    .command("sub-add", &[&quoted, "select"])
                    .map_err(|e| e.to_string())
            }
            EngineCommand::SetAudioDelayMs(ms) => self
                .mpv
                .set_property("audio-delay", (ms as f64) / 1000.0)
                .map_err(|e| e.to_string()),
            EngineCommand::SetSubtitleDelayMs(ms) => self
                .mpv
                .set_property("sub-delay", (ms as f64) / 1000.0)
                .map_err(|e| e.to_string()),
            EngineCommand::SetSubtitleStyle {
                font_size,
                opacity,
                pos,
            } => {
                let _ = self.mpv.set_property("sub-font-size", i64::from(font_size));
                let _ = self.mpv.set_property("sub-pos", i64::from(pos.min(100)));
                let alpha = opacity.clamp(0.1, 1.0);
                let color = format!("1.0/1.0/1.0/{alpha:.2}");
                self.mpv
                    .set_property("sub-color", color.as_str())
                    .map_err(|e| e.to_string())
            }
            EngineCommand::SetHardwareDecoding(enabled) => self
                .mpv
                .set_property("hwdec", if enabled { "auto-safe" } else { "no" })
                .map_err(|e| e.to_string()),
            EngineCommand::SetVideoAdjustments(adj) => self.apply_video_adjustments(adj),
            EngineCommand::SetEqualizer {
                preamp_db,
                band_gains_db,
            } => self.apply_equalizer(preamp_db, band_gains_db),
            EngineCommand::SetRenderSize { width, height } => {
                self.render_width = width.clamp(160, 3840);
                self.render_height = height.clamp(90, 2160);
                Ok(())
            }
            EngineCommand::Screenshot { output_path } => {
                let quoted = quote_mpv_arg(&output_path.to_string_lossy());
                self.mpv
                    .command("screenshot-to-file", &[&quoted, "subtitles"])
                    .map_err(|e| e.to_string())
            }
            EngineCommand::Shutdown => Ok(()),
        };

        if let Err(message) = res {
            warn!(%message, "mpv command failed");
            let _ = event_tx.send(EngineEvent::Toast {
                message,
                is_error: true,
            });
        }
    }

    fn apply_video_adjustments(
        &self,
        adj: VideoAdjustments,
    ) -> std::result::Result<(), String> {
        let _ = self.mpv.set_property("brightness", f64::from(adj.brightness));
        let _ = self.mpv.set_property("contrast", f64::from(adj.contrast));
        let _ = self.mpv.set_property("saturation", f64::from(adj.saturation));
        let _ = self.mpv.set_property("gamma", f64::from(adj.gamma));
        let _ = self.mpv.set_property("hue", f64::from(adj.hue));
        let _ = self
            .mpv
            .set_property("deinterlace", if adj.deinterlace { "yes" } else { "no" });
        let aspect = match adj.aspect_ratio {
            AspectRatio::Auto => "-1",
            AspectRatio::Ratio16x9 => "16:9",
            AspectRatio::Ratio4x3 => "4:3",
            AspectRatio::Ratio239x100 => "2.39:1",
            AspectRatio::Fill => "-1",
        };
        let _ = self.mpv.set_property("video-aspect-override", aspect);
        let _ = self
            .mpv
            .set_property("panscan", if adj.aspect_ratio == AspectRatio::Fill { 1.0 } else { 0.0 });
        self.mpv
            .set_property("video-rotate", i64::from(adj.rotation_deg.rem_euclid(360)))
            .map_err(|e| e.to_string())
    }

    fn apply_equalizer(
        &self,
        preamp_db: f32,
        band_gains_db: [f32; 10],
    ) -> std::result::Result<(), String> {
        let all_flat = preamp_db.abs() < 0.05 && band_gains_db.iter().all(|g| g.abs() < 0.05);
        if all_flat {
            return self.mpv.set_property("af", "").map_err(|e| e.to_string());
        }
        let mut filters = Vec::with_capacity(11);
        if preamp_db.abs() >= 0.05 {
            filters.push(format!("volume={preamp_db:.1}dB"));
        }
        for (freq, gain) in EQ_FREQUENCIES.iter().zip(band_gains_db.iter()) {
            if gain.abs() >= 0.05 {
                filters.push(format!("equalizer=f={freq}:t=q:w=1.4:g={gain:.1}"));
            }
        }
        let chain = format!("lavfi=[{}]", filters.join(","));
        self.mpv
            .set_property("af", chain.as_str())
            .map_err(|e| e.to_string())
    }

    fn poll_media_stats(&self, snapshot: &mut PlaybackSnapshot) {
        let stats = &mut snapshot.stats;
        if let Ok(fps) = self.mpv.get_property::<f64>("estimated-vf-fps") {
            stats.fps = fps;
        }
        if let Ok(dropped) = self.mpv.get_property::<i64>("frame-drop-count") {
            stats.dropped_frames = dropped.max(0) as u64;
        }
        if let Ok(w) = self.mpv.get_property::<i64>("video-params/w") {
            stats.width = w.max(0) as u32;
        }
        if let Ok(h) = self.mpv.get_property::<i64>("video-params/h") {
            stats.height = h.max(0) as u32;
        }
        if let Ok(vb) = self.mpv.get_property::<f64>("video-bitrate") {
            stats.video_bitrate_kbps = (vb / 1000.0).max(0.0) as u64;
        }
        if let Ok(ab) = self.mpv.get_property::<f64>("audio-bitrate") {
            stats.audio_bitrate_kbps = (ab / 1000.0).max(0.0) as u64;
        }
        if let Ok(vc) = self.mpv.get_property::<String>("video-codec") {
            stats.video_codec = vc;
        }
        if let Ok(ac) = self.mpv.get_property::<String>("audio-codec-name") {
            stats.audio_codec = ac;
        }
        if let Ok(hw) = self.mpv.get_property::<String>("hwdec-current") {
            stats.hwdec_current = hw;
        }
        if let Ok(av) = self.mpv.get_property::<f64>("avsync") {
            stats.av_sync_ms = av * 1000.0;
        }
    }
}

fn handle_mpv_event(
    event: Event<'_>,
    snapshot: &mut PlaybackSnapshot,
    event_tx: &broadcast::Sender<EngineEvent>,
) -> bool {
    match event {
        Event::FileLoaded => {
            let title = snapshot
                .media_title
                .clone()
                .or_else(|| {
                    snapshot.media_uri.as_deref().map(|uri| {
                        std::path::Path::new(uri)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(uri)
                            .to_string()
                    })
                })
                .unwrap_or_else(|| "Untitled Media".into());
            snapshot.media_title = Some(title.clone());
            snapshot.status = PlaybackStatus::Playing;
            let uri = snapshot.media_uri.clone().unwrap_or_default();
            let _ = event_tx.send(EngineEvent::FileLoaded { uri, title });
            true
        }
        Event::EndFile(reason) => {
            snapshot.status = PlaybackStatus::Ended;
            let _ = event_tx.send(EngineEvent::EndOfFile {
                reason: format!("{reason:?}"),
            });
            true
        }
        Event::PropertyChange { name, change, .. } => match (name, change) {
            ("time-pos", PropertyData::Double(pos)) => {
                snapshot.position_secs = pos.max(0.0);
                true
            }
            ("duration", PropertyData::Double(dur)) => {
                snapshot.duration_secs = dur.max(0.0);
                true
            }
            ("pause", PropertyData::Flag(paused)) => {
                if snapshot.status != PlaybackStatus::Idle {
                    snapshot.status = if paused {
                        PlaybackStatus::Paused
                    } else {
                        PlaybackStatus::Playing
                    };
                }
                true
            }
            ("paused-for-cache", PropertyData::Flag(buffering)) => {
                if buffering {
                    snapshot.status = PlaybackStatus::Buffering;
                } else if snapshot.status == PlaybackStatus::Buffering {
                    snapshot.status = PlaybackStatus::Playing;
                }
                true
            }
            ("volume", PropertyData::Double(vol)) => {
                snapshot.volume = vol;
                true
            }
            ("mute", PropertyData::Flag(muted)) => {
                snapshot.muted = muted;
                true
            }
            ("speed", PropertyData::Double(speed)) => {
                snapshot.speed = speed;
                true
            }
            ("media-title", PropertyData::Str(title)) => {
                snapshot.media_title = Some(title.to_string());
                true
            }
            ("audio-delay", PropertyData::Double(delay_secs)) => {
                snapshot.audio_delay_ms = (delay_secs * 1000.0).round() as i64;
                true
            }
            ("sub-delay", PropertyData::Double(delay_secs)) => {
                snapshot.subtitle_delay_ms = (delay_secs * 1000.0).round() as i64;
                true
            }
            ("track-list", PropertyData::Node(node)) => {
                snapshot.tracks = parse_track_list(node);
                true
            }
            _ => false,
        },
        _ => false,
    }
}

fn parse_track_list(node: MpvNode) -> Vec<MediaTrack> {
    let Some(array) = node.array() else {
        return Vec::new();
    };
    let mut tracks = Vec::new();
    for item in array {
        let Some(map_iter) = item.map() else {
            continue;
        };
        let map: HashMap<String, MpvNode> = map_iter.collect();
        let kind = match map.get("type").and_then(MpvNode::str) {
            Some("video") => TrackKind::Video,
            Some("audio") => TrackKind::Audio,
            Some("sub") => TrackKind::Subtitle,
            _ => continue,
        };
        let Some(id) = map.get("id").and_then(MpvNode::i64) else {
            continue;
        };
        tracks.push(MediaTrack {
            id,
            kind,
            title: map.get("title").and_then(MpvNode::str).map(str::to_owned),
            language: map.get("lang").and_then(MpvNode::str).map(str::to_owned),
            codec: map.get("codec").and_then(MpvNode::str).map(str::to_owned),
            selected: map.get("selected").and_then(MpvNode::bool).unwrap_or(false),
            external: map.get("external").and_then(MpvNode::bool).unwrap_or(false),
        });
    }
    tracks
}
