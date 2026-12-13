//! Pure-Rust REST ASR (official Gemini 3.5 Transcribe recorded-audio
//! `generateContent` + Whisper-compatible fallback) and text translation /
//! style-rewrite HTTP client using `ureq` + `rustls`.

use crate::audio::{AudioConfig, wav_header};
use crate::modes::CloudProviderKind;
use crate::personalization::{StyleCategory, WritingStyle};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("missing ASR endpoint URL")]
    MissingEndpoint,
    #[error("missing API key")]
    MissingApiKey,
    #[error("http transport failed: {0}")]
    Http(String),
    #[error("invalid response payload: {0}")]
    InvalidResponse(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsrConfig {
    pub provider: CloudProviderKind,
    pub transcriptions_url: String,
    pub api_key: String,
    pub model: String,
    pub language: Option<String>,
    pub rewrite_url: Option<String>,
    pub rewrite_model: Option<String>,
    pub enable_style_rewrite: bool,
}

impl Default for AsrConfig {
    fn default() -> Self {
        Self {
            provider: CloudProviderKind::GeminiRecorded,
            transcriptions_url: "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-transcribe:generateContent".to_string(),
            api_key: String::new(),
            model: "gemini-3.5-transcribe".to_string(),
            language: None,
            rewrite_url: None,
            rewrite_model: None,
            enable_style_rewrite: false,
        }
    }
}

#[derive(Debug, Deserialize)]
struct WhisperJsonResponse {
    text: String,
}

#[derive(Debug, Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

#[derive(Debug, Deserialize)]
struct ChatMessage {
    content: String,
}

#[derive(Debug, Deserialize)]
struct GeminiGenerateContentResponse {
    candidates: Option<Vec<GeminiCandidate>>,
}

#[derive(Debug, Deserialize)]
struct GeminiCandidate {
    content: Option<GeminiContent>,
}

#[derive(Debug, Deserialize)]
struct GeminiContent {
    parts: Option<Vec<GeminiPart>>,
}

#[derive(Debug, Deserialize)]
struct GeminiPart {
    text: Option<String>,
}

pub fn encode_pcm_as_wav(pcm_bytes: &[u8], cfg: AudioConfig) -> Vec<u8> {
    let hdr = wav_header(
        cfg.sample_rate_hz,
        cfg.channels,
        cfg.bits_per_sample,
        pcm_bytes.len() as u32,
    );
    let mut wav = Vec::with_capacity(44 + pcm_bytes.len());
    wav.extend_from_slice(&hdr);
    wav.extend_from_slice(pcm_bytes);
    wav
}

pub fn build_gemini_recorded_body(wav_bytes: &[u8]) -> serde_json::Value {
    serde_json::json!({
        "contents": [{
            "parts": [{
                "inline_data": {
                    "mime_type": "audio/wav",
                    "data": B64.encode(wav_bytes)
                }
            }]
        }]
    })
}

pub fn parse_gemini_text_response(json_val: &serde_json::Value) -> Option<String> {
    let parsed: GeminiGenerateContentResponse = serde_json::from_value(json_val.clone()).ok()?;
    let text = parsed
        .candidates?
        .into_iter()
        .next()?
        .content?
        .parts?
        .into_iter()
        .filter_map(|p| p.text)
        .collect::<Vec<_>>()
        .join("");
    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

pub fn build_multipart_whisper_body(
    boundary: &str,
    wav_bytes: &[u8],
    model: &str,
    language: Option<&str>,
    vocabulary_hints: &[String],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(wav_bytes.len() + 1024);

    let push_field = |buf: &mut Vec<u8>, name: &str, value: &str| {
        buf.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        buf.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        buf.extend_from_slice(value.as_bytes());
        buf.extend_from_slice(b"\r\n");
    };

    push_field(&mut body, "model", model);
    push_field(&mut body, "response_format", "json");
    if let Some(lang) = language.map(str::trim).filter(|s| !s.is_empty()) {
        push_field(&mut body, "language", lang);
    }
    if !vocabulary_hints.is_empty() {
        let prompt = vocabulary_hints.join(", ");
        push_field(&mut body, "prompt", &prompt);
    }

    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\n",
    );
    body.extend_from_slice(b"Content-Type: audio/wav\r\n\r\n");
    body.extend_from_slice(wav_bytes);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

    body
}

pub fn build_rewrite_prompt(category: StyleCategory, style: WritingStyle) -> String {
    let context = match category {
        StyleCategory::Personal => "a personal chat message",
        StyleCategory::Email => "an email",
        StyleCategory::Work => "a workplace message or document",
        StyleCategory::Other => "general text input",
    };
    let tone = match style {
        WritingStyle::Natural => "clean punctuation and capitalization while preserving exact names and numbers",
        WritingStyle::Casual => "relaxed, conversational phrasing without stiff punctuation while preserving names and numbers",
        WritingStyle::Formal => "polished, professional prose with full punctuation while preserving names and numbers",
        WritingStyle::VeryFormal => "executive formal prose with complete sentences and polite phrasing while preserving names and numbers",
        WritingStyle::Raw => "minimal edits only; preserve exact wording",
    };
    format!(
        "You are FxckFlow, a voice-dictation formatter for {context}. Remove filler words (um, uh) and self-corrections, and apply {tone}. Never alter meaning, names, negation, or numbers. Return ONLY the final text with no commentary or quotes."
    )
}

/// Dispatches recorded PCM transcription to either Gemini 3.5 Transcribe
/// (`generateContent`) or a Whisper-compatible multipart REST endpoint.
pub fn transcribe_pcm(
    config: &AsrConfig,
    pcm_bytes: &[u8],
    audio_cfg: AudioConfig,
    vocabulary_hints: &[String],
) -> Result<String, TransportError> {
    match config.provider {
        CloudProviderKind::GeminiRecorded | CloudProviderKind::GeminiLive => {
            transcribe_gemini_recorded(config, pcm_bytes, audio_cfg)
        }
        _ => transcribe_whisper_rest(config, pcm_bytes, audio_cfg, vocabulary_hints),
    }
}

pub fn transcribe_gemini_recorded(
    config: &AsrConfig,
    pcm_bytes: &[u8],
    audio_cfg: AudioConfig,
) -> Result<String, TransportError> {
    if config.api_key.trim().is_empty() {
        return Err(TransportError::MissingApiKey);
    }
    let model = if config.model.trim().is_empty() {
        "gemini-3.5-transcribe"
    } else {
        config.model.trim().trim_start_matches("models/")
    };
    let url = if config.transcriptions_url.contains("generateContent") {
        config.transcriptions_url.clone()
    } else {
        format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent")
    };

    let wav = encode_pcm_as_wav(pcm_bytes, audio_cfg);
    let payload = build_gemini_recorded_body(&wav);

    let val = post_json_with_bounded_retry(&url, Some(config.api_key.trim()), None, &payload)?;
    parse_gemini_text_response(&val)
        .ok_or_else(|| TransportError::InvalidResponse("Empty transcript in Gemini response".into()))
}

/// Translates `source_text` into `target_language` via Gemini `generateContent`
/// while preserving names, numbers, and negation (for `TranslateText` mode).
pub fn translate_text_gemini(
    api_key: &str,
    model: &str,
    source_text: &str,
    target_language: &str,
) -> Result<String, TransportError> {
    if api_key.trim().is_empty() {
        return Err(TransportError::MissingApiKey);
    }
    let clean_model = model.trim().trim_start_matches("models/");
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{clean_model}:generateContent"
    );
    let prompt = format!(
        "Translate the following text into {target_language}. Preserve names, numbers, prices, dates, and negation accurately. Output ONLY the translated text:\n\n{source_text}"
    );
    let payload = serde_json::json!({
        "contents": [{ "parts": [{ "text": prompt }] }]
    });

    let val = post_json_with_bounded_retry(&url, Some(api_key.trim()), None, &payload)?;
    parse_gemini_text_response(&val)
        .ok_or_else(|| TransportError::InvalidResponse("Empty translation response".into()))
}

/// Executes a JSON POST with bounded retry on HTTP 429 / 503, honoring `Retry-After`
/// up to a strict 3-second cap per retry (max 2 retries).
fn post_json_with_bounded_retry(
    url: &str,
    goog_api_key: Option<&str>,
    bearer_key: Option<&str>,
    payload: &serde_json::Value,
) -> Result<serde_json::Value, TransportError> {
    const MAX_RETRIES: usize = 2;
    let mut attempt = 0;

    loop {
        let mut req = ureq::post(url).set("Content-Type", "application/json");
        if let Some(k) = goog_api_key.filter(|s| !s.is_empty()) {
            req = req.set("x-goog-api-key", k);
        }
        if let Some(b) = bearer_key.filter(|s| !s.is_empty()) {
            req = req.set("Authorization", &format!("Bearer {b}"));
        }

        match req.send_json(payload.clone()) {
            Ok(resp) => {
                return resp
                    .into_json()
                    .map_err(|e| TransportError::InvalidResponse(e.to_string()));
            }
            Err(ureq::Error::Status(code, resp))
                if (code == 429 || code == 503) && attempt < MAX_RETRIES =>
            {
                let retry_after_ms = resp
                    .header("Retry-After")
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .map(|s| s.saturating_mul(1000))
                    .unwrap_or_else(|| 600_u64 * ((attempt as u64) + 1))
                    .min(3_000);
                std::thread::sleep(std::time::Duration::from_millis(retry_after_ms));
                attempt += 1;
            }
            Err(err) => {
                return Err(TransportError::Http(redact_http_err(&err.to_string())));
            }
        }
    }
}

fn transcribe_whisper_rest(
    config: &AsrConfig,
    pcm_bytes: &[u8],
    audio_cfg: AudioConfig,
    vocabulary_hints: &[String],
) -> Result<String, TransportError> {
    if config.transcriptions_url.trim().is_empty() {
        return Err(TransportError::MissingEndpoint);
    }

    let wav = encode_pcm_as_wav(pcm_bytes, audio_cfg);
    let boundary = "----FxckFlowBoundary7e9a3b";
    let body = build_multipart_whisper_body(
        boundary,
        &wav,
        &config.model,
        config.language.as_deref(),
        vocabulary_hints,
    );

    let mut req = ureq::post(&config.transcriptions_url).set(
        "Content-Type",
        &format!("multipart/form-data; boundary={boundary}"),
    );
    if !config.api_key.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", config.api_key.trim()));
    }

    let resp = req
        .send_bytes(&body)
        .map_err(|e| TransportError::Http(redact_http_err(&e.to_string())))?;

    let parsed: WhisperJsonResponse = resp
        .into_json()
        .map_err(|e| TransportError::InvalidResponse(e.to_string()))?;
    Ok(parsed.text)
}

pub fn rewrite_transcript(
    config: &AsrConfig,
    raw_text: &str,
    category: StyleCategory,
    style: WritingStyle,
) -> Result<String, TransportError> {
    if !config.enable_style_rewrite || matches!(style, WritingStyle::Raw) {
        return Ok(raw_text.to_string());
    }
    let Some(url) = config
        .rewrite_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Ok(raw_text.to_string());
    };
    let model = config
        .rewrite_model
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("llama-3.1-8b-instant");

    let payload = serde_json::json!({
        "model": model,
        "temperature": 0.1,
        "messages": [
            { "role": "system", "content": build_rewrite_prompt(category, style) },
            { "role": "user", "content": raw_text }
        ]
    });

    let mut req = ureq::post(url);
    if !config.api_key.trim().is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", config.api_key.trim()));
    }

    let resp = req
        .send_json(payload)
        .map_err(|e| TransportError::Http(redact_http_err(&e.to_string())))?;
    let parsed: ChatCompletionResponse = resp
        .into_json()
        .map_err(|e| TransportError::InvalidResponse(e.to_string()))?;

    let rewritten = parsed
        .choices
        .into_iter()
        .next()
        .map(|c| c.message.content.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| raw_text.to_string());
    Ok(rewritten)
}

fn redact_http_err(s: &str) -> String {
    if let Some(i) = s.find("key=") {
        format!("{}[REDACTED]", &s[..i + 4])
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_wav_and_builds_gemini_and_multipart_bodies() {
        let pcm = vec![0_u8; 320];
        let wav = encode_pcm_as_wav(&pcm, AudioConfig::default());
        assert_eq!(wav.len(), 44 + 320);
        assert_eq!(&wav[0..4], b"RIFF");

        let gem = build_gemini_recorded_body(&wav);
        assert_eq!(gem["contents"][0]["parts"][0]["inline_data"]["mime_type"], "audio/wav");

        let sample_resp = serde_json::json!({
            "candidates": [{"content": {"parts": [{"text": "Hello from Gemini 3.5 Transcribe."}]}}]
        });
        assert_eq!(
            parse_gemini_text_response(&sample_resp).as_deref(),
            Some("Hello from Gemini 3.5 Transcribe.")
        );

        let body = build_multipart_whisper_body(
            "TESTBOUNDARY",
            &wav,
            "whisper-large-v3-turbo",
            Some("en"),
            &["FxckFlow".into(), "Rust".into()],
        );
        let text_lossy = String::from_utf8_lossy(&body);
        assert!(text_lossy.contains("name=\"model\"\r\n\r\nwhisper-large-v3-turbo"));
        assert!(text_lossy.contains("name=\"prompt\"\r\n\r\nFxckFlow, Rust"));
    }

    #[test]
    fn rewrite_prompt_reflects_category_and_style() {
        let p = build_rewrite_prompt(StyleCategory::Email, WritingStyle::Formal);
        assert!(p.contains("FxckFlow"));
        assert!(p.contains("an email"));
        assert!(p.contains("polished, professional prose"));
    }
}
