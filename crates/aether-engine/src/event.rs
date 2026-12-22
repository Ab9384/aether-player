#[derive(Debug, Clone)]
pub enum EngineEvent {
    FileLoaded { uri: String, title: String },
    EndOfFile { reason: String },
    FrameReady,
    Toast { message: String, is_error: bool },
}
