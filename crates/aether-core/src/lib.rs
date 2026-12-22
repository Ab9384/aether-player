pub mod config;
pub mod error;
pub mod media;
pub mod storage;

pub use config::AetherConfig;
pub use error::{AetherError, Result};
pub use media::{
    AspectRatio, EqualizerBand, EqualizerPreset, MediaStats, MediaTrack, PlaybackSnapshot,
    PlaybackStatus, PlaylistItem, RepeatMode, TrackKind, VideoAdjustments,
};
pub use storage::MediaStore;
