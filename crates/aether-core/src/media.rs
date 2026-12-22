use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlaybackStatus {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
    Buffering,
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    One,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Video,
    Audio,
    Subtitle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaTrack {
    pub id: i64,
    pub kind: TrackKind,
    pub title: Option<String>,
    pub language: Option<String>,
    pub codec: Option<String>,
    pub selected: bool,
    pub external: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AspectRatio {
    #[default]
    Auto,
    Ratio16x9,
    Ratio4x3,
    Ratio239x100,
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VideoAdjustments {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub gamma: f32,
    pub hue: f32,
    pub deinterlace: bool,
    pub aspect_ratio: AspectRatio,
    pub rotation_deg: i32,
}

impl Default for VideoAdjustments {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            gamma: 0.0,
            hue: 0.0,
            deinterlace: false,
            aspect_ratio: AspectRatio::Auto,
            rotation_deg: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EqualizerBand {
    pub frequency_hz: u32,
    pub gain_db: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EqualizerPreset {
    #[default]
    Flat,
    Cinema,
    VocalBoost,
    Bass,
    LateNight,
    Custom,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaStats {
    pub fps: f64,
    pub dropped_frames: u64,
    pub width: u32,
    pub height: u32,
    pub video_bitrate_kbps: u64,
    pub audio_bitrate_kbps: u64,
    pub video_codec: String,
    pub audio_codec: String,
    pub hwdec_current: String,
    pub av_sync_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistItem {
    pub id: Uuid,
    pub uri: String,
    pub title: String,
    pub duration_secs: Option<f64>,
    pub last_position_secs: f64,
    pub last_played_at: Option<DateTime<Utc>>,
}

impl PlaylistItem {
    pub fn from_uri(uri: impl Into<String>) -> Self {
        let uri = uri.into();
        let title = std::path::Path::new(&uri)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&uri)
            .to_string();
        Self {
            id: Uuid::new_v4(),
            uri,
            title,
            duration_secs: None,
            last_position_secs: 0.0,
            last_played_at: None,
        }
    }
}

/// Immutable snapshot broadcast from `aether-engine` to `aether-ui` via `tokio::sync::watch`.
#[derive(Debug, Clone)]
pub struct PlaybackSnapshot {
    pub status: PlaybackStatus,
    pub media_title: Option<String>,
    pub media_uri: Option<String>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub audio_delay_ms: i64,
    pub subtitle_delay_ms: i64,
    pub tracks: Vec<MediaTrack>,
    pub stats: MediaStats,
    pub ambient_rgb: [f32; 3],
}

impl Default for PlaybackSnapshot {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Idle,
            media_title: None,
            media_uri: None,
            position_secs: 0.0,
            duration_secs: 0.0,
            volume: 100.0,
            muted: false,
            speed: 1.0,
            audio_delay_ms: 0,
            subtitle_delay_ms: 0,
            tracks: Vec::new(),
            stats: MediaStats::default(),
            ambient_rgb: [0.35, 0.58, 0.96],
        }
    }
}
