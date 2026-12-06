pub mod cli;
pub mod config;
pub mod player;
pub mod queue;
pub mod text_splitter;
pub mod voicepeak;
pub mod wav;

pub use config::{Config, VoicePreset};
pub use voicepeak::{Voice, VoiceParams};
