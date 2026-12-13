//! Typed FxckFlow product modes, feature flags, and content-free metrics.

use serde::{Deserialize, Serialize};

/// Primary FxckFlow interaction modes. Dictate is always the default primary action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FxckFlowMode {
    #[default]
    Dictate,
    TranslateText,
    LiveInterpreter,
    Ask,
    LocalDictation,
}

/// Beta feature flags controlling which secondary modes are exposed in the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeFeatureFlags {
    pub enable_recorded_transcribe_fallback: bool,
    pub enable_translate_text: bool,
    pub enable_live_interpreter: bool,
    pub enable_ask_mode: bool,
    pub enable_local_dictation: bool,
}

impl Default for ModeFeatureFlags {
    fn default() -> Self {
        Self {
            enable_recorded_transcribe_fallback: true,
            enable_translate_text: true,
            enable_live_interpreter: false,
            enable_ask_mode: false,
            enable_local_dictation: false,
        }
    }
}

/// Cloud provider routes supported by FxckFlow's provider-neutral adapter layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CloudProviderKind {
    #[default]
    GeminiLive,
    GeminiRecorded,
    DeepgramLive,
    WhisperRest,
    LocalMock,
}

/// Content-free session telemetry (never stores audio, transcripts, or auth keys).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionMetrics {
    pub session_id: String,
    pub generation: u64,
    pub mode: FxckFlowMode,
    pub provider: CloudProviderKind,
    pub model: String,
    pub audio_duration_ms: u64,
    pub time_to_first_partial_ms: Option<u64>,
    pub mic_stop_to_final_ms: Option<u64>,
    pub mic_stop_to_insert_ms: Option<u64>,
    pub received_final: bool,
    pub retries: u32,
    pub error_family: Option<String>,
}

/// Local whisper.cpp model pack descriptor for the Local Dictation route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalModelStatus {
    pub installed: bool,
    pub model_id: String,
    pub expected_sha256: String,
    pub size_bytes: u64,
    pub file_path: Option<String>,
}

impl Default for LocalModelStatus {
    fn default() -> Self {
        Self {
            installed: false,
            model_id: "ggml-base.en-q5_1.bin".to_string(),
            expected_sha256: String::new(),
            size_bytes: 0,
            file_path: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_flags_keep_dictate_and_gate_interpreter_and_ask() {
        let flags = ModeFeatureFlags::default();
        assert!(flags.enable_translate_text);
        assert!(!flags.enable_live_interpreter);
        assert!(!flags.enable_ask_mode);
        assert!(!flags.enable_local_dictation);
        assert_eq!(FxckFlowMode::default(), FxckFlowMode::Dictate);
    }
}
