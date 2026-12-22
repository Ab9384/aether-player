use aether_core::VideoAdjustments;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeekMode {
    Relative,
    Absolute,
    Exact,
}

#[derive(Debug, Clone)]
pub enum EngineCommand {
    Load { uri: String, start_secs: Option<f64> },
    TogglePause,
    SetPaused(bool),
    Stop,
    Seek { seconds: f64, mode: SeekMode },
    FrameStepForward,
    FrameStepBackward,
    SetVolume(f64),
    SetMuted(bool),
    SetSpeed(f64),
    SetAbLoopA,
    SetAbLoopB,
    ClearAbLoop,
    SelectAudioTrack(i64),
    SelectSubtitleTrack(Option<i64>),
    AddExternalSubtitle(PathBuf),
    SetAudioDelayMs(i64),
    SetSubtitleDelayMs(i64),
    SetSubtitleStyle { font_size: u32, opacity: f32, pos: u32 },
    SetHardwareDecoding(bool),
    SetVideoAdjustments(VideoAdjustments),
    SetEqualizer { preamp_db: f32, band_gains_db: [f32; 10] },
    SetRenderSize { width: u32, height: u32 },
    Screenshot { output_path: PathBuf },
    Shutdown,
}
