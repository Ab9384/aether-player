use aether_core::storage::HistoryEntry;
use aether_core::{
    AetherConfig, AspectRatio, EqualizerPreset, MediaStore, PlaybackSnapshot, PlaybackStatus,
    PlaylistItem, RepeatMode, VideoAdjustments,
};
use aether_engine::{EngineCommand, EngineEvent, EngineHandle, SeekMode};
use iced::event::{self, Event};
use iced::keyboard::{self, key::Named, Key};
use iced::mouse;
use iced::time;
use iced::widget::{
    button, column, container, mouse_area, row, shader, slider, stack, text, Space,
};
use iced::window;
use iced::{Alignment, Element, Length, Padding, Size, Subscription, Task, Theme};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use tracing::warn;

use crate::panels::{
    eq_preset_gains, format_time, view_equalizer_popover, view_idle_home, view_playlist_drawer,
    view_stats_overlay, view_stream_modal, view_video_tracks_popover,
};
use crate::shader::{GlassRegion, VideoGlassProgram};
use crate::theme::LiquidGlassPalette;

const SPEED_STEPS: [f64; 9] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];

#[derive(Debug, Clone, Default)]
pub struct LaunchOptions {
    pub initial_uri: Option<String>,
    pub start_secs: Option<f64>,
    pub fullscreen: bool,
}

#[derive(Debug, Clone)]
pub struct ToastNotice {
    pub message: String,
    pub is_error: bool,
    pub created_at: Instant,
}

#[derive(Debug, Clone)]
pub enum Message {
    Tick(Instant),
    WindowEvent(Event),
    OpenFileDialog,
    FilesSelected(Vec<PathBuf>),
    OpenSubtitleDialog,
    SubtitleSelected(Option<PathBuf>),
    ToggleStreamModal,
    StreamUrlChanged(String),
    SubmitStreamUrl,
    ResumeHistoryItem(String, f64),
    TogglePlayPause,
    Stop,
    SeekRelative(f64),
    ScrubChanged(f64),
    ScrubReleased,
    FrameStepForward,
    FrameStepBackward,
    CycleSpeed,
    AdjustSpeed(f64),
    SetVolume(f64),
    ToggleMute,
    SetAbLoopA,
    SetAbLoopB,
    ClearAbLoop,
    TakeScreenshot,
    ToggleStats,
    TogglePlaylist,
    ToggleEqualizer,
    ToggleVideoPanel,
    PlaylistFilterChanged(String),
    PlayPlaylistIndex(usize),
    RemovePlaylistIndex(usize),
    ToggleShuffle,
    CycleRepeatMode,
    ExportPlaylistM3u,
    SelectEqPreset(EqualizerPreset),
    SetEqPreamp(f32),
    SetEqBand(usize, f32),
    SelectAudioTrack(i64),
    SelectSubtitleTrack(Option<i64>),
    ToggleHardwareDecoding,
    ToggleDeinterlace,
    RotateVideo90,
    SetAspectRatio(AspectRatio),
    SetBrightness(f32),
    SetContrast(f32),
    SetSaturation(f32),
    SetGamma(f32),
    ResetVideoAdjustments,
    WindowDrag,
    WindowMinimize,
    WindowToggleMaximize,
    WindowToggleFullscreen,
    WindowTogglePip,
    WindowClose,
}

struct AetherApp {
    config: AetherConfig,
    engine: EngineHandle,
    event_rx: broadcast::Receiver<EngineEvent>,
    store: Option<MediaStore>,
    recent_history: Vec<HistoryEntry>,
    snapshot: PlaybackSnapshot,
    palette: LiquidGlassPalette,
    started_at: Instant,
    last_activity: Instant,
    last_history_save: Instant,
    hud_opacity: f32,
    window_size: Size,
    is_fullscreen: bool,
    is_always_on_top: bool,
    scrub_position: Option<f64>,
    // Phase 4 panels & state
    show_stats: bool,
    show_playlist: bool,
    show_equalizer: bool,
    show_video_panel: bool,
    show_stream_modal: bool,
    stream_url_input: String,
    playlist: Vec<PlaylistItem>,
    playlist_index: Option<usize>,
    playlist_filter: String,
    shuffle: bool,
    repeat_mode: RepeatMode,
    eq_preset: EqualizerPreset,
    eq_preamp_db: f32,
    eq_bands: [f32; 10],
    video_adj: VideoAdjustments,
    toast: Option<ToastNotice>,
}

impl AetherApp {
    fn boot(
        config: AetherConfig,
        engine: EngineHandle,
        launch: LaunchOptions,
    ) -> (Self, Task<Message>) {
        let event_rx = engine.subscribe_events();
        let snapshot = engine.snapshot();
        let palette = LiquidGlassPalette::from_ambient(snapshot.ambient_rgb);
        let store = MediaStore::default_path()
            .and_then(|p| MediaStore::open(&p))
            .ok();
        let recent_history = store
            .as_ref()
            .and_then(|s| s.recent_history(8).ok())
            .unwrap_or_default();

        let mut playlist = Vec::new();
        let mut playlist_index = None;
        if let Some(uri) = launch.initial_uri {
            playlist.push(PlaylistItem::from_uri(uri.clone()));
            playlist_index = Some(0);
            if let Err(err) = engine.try_send(EngineCommand::Load {
                uri,
                start_secs: launch.start_secs,
            }) {
                warn!(%err, "failed to enqueue initial media URI");
            }
        }

        let now = Instant::now();
        let app = Self {
            config,
            engine,
            event_rx,
            store,
            recent_history,
            snapshot,
            palette,
            started_at: now,
            last_activity: now,
            last_history_save: now,
            hud_opacity: 1.0,
            window_size: Size::new(1280.0, 760.0),
            is_fullscreen: launch.fullscreen,
            is_always_on_top: false,
            scrub_position: None,
            show_stats: false,
            show_playlist: false,
            show_equalizer: false,
            show_video_panel: false,
            show_stream_modal: false,
            stream_url_input: String::new(),
            playlist,
            playlist_index,
            playlist_filter: String::new(),
            shuffle: false,
            repeat_mode: RepeatMode::Off,
            eq_preset: EqualizerPreset::Flat,
            eq_preamp_db: 0.0,
            eq_bands: [0.0; 10],
            video_adj: VideoAdjustments::default(),
            toast: None,
        };

        let init_task = if launch.fullscreen {
            window::get_latest().and_then(|id| window::change_mode(id, window::Mode::Fullscreen))
        } else {
            Task::none()
        };
        (app, init_task)
    }

    fn title(&self) -> String {
        match &self.snapshot.media_title {
            Some(title) => format!("{title} — Aether Player"),
            None => "Aether Player".to_string(),
        }
    }

    fn push_toast(&mut self, message: impl Into<String>, is_error: bool) {
        self.toast = Some(ToastNotice {
            message: message.into(),
            is_error,
            created_at: Instant::now(),
        });
    }

    fn save_current_progress(&mut self) {
        if let (Some(store), Some(uri)) = (&self.store, self.snapshot.media_uri.as_deref()) {
            let title = self
                .snapshot
                .media_title
                .as_deref()
                .unwrap_or(uri);
            if self.snapshot.duration_secs > 5.0 {
                let _ = store.upsert_progress(
                    uri,
                    title,
                    self.snapshot.position_secs,
                    self.snapshot.duration_secs,
                );
                if let Ok(hist) = store.recent_history(8) {
                    self.recent_history = hist;
                }
            }
        }
    }

    fn load_uri(&mut self, uri: String, start_secs: Option<f64>) {
        self.save_current_progress();
        let existing = self.playlist.iter().position(|item| item.uri == uri);
        let idx = match existing {
            Some(i) => i,
            None => {
                self.playlist.push(PlaylistItem::from_uri(uri.clone()));
                self.playlist.len().saturating_sub(1)
            }
        };
        self.playlist_index = Some(idx);
        let _ = self.engine.try_send(EngineCommand::Load { uri, start_secs });
        self.last_activity = Instant::now();
    }

    fn advance_playlist(&mut self) {
        if self.playlist.is_empty() {
            return;
        }
        match self.repeat_mode {
            RepeatMode::One => {
                if let Some(idx) = self.playlist_index {
                    if let Some(item) = self.playlist.get(idx) {
                        let uri = item.uri.clone();
                        let _ = self.engine.try_send(EngineCommand::Load {
                            uri,
                            start_secs: Some(0.0),
                        });
                    }
                }
            }
            RepeatMode::All | RepeatMode::Off => {
                let next_idx = if self.shuffle && self.playlist.len() > 1 {
                    let cur = self.playlist_index.unwrap_or(0);
                    let elapsed = self.started_at.elapsed().subsec_nanos() as usize;
                    let candidate = elapsed % self.playlist.len();
                    if candidate == cur {
                        (cur + 1) % self.playlist.len()
                    } else {
                        candidate
                    }
                } else {
                    match self.playlist_index {
                        Some(i) if i + 1 < self.playlist.len() => i + 1,
                        Some(_) if self.repeat_mode == RepeatMode::All => 0,
                        _ => return,
                    }
                };
                if let Some(item) = self.playlist.get(next_idx) {
                    let uri = item.uri.clone();
                    self.playlist_index = Some(next_idx);
                    let _ = self.engine.try_send(EngineCommand::Load {
                        uri,
                        start_secs: None,
                    });
                }
            }
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick(now) => {
                self.snapshot = self.engine.snapshot();
                if self.config.adaptive_accent {
                    self.palette = LiquidGlassPalette::from_ambient(self.snapshot.ambient_rgb);
                }

                // Drain engine broadcast events
                while let Ok(ev) = self.event_rx.try_recv() {
                    match ev {
                        EngineEvent::Toast { message, is_error } => {
                            self.push_toast(message, is_error);
                        }
                        EngineEvent::EndOfFile { .. } => {
                            self.save_current_progress();
                            self.advance_playlist();
                        }
                        EngineEvent::FileLoaded { title, .. } => {
                            self.push_toast(format!("Playing: {title}"), false);
                        }
                        EngineEvent::FrameReady => {}
                    }
                }

                // Smoothly spring-interpolate HUD opacity (auto-hide after 2.5s while playing)
                let any_panel = self.show_playlist
                    || self.show_equalizer
                    || self.show_video_panel
                    || self.show_stream_modal
                    || self.scrub_position.is_some();
                let should_show_hud = self.snapshot.status != PlaybackStatus::Playing
                    || any_panel
                    || now.duration_since(self.last_activity)
                        < Duration::from_millis(self.config.hud_autohide_ms);
                let target = if should_show_hud { 1.0 } else { 0.0 };
                self.hud_opacity += (target - self.hud_opacity) * 0.16;
                if (target - self.hud_opacity).abs() < 0.01 {
                    self.hud_opacity = target;
                }

                // Auto-dismiss toasts after 3.5s
                if let Some(t) = &self.toast {
                    if now.duration_since(t.created_at) >= Duration::from_millis(3500) {
                        self.toast = None;
                    }
                }

                // Periodically persist resume position every 5s
                if self.snapshot.status == PlaybackStatus::Playing
                    && now.duration_since(self.last_history_save) >= Duration::from_secs(5)
                {
                    self.save_current_progress();
                    self.last_history_save = now;
                }

                Task::none()
            }
            Message::WindowEvent(ev) => self.handle_window_event(ev),
            Message::OpenFileDialog => Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .set_title("Open Media Files")
                        .pick_files()
                        .await
                        .map(|files| files.into_iter().map(|f| f.path().to_path_buf()).collect())
                        .unwrap_or_default()
                },
                Message::FilesSelected,
            ),
            Message::FilesSelected(paths) => {
                if let Some((first, rest)) = paths.split_first() {
                    let first_uri = first.to_string_lossy().into_owned();
                    for extra in rest {
                        self.playlist
                            .push(PlaylistItem::from_uri(extra.to_string_lossy().into_owned()));
                    }
                    self.load_uri(first_uri, None);
                }
                Task::none()
            }
            Message::OpenSubtitleDialog => Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .set_title("Load Subtitle File")
                        .add_filter("Subtitles", &["srt", "ass", "ssa", "vtt", "sub"])
                        .pick_file()
                        .await
                        .map(|f| f.path().to_path_buf())
                },
                Message::SubtitleSelected,
            ),
            Message::SubtitleSelected(Some(path)) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("subtitle")
                    .to_string();
                let _ = self.engine.try_send(EngineCommand::AddExternalSubtitle(path));
                self.push_toast(format!("Loaded subtitle: {name}"), false);
                Task::none()
            }
            Message::SubtitleSelected(None) => Task::none(),
            Message::ToggleStreamModal => {
                self.show_stream_modal = !self.show_stream_modal;
                self.last_activity = Instant::now();
                Task::none()
            }
            Message::StreamUrlChanged(v) => {
                self.stream_url_input = v;
                Task::none()
            }
            Message::SubmitStreamUrl => {
                let url = self.stream_url_input.trim().to_string();
                if !url.is_empty() {
                    self.show_stream_modal = false;
                    self.stream_url_input.clear();
                    self.load_uri(url, None);
                }
                Task::none()
            }
            Message::ResumeHistoryItem(uri, pos) => {
                self.load_uri(uri, Some(pos));
                Task::none()
            }
            Message::TogglePlayPause => {
                let _ = self.engine.try_send(EngineCommand::TogglePause);
                self.last_activity = Instant::now();
                Task::none()
            }
            Message::Stop => {
                self.save_current_progress();
                let _ = self.engine.try_send(EngineCommand::Stop);
                self.last_activity = Instant::now();
                Task::none()
            }
            Message::SeekRelative(delta) => {
                let _ = self.engine.try_send(EngineCommand::Seek {
                    seconds: delta,
                    mode: SeekMode::Relative,
                });
                self.last_activity = Instant::now();
                Task::none()
            }
            Message::ScrubChanged(pos) => {
                self.scrub_position = Some(pos);
                self.last_activity = Instant::now();
                Task::none()
            }
            Message::ScrubReleased => {
                if let Some(pos) = self.scrub_position.take() {
                    let _ = self.engine.try_send(EngineCommand::Seek {
                        seconds: pos,
                        mode: SeekMode::Exact,
                    });
                }
                Task::none()
            }
            Message::FrameStepForward => {
                let _ = self.engine.try_send(EngineCommand::FrameStepForward);
                Task::none()
            }
            Message::FrameStepBackward => {
                let _ = self.engine.try_send(EngineCommand::FrameStepBackward);
                Task::none()
            }
            Message::CycleSpeed => {
                let next = SPEED_STEPS
                    .iter()
                    .copied()
                    .find(|s| *s > self.snapshot.speed + 0.01)
                    .unwrap_or(SPEED_STEPS[0]);
                let _ = self.engine.try_send(EngineCommand::SetSpeed(next));
                self.push_toast(format!("Playback speed: {next:.2}x"), false);
                Task::none()
            }
            Message::AdjustSpeed(delta) => {
                let next = (self.snapshot.speed + delta).clamp(0.25, 4.0);
                let _ = self.engine.try_send(EngineCommand::SetSpeed(next));
                self.push_toast(format!("Playback speed: {next:.2}x"), false);
                Task::none()
            }
            Message::SetVolume(vol) => {
                let _ = self.engine.try_send(EngineCommand::SetVolume(vol));
                self.last_activity = Instant::now();
                Task::none()
            }
            Message::ToggleMute => {
                let muted = !self.snapshot.muted;
                let _ = self.engine.try_send(EngineCommand::SetMuted(muted));
                self.push_toast(if muted { "Muted" } else { "Unmuted" }, false);
                Task::none()
            }
            Message::SetAbLoopA => {
                let _ = self.engine.try_send(EngineCommand::SetAbLoopA);
                self.push_toast(
                    format!("A-B Loop point A: {}", format_time(self.snapshot.position_secs)),
                    false,
                );
                Task::none()
            }
            Message::SetAbLoopB => {
                let _ = self.engine.try_send(EngineCommand::SetAbLoopB);
                self.push_toast(
                    format!("A-B Loop point B: {}", format_time(self.snapshot.position_secs)),
                    false,
                );
                Task::none()
            }
            Message::ClearAbLoop => {
                let _ = self.engine.try_send(EngineCommand::ClearAbLoop);
                self.push_toast("A-B Loop cleared", false);
                Task::none()
            }
            Message::TakeScreenshot => {
                let ts = chrono::Utc::now().format("%Y%m%d_%H%M%S");
                let out = std::env::temp_dir().join(format!("aether_snap_{ts}.png"));
                let msg = format!("Saved snapshot: {}", out.display());
                let _ = self.engine.try_send(EngineCommand::Screenshot { output_path: out });
                self.push_toast(msg, false);
                Task::none()
            }
            Message::ToggleStats => {
                self.show_stats = !self.show_stats;
                Task::none()
            }
            Message::TogglePlaylist => {
                self.show_playlist = !self.show_playlist;
                self.last_activity = Instant::now();
                Task::none()
            }
            Message::ToggleEqualizer => {
                self.show_equalizer = !self.show_equalizer;
                if self.show_equalizer {
                    self.show_video_panel = false;
                }
                self.last_activity = Instant::now();
                Task::none()
            }
            Message::ToggleVideoPanel => {
                self.show_video_panel = !self.show_video_panel;
                if self.show_video_panel {
                    self.show_equalizer = false;
                }
                self.last_activity = Instant::now();
                Task::none()
            }
            Message::PlaylistFilterChanged(q) => {
                self.playlist_filter = q;
                Task::none()
            }
            Message::PlayPlaylistIndex(idx) => {
                if let Some(item) = self.playlist.get(idx) {
                    let uri = item.uri.clone();
                    self.playlist_index = Some(idx);
                    let _ = self.engine.try_send(EngineCommand::Load {
                        uri,
                        start_secs: None,
                    });
                }
                Task::none()
            }
            Message::RemovePlaylistIndex(idx) => {
                if idx < self.playlist.len() {
                    self.playlist.remove(idx);
                    if self.playlist_index == Some(idx) {
                        self.playlist_index = None;
                    }
                }
                Task::none()
            }
            Message::ToggleShuffle => {
                self.shuffle = !self.shuffle;
                Task::none()
            }
            Message::CycleRepeatMode => {
                self.repeat_mode = match self.repeat_mode {
                    RepeatMode::Off => RepeatMode::All,
                    RepeatMode::All => RepeatMode::One,
                    RepeatMode::One => RepeatMode::Off,
                };
                Task::none()
            }
            Message::ExportPlaylistM3u => {
                let mut m3u = String::from("#EXTM3U\n");
                for item in &self.playlist {
                    m3u.push_str(&format!("#EXTINF:-1,{}\n{}\n", item.title, item.uri));
                }
                let out = std::env::temp_dir().join("aether_playlist.m3u8");
                match std::fs::write(&out, m3u) {
                    Ok(()) => self.push_toast(format!("Exported M3U8: {}", out.display()), false),
                    Err(e) => self.push_toast(format!("M3U8 export failed: {e}"), true),
                }
                Task::none()
            }
            Message::SelectEqPreset(preset) => {
                self.eq_preset = preset;
                let (preamp, bands) = eq_preset_gains(preset);
                self.eq_preamp_db = preamp;
                self.eq_bands = bands;
                let _ = self.engine.try_send(EngineCommand::SetEqualizer {
                    preamp_db: preamp,
                    band_gains_db: bands,
                });
                Task::none()
            }
            Message::SetEqPreamp(db) => {
                self.eq_preamp_db = db;
                self.eq_preset = EqualizerPreset::Custom;
                let _ = self.engine.try_send(EngineCommand::SetEqualizer {
                    preamp_db: self.eq_preamp_db,
                    band_gains_db: self.eq_bands,
                });
                Task::none()
            }
            Message::SetEqBand(idx, db) => {
                if let Some(slot) = self.eq_bands.get_mut(idx) {
                    *slot = db;
                }
                self.eq_preset = EqualizerPreset::Custom;
                let _ = self.engine.try_send(EngineCommand::SetEqualizer {
                    preamp_db: self.eq_preamp_db,
                    band_gains_db: self.eq_bands,
                });
                Task::none()
            }
            Message::SelectAudioTrack(id) => {
                let _ = self.engine.try_send(EngineCommand::SelectAudioTrack(id));
                Task::none()
            }
            Message::SelectSubtitleTrack(id) => {
                let _ = self.engine.try_send(EngineCommand::SelectSubtitleTrack(id));
                Task::none()
            }
            Message::ToggleHardwareDecoding => {
                self.config.hardware_decoding = !self.config.hardware_decoding;
                let _ = self
                    .engine
                    .try_send(EngineCommand::SetHardwareDecoding(self.config.hardware_decoding));
                self.push_toast(
                    if self.config.hardware_decoding {
                        "Hardware decoding enabled"
                    } else {
                        "Software decoding enabled"
                    },
                    false,
                );
                Task::none()
            }
            Message::ToggleDeinterlace => {
                self.video_adj.deinterlace = !self.video_adj.deinterlace;
                let _ = self
                    .engine
                    .try_send(EngineCommand::SetVideoAdjustments(self.video_adj));
                Task::none()
            }
            Message::RotateVideo90 => {
                self.video_adj.rotation_deg = (self.video_adj.rotation_deg + 90) % 360;
                let _ = self
                    .engine
                    .try_send(EngineCommand::SetVideoAdjustments(self.video_adj));
                Task::none()
            }
            Message::SetAspectRatio(ratio) => {
                self.video_adj.aspect_ratio = ratio;
                let _ = self
                    .engine
                    .try_send(EngineCommand::SetVideoAdjustments(self.video_adj));
                Task::none()
            }
            Message::SetBrightness(v) => {
                self.video_adj.brightness = v;
                let _ = self
                    .engine
                    .try_send(EngineCommand::SetVideoAdjustments(self.video_adj));
                Task::none()
            }
            Message::SetContrast(v) => {
                self.video_adj.contrast = v;
                let _ = self
                    .engine
                    .try_send(EngineCommand::SetVideoAdjustments(self.video_adj));
                Task::none()
            }
            Message::SetSaturation(v) => {
                self.video_adj.saturation = v;
                let _ = self
                    .engine
                    .try_send(EngineCommand::SetVideoAdjustments(self.video_adj));
                Task::none()
            }
            Message::SetGamma(v) => {
                self.video_adj.gamma = v;
                let _ = self
                    .engine
                    .try_send(EngineCommand::SetVideoAdjustments(self.video_adj));
                Task::none()
            }
            Message::ResetVideoAdjustments => {
                self.video_adj = VideoAdjustments::default();
                let _ = self
                    .engine
                    .try_send(EngineCommand::SetVideoAdjustments(self.video_adj));
                Task::none()
            }
            Message::WindowDrag => window::get_latest().and_then(window::drag),
            Message::WindowMinimize => {
                window::get_latest().and_then(|id| window::minimize(id, true))
            }
            Message::WindowToggleMaximize => {
                window::get_latest().and_then(window::toggle_maximize)
            }
            Message::WindowToggleFullscreen => {
                self.is_fullscreen = !self.is_fullscreen;
                let mode = if self.is_fullscreen {
                    window::Mode::Fullscreen
                } else {
                    window::Mode::Windowed
                };
                window::get_latest().and_then(move |id| window::change_mode(id, mode))
            }
            Message::WindowTogglePip => {
                self.is_always_on_top = !self.is_always_on_top;
                let level = if self.is_always_on_top {
                    window::Level::AlwaysOnTop
                } else {
                    window::Level::Normal
                };
                self.push_toast(
                    if self.is_always_on_top {
                        "PiP / Always-on-Top enabled"
                    } else {
                        "Always-on-Top disabled"
                    },
                    false,
                );
                window::get_latest().and_then(move |id| window::change_level(id, level))
            }
            Message::WindowClose => {
                self.save_current_progress();
                if let Ok(path) = AetherConfig::default_path() {
                    let _ = self.config.save(&path);
                }
                let _ = self.engine.try_send(EngineCommand::Shutdown);
                window::get_latest().and_then(window::close)
            }
        }
    }

    fn handle_window_event(&mut self, ev: Event) -> Task<Message> {
        match ev {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                self.last_activity = Instant::now();
                Task::none()
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                self.last_activity = Instant::now();
                let dy = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / 30.0,
                };
                if dy.abs() > 0.05 {
                    let next_vol = (self.snapshot.volume + f64::from(dy) * 5.0)
                        .clamp(0.0, self.config.max_volume);
                    let _ = self.engine.try_send(EngineCommand::SetVolume(next_vol));
                }
                Task::none()
            }
            Event::Window(window::Event::Resized(size)) => {
                self.window_size = size;
                let _ = self.engine.try_send(EngineCommand::SetRenderSize {
                    width: size.width.max(320.0) as u32,
                    height: size.height.max(180.0) as u32,
                });
                Task::none()
            }
            Event::Window(window::Event::FileDropped(path)) => {
                self.last_activity = Instant::now();
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_lowercase)
                    .unwrap_or_default();
                if matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt" | "sub") {
                    let _ = self.engine.try_send(EngineCommand::AddExternalSubtitle(path));
                    self.push_toast("Loaded dropped subtitle track", false);
                } else {
                    self.load_uri(path.to_string_lossy().into_owned(), None);
                }
                Task::none()
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key, modifiers, ..
            }) => {
                if self.show_stream_modal {
                    if key == Key::Named(Named::Escape) {
                        self.show_stream_modal = false;
                    }
                    return Task::none();
                }
                self.handle_hotkey(key, modifiers)
            }
            _ => Task::none(),
        }
    }

    fn handle_hotkey(&mut self, key: Key, modifiers: keyboard::Modifiers) -> Task<Message> {
        let cmd_or_ctrl = modifiers.command() || modifiers.control();
        match key {
            Key::Named(Named::Space) => self.update(Message::TogglePlayPause),
            Key::Named(Named::ArrowRight) => self.update(Message::SeekRelative(5.0)),
            Key::Named(Named::ArrowLeft) => self.update(Message::SeekRelative(-5.0)),
            Key::Named(Named::ArrowUp) => {
                self.update(Message::SetVolume(self.snapshot.volume + 5.0))
            }
            Key::Named(Named::ArrowDown) => {
                self.update(Message::SetVolume(self.snapshot.volume - 5.0))
            }
            Key::Named(Named::Escape) => {
                if self.is_fullscreen {
                    self.update(Message::WindowToggleFullscreen)
                } else {
                    self.show_equalizer = false;
                    self.show_video_panel = false;
                    self.show_playlist = false;
                    Task::none()
                }
            }
            Key::Character(ref ch) => match ch.as_str() {
                "o" | "O" if cmd_or_ctrl => self.update(Message::OpenFileDialog),
                "n" | "N" if cmd_or_ctrl => self.update(Message::ToggleStreamModal),
                "f" | "F" => self.update(Message::WindowToggleFullscreen),
                "m" | "M" => self.update(Message::ToggleMute),
                "i" | "I" => self.update(Message::ToggleStats),
                "p" | "P" => self.update(Message::TogglePlaylist),
                "e" | "E" => self.update(Message::ToggleEqualizer),
                "v" | "V" => self.update(Message::ToggleVideoPanel),
                "s" | "S" => self.update(Message::TakeScreenshot),
                "." => self.update(Message::FrameStepForward),
                "," => self.update(Message::FrameStepBackward),
                "[" => self.update(Message::AdjustSpeed(-0.25)),
                "]" => self.update(Message::AdjustSpeed(0.25)),
                "j" | "J" => {
                    let next = self.snapshot.audio_delay_ms - 50;
                    let _ = self.engine.try_send(EngineCommand::SetAudioDelayMs(next));
                    self.push_toast(format!("Audio delay: {next:+}ms"), false);
                    Task::none()
                }
                "k" | "K" => {
                    let next = self.snapshot.audio_delay_ms + 50;
                    let _ = self.engine.try_send(EngineCommand::SetAudioDelayMs(next));
                    self.push_toast(format!("Audio delay: {next:+}ms"), false);
                    Task::none()
                }
                "g" | "G" => {
                    let next = self.snapshot.subtitle_delay_ms - 50;
                    let _ = self.engine.try_send(EngineCommand::SetSubtitleDelayMs(next));
                    self.push_toast(format!("Subtitle delay: {next:+}ms"), false);
                    Task::none()
                }
                "h" | "H" => {
                    let next = self.snapshot.subtitle_delay_ms + 50;
                    let _ = self.engine.try_send(EngineCommand::SetSubtitleDelayMs(next));
                    self.push_toast(format!("Subtitle delay: {next:+}ms"), false);
                    Task::none()
                }
                _ => Task::none(),
            },
            _ => Task::none(),
        }
    }

    fn compute_glass_regions(&self) -> [GlassRegion; 4] {
        let w = self.window_size.width.max(320.0);
        let h = self.window_size.height.max(200.0);
        let hud_vis = self.hud_opacity;

        // Region 0: Top frameless glass titlebar pill
        let top = GlassRegion {
            x: 16.0,
            y: 12.0,
            width: (w - 32.0).max(200.0),
            height: 44.0,
            radius: 16.0,
            opacity: hud_vis,
            active: hud_vis > 0.02,
        };

        // Region 1: Floating bottom playback HUD pill
        let hud_w = (w - 48.0).min(980.0).max(320.0);
        let bottom = GlassRegion {
            x: (w - hud_w) * 0.5,
            y: (h - 118.0).max(64.0),
            width: hud_w,
            height: 100.0,
            radius: 22.0,
            opacity: hud_vis,
            active: hud_vis > 0.02 && self.snapshot.status != PlaybackStatus::Idle,
        };

        // Region 2: Right collapsible Playlist Drawer
        let playlist = GlassRegion {
            x: (w - 336.0).max(16.0),
            y: 68.0,
            width: 320.0,
            height: (h - 196.0).max(160.0),
            radius: 18.0,
            opacity: 0.96,
            active: self.show_playlist,
        };

        // Region 3: Active floating popover (EQ or Video/Sub)
        let popover = GlassRegion {
            x: 20.0,
            y: (h - 460.0).max(68.0),
            width: if self.show_video_panel { 460.0 } else { 420.0 },
            height: 330.0,
            radius: 18.0,
            opacity: 0.96,
            active: self.show_equalizer || self.show_video_panel,
        };

        [top, bottom, playlist, popover]
    }

    fn view(&self) -> Element<'_, Message> {
        let palette = self.palette;
        let gpu_backdrop = shader(VideoGlassProgram {
            frame_buffer: self.engine.frame_buffer().clone(),
            time_secs: self.started_at.elapsed().as_secs_f32(),
            hud_opacity: self.hud_opacity,
            ambient_rgb: self.snapshot.ambient_rgb,
            regions: self.compute_glass_regions(),
        })
        .width(Length::Fill)
        .height(Length::Fill);

        // Top frameless Liquid Glass titlebar
        let title_text = self
            .snapshot
            .media_title
            .as_deref()
            .unwrap_or("Aether Player");
        let top_bar: Element<'_, Message> = if self.hud_opacity > 0.05 {
            let drag_title = mouse_area(
                row![
                    text(title_text).size(14).color(palette.text_primary),
                    Space::with_width(Length::Fill),
                ]
                .align_y(Alignment::Center),
            )
            .on_press(Message::WindowDrag);

            container(
                row![
                    drag_title,
                    button(text("Open").size(12))
                        .padding([4, 10])
                        .style(move |_, st| palette.glass_button_style(st, false))
                        .on_press(Message::OpenFileDialog),
                    button(text("Stream").size(12))
                        .padding([4, 10])
                        .style(move |_, st| palette.glass_button_style(st, self.show_stream_modal))
                        .on_press(Message::ToggleStreamModal),
                    button(text("PiP").size(12))
                        .padding([4, 9])
                        .style(move |_, st| palette.glass_button_style(st, self.is_always_on_top))
                        .on_press(Message::WindowTogglePip),
                    button(text("—").size(12))
                        .padding([4, 9])
                        .style(move |_, st| palette.glass_button_style(st, false))
                        .on_press(Message::WindowMinimize),
                    button(text("□").size(12))
                        .padding([4, 9])
                        .style(move |_, st| palette.glass_button_style(st, false))
                        .on_press(Message::WindowToggleMaximize),
                    button(text("✕").size(12))
                        .padding([4, 9])
                        .style(move |_, st| palette.glass_button_style(st, false))
                        .on_press(Message::WindowClose),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .height(Length::Fixed(44.0))
            .padding([6, 14])
            .style(move |_| palette.glass_panel_style(16.0, self.hud_opacity * 0.55))
            .into()
        } else {
            Space::with_height(Length::Fixed(44.0)).into()
        };

        // Center area: Idle home screen OR active overlays (Stats, Popovers, Playlist, Stream modal)
        let center_content: Element<'_, Message> = if self.show_stream_modal {
            container(view_stream_modal(&self.stream_url_input, palette))
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .into()
        } else if self.snapshot.status == PlaybackStatus::Idle && !self.show_playlist {
            container(view_idle_home(&self.recent_history, palette))
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .into()
        } else {
            let mut left_col = column![].spacing(10);
            if self.show_stats {
                left_col = left_col.push(view_stats_overlay(&self.snapshot, palette));
            }
            left_col = left_col.push(Space::with_height(Length::Fill));
            if self.show_equalizer {
                left_col = left_col.push(view_equalizer_popover(
                    self.eq_preset,
                    self.eq_preamp_db,
                    &self.eq_bands,
                    palette,
                ));
            } else if self.show_video_panel {
                left_col = left_col.push(view_video_tracks_popover(
                    &self.snapshot,
                    self.video_adj,
                    self.config.hardware_decoding,
                    palette,
                ));
            }

            let mut mid_row = row![left_col, Space::with_width(Length::Fill)]
                .width(Length::Fill)
                .height(Length::Fill);

            if self.show_playlist {
                mid_row = mid_row.push(view_playlist_drawer(
                    &self.playlist,
                    self.playlist_index,
                    &self.playlist_filter,
                    self.shuffle,
                    self.repeat_mode,
                    palette,
                ));
            }
            mid_row.into()
        };

        // Floating Bottom Playback HUD
        let bottom_hud: Element<'_, Message> =
            if self.hud_opacity > 0.05 && self.snapshot.status != PlaybackStatus::Idle {
                let dur = self.snapshot.duration_secs.max(1.0);
                let pos = self
                    .scrub_position
                    .unwrap_or(self.snapshot.position_secs)
                    .clamp(0.0, dur);
                let is_playing = self.snapshot.status == PlaybackStatus::Playing;
                let vol_boost = self.snapshot.volume > 100.0;
                let vol_label = if self.snapshot.muted {
                    "Muted".to_string()
                } else if vol_boost {
                    format!("{:.0}%!", self.snapshot.volume)
                } else {
                    format!("{:.0}%", self.snapshot.volume)
                };

                let timeline = row![
                    text(format_time(pos))
                        .size(12)
                        .width(Length::Fixed(52.0))
                        .color(palette.text_secondary),
                    slider(0.0..=dur, pos, Message::ScrubChanged)
                        .on_release(Message::ScrubReleased)
                        .step(0.1)
                        .style(move |_, _| palette.slider_style(false)),
                    text(format_time(dur))
                        .size(12)
                        .width(Length::Fixed(52.0))
                        .color(palette.text_secondary),
                ]
                .spacing(10)
                .align_y(Alignment::Center);

                let controls = row![
                    button(text(if is_playing { "Pause" } else { "Play" }).size(13))
                        .padding([6, 14])
                        .style(move |_, st| palette.accent_button_style(st))
                        .on_press(Message::TogglePlayPause),
                    button(text("Stop").size(12))
                        .padding([6, 10])
                        .style(move |_, st| palette.glass_button_style(st, false))
                        .on_press(Message::Stop),
                    button(text("-10s").size(12))
                        .padding([6, 9])
                        .style(move |_, st| palette.glass_button_style(st, false))
                        .on_press(Message::SeekRelative(-10.0)),
                    button(text("+10s").size(12))
                        .padding([6, 9])
                        .style(move |_, st| palette.glass_button_style(st, false))
                        .on_press(Message::SeekRelative(10.0)),
                    button(text("<|").size(12))
                        .padding([6, 8])
                        .style(move |_, st| palette.glass_button_style(st, false))
                        .on_press(Message::FrameStepBackward),
                    button(text("|>").size(12))
                        .padding([6, 8])
                        .style(move |_, st| palette.glass_button_style(st, false))
                        .on_press(Message::FrameStepForward),
                    button(text(format!("{:.2}x", self.snapshot.speed)).size(12))
                        .padding([6, 9])
                        .style(move |_, st| {
                            palette.glass_button_style(st, (self.snapshot.speed - 1.0).abs() > 0.01)
                        })
                        .on_press(Message::CycleSpeed),
                    Space::with_width(Length::Fill),
                    button(text(vol_label).size(12))
                        .padding([6, 9])
                        .style(move |_, st| palette.glass_button_style(st, self.snapshot.muted))
                        .on_press(Message::ToggleMute),
                    container(
                        slider(0.0..=self.config.max_volume, self.snapshot.volume, Message::SetVolume)
                            .step(1.0)
                            .style(move |_, _| palette.slider_style(vol_boost)),
                    )
                    .width(Length::Fixed(110.0)),
                    button(text("EQ").size(12))
                        .padding([6, 9])
                        .style(move |_, st| palette.glass_button_style(st, self.show_equalizer))
                        .on_press(Message::ToggleEqualizer),
                    button(text("Video/Sub").size(12))
                        .padding([6, 9])
                        .style(move |_, st| palette.glass_button_style(st, self.show_video_panel))
                        .on_press(Message::ToggleVideoPanel),
                    button(text("Playlist").size(12))
                        .padding([6, 9])
                        .style(move |_, st| palette.glass_button_style(st, self.show_playlist))
                        .on_press(Message::TogglePlaylist),
                    button(text("Stats").size(12))
                        .padding([6, 9])
                        .style(move |_, st| palette.glass_button_style(st, self.show_stats))
                        .on_press(Message::ToggleStats),
                    button(text("Snap").size(12))
                        .padding([6, 9])
                        .style(move |_, st| palette.glass_button_style(st, false))
                        .on_press(Message::TakeScreenshot),
                    button(text("FS").size(12))
                        .padding([6, 9])
                        .style(move |_, st| palette.glass_button_style(st, self.is_fullscreen))
                        .on_press(Message::WindowToggleFullscreen),
                ]
                .spacing(6)
                .align_y(Alignment::Center);

                container(
                    container(column![timeline, controls].spacing(10))
                        .max_width(980)
                        .padding([12, 18])
                        .style(move |_| palette.glass_panel_style(22.0, self.hud_opacity * 0.55)),
                )
                .width(Length::Fill)
                .center_x(Length::Fill)
                .into()
            } else {
                Space::with_height(Length::Fixed(0.0)).into()
            };

        let foreground = container(
            column![top_bar, center_content, bottom_hud]
                .spacing(12)
                .height(Length::Fill),
        )
        .padding(Padding {
            top: 12.0,
            right: 16.0,
            bottom: 16.0,
            left: 16.0,
        })
        .width(Length::Fill)
        .height(Length::Fill);

        // Optional non-intrusive floating glass toast notification
        if let Some(toast) = &self.toast {
            let toast_pill = container(
                container(text(toast.message.as_str()).size(13).color(palette.text_primary))
                    .padding([8, 16])
                    .style(move |_| palette.toast_style(toast.is_error)),
            )
            .width(Length::Fill)
            .padding(Padding {
                top: 64.0,
                right: 24.0,
                bottom: 0.0,
                left: 24.0,
            })
            .align_x(Alignment::Center);

            stack![gpu_backdrop, foreground, toast_pill].into()
        } else {
            stack![gpu_backdrop, foreground].into()
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            time::every(Duration::from_millis(16)).map(Message::Tick),
            event::listen().map(Message::WindowEvent),
        ])
    }

    fn theme(&self) -> Theme {
        Theme::Dark
    }
}

pub fn run(
    config: AetherConfig,
    engine: EngineHandle,
    launch: LaunchOptions,
) -> iced::Result {
    let window = iced::window::Settings {
        size: Size::new(1280.0, 760.0),
        min_size: Some(Size::new(640.0, 400.0)),
        decorations: false,
        transparent: true,
        ..Default::default()
    };

    iced::application(AetherApp::title, AetherApp::update, AetherApp::view)
        .subscription(AetherApp::subscription)
        .theme(AetherApp::theme)
        .window(window)
        .run_with(move || AetherApp::boot(config, engine, launch))
}
