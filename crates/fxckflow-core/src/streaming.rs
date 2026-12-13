//! Provider-neutral WebSocket streaming ASR client for FxckFlow (`tungstenite`
//! + `rustls`), supporting official Google Gemini Live (`BidiGenerateContent`),
//! Deepgram Live, and the embedded local loopback mock test server.

use crate::audio::{AudioBatcher, AudioConfig, HeadSilenceTracker, VoiceMeter};
use crate::modes::FxckFlowMode;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::io::ErrorKind;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use thiserror::Error;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::{Message, WebSocket};

pub const DEFAULT_GEMINI_LIVE_ENDPOINT: &str =
    "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";

#[derive(Debug, Error)]
pub enum StreamingError {
    #[error("missing WebSocket ASR URL")]
    MissingUrl,
    #[error("websocket connection failed: {0}")]
    Connect(String),
    #[error("websocket protocol error: {0}")]
    Protocol(String),
    #[error("streaming worker channel closed")]
    ChannelClosed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamingAuthScheme {
    None,
    Token,
    Bearer,
    /// Official Google Gemini Developer API key via `x-goog-api-key` header.
    GoogleApiKeyHeader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamingProtocol {
    /// Official Google Gemini Live `BidiGenerateContent` protocol (`setup` / `realtimeInput` / `audioStreamEnd`).
    GeminiLive,
    /// Deepgram Live `/v1/listen` binary PCM frames + `{"type":"CloseStream"}`.
    DeepgramV1,
    /// FxckFlow JSON/binary local test & custom gateway protocol.
    #[serde(rename = "fxckflow_json", alias = "fxck_flow_json")]
    FxckFlowJson,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamingAsrConfig {
    pub ws_url: String,
    pub api_key: String,
    pub auth_scheme: StreamingAuthScheme,
    pub protocol: StreamingProtocol,
    pub mode: FxckFlowMode,
    pub model: String,
    pub target_language: Option<String>,
    pub generation: u64,
    pub batch_window_ms: u64,
    pub immediate_flushes: usize,
    pub sample_rate_hz: u32,
}

impl Default for StreamingAsrConfig {
    fn default() -> Self {
        Self {
            ws_url: DEFAULT_GEMINI_LIVE_ENDPOINT.to_string(),
            api_key: String::new(),
            auth_scheme: StreamingAuthScheme::GoogleApiKeyHeader,
            protocol: StreamingProtocol::GeminiLive,
            mode: FxckFlowMode::Dictate,
            model: "models/gemini-3.5-transcribe-live".to_string(),
            target_language: None,
            generation: 1,
            batch_window_ms: 80,
            immediate_flushes: 2,
            sample_rate_hz: 16_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum StreamEvent {
    Ready {
        generation: u64,
    },
    AudioLevel {
        generation: u64,
        level: f32,
        head_silence_resolved: bool,
        head_silence_ms: u64,
    },
    Partial {
        generation: u64,
        text: String,
    },
    Final {
        generation: u64,
        text: String,
    },
    OutputAudio {
        generation: u64,
        pcm_24khz_base64: String,
    },
    Completed {
        generation: u64,
        raw_text: String,
        duration_ms: u64,
        time_to_first_partial_ms: Option<u64>,
    },
    RecoverableError {
        generation: u64,
        error_family: String,
        message: String,
    },
    Closed {
        generation: u64,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedTranscriptFrame {
    SetupComplete,
    Interim(String),
    Final(String),
    OutputAudioBase64(String),
    OutputCaption(String),
    Interrupted,
    TurnComplete,
    GoAway(String),
    Ignored,
}

/// Builds the official Gemini Live `setup` JSON payload according to the
/// selected `FxckFlowMode` and model.
pub fn build_gemini_live_setup_json(cfg: &StreamingAsrConfig) -> serde_json::Value {
    let model = if cfg.model.starts_with("models/") {
        cfg.model.clone()
    } else {
        format!("models/{}", cfg.model)
    };

    match cfg.mode {
        FxckFlowMode::LiveInterpreter | FxckFlowMode::TranslateText => {
            let target_lang = cfg
                .target_language
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("en");
            serde_json::json!({
                "setup": {
                    "model": model,
                    "generationConfig": {
                        "responseModalities": ["AUDIO"],
                        "translationConfig": {
                            "targetLanguageCode": target_lang,
                            "echoTargetLanguage": cfg.mode == FxckFlowMode::TranslateText
                        }
                    },
                    "inputAudioTranscription": {},
                    "outputAudioTranscription": {}
                }
            })
        }
        FxckFlowMode::Ask => {
            serde_json::json!({
                "setup": {
                    "model": model,
                    "generationConfig": {
                        "responseModalities": ["AUDIO"]
                    },
                    "realtimeInputConfig": {
                        "automaticActivityDetection": { "disabled": true }
                    },
                    "systemInstruction": {
                        "parts": [{
                            "text": "You are FxckFlow Ask. Answer concisely in plain helpful language. Do not claim to take actions or use external tools."
                        }]
                    },
                    "inputAudioTranscription": {},
                    "outputAudioTranscription": {}
                }
            })
        }
        FxckFlowMode::Dictate | FxckFlowMode::LocalDictation => {
            serde_json::json!({
                "setup": {
                    "model": model,
                    "generationConfig": {
                        "responseModalities": ["TEXT"]
                    },
                    "inputAudioTranscription": {}
                }
            })
        }
    }
}


/// A Gemini server envelope can contain audio, captions and completion together.
fn gemini_frames(raw: &str, mode: FxckFlowMode) -> Vec<ParsedTranscriptFrame> {
    use ParsedTranscriptFrame::*;
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else { return vec![] };
    let Some(sc) = v.get("serverContent") else {
        return vec![parse_server_transcript_message(raw)];
    };
    if sc["interrupted"].as_bool() == Some(true) {
        return vec![Interrupted];
    }
    let mut events = Vec::new();
    if matches!(mode, FxckFlowMode::Ask | FxckFlowMode::LiveInterpreter | FxckFlowMode::TranslateText) {
        if let Some(parts) = sc["modelTurn"]["parts"].as_array().filter(|_| mode != FxckFlowMode::TranslateText) {
            for part in parts {
                let blob = &part["inlineData"];
                if blob["mimeType"].as_str().is_some_and(|m| {
                    m.eq_ignore_ascii_case("audio/pcm")
                        || m.eq_ignore_ascii_case("audio/pcm;rate=24000")
                }) {
                    if let Some(b64) = blob["data"].as_str().filter(|s| {
                        B64.decode(s).is_ok_and(|pcm| !pcm.is_empty() && pcm.len() % 2 == 0)
                    }) {
                        events.push(OutputAudioBase64(b64.to_string()));
                    }
                }
            }
        }
        if let Some(text) = sc["outputTranscription"]["text"].as_str().filter(|s| !s.is_empty()) {
            events.push(OutputCaption(text.to_string()));
        }
    } else {
        if let Some(text) = sc["interimInputTranscription"]["text"].as_str().filter(|s| !s.trim().is_empty()) {
            events.push(Interim(text.trim().to_string()));
        }
        if let Some(text) = sc["inputTranscription"]["text"].as_str().filter(|s| !s.trim().is_empty()) {
            events.push(Final(text.trim().to_string()));
        }
    }
    if sc["turnComplete"].as_bool() == Some(true) {
        events.push(TurnComplete);
    }
    events
}

/// Encodes a 16-bit LE 16kHz PCM audio chunk into the official Gemini Live
/// `realtimeInput` JSON frame.
pub fn build_gemini_live_audio_frame(pcm_bytes: &[u8], sample_rate_hz: u32) -> String {
    serde_json::json!({
        "realtimeInput": {
            "audio": {
                "mimeType": format!("audio/pcm;rate={sample_rate_hz}"),
                "data": B64.encode(pcm_bytes)
            }
        }
    })
    .to_string()
}

/// Official Gemini Live end-of-audio-stream control frame.
pub fn build_gemini_live_audio_stream_end() -> &'static str {
    r#"{"realtimeInput":{"audioStreamEnd":true}}"#
}

/// Parses server WebSocket text frames for Gemini Live, Deepgram Live, and
/// FxckFlow JSON protocols.
pub fn parse_server_transcript_message(raw_json: &str) -> ParsedTranscriptFrame {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_json) else {
        return ParsedTranscriptFrame::Ignored;
    };

    // 1. Gemini Live setupComplete / goAway
    if val.get("setupComplete").is_some() {
        return ParsedTranscriptFrame::SetupComplete;
    }
    if let Some(go_away) = val.get("goAway") {
        let time_left = go_away
            .get("timeLeft")
            .and_then(|v| v.as_str())
            .unwrap_or("soon");
        return ParsedTranscriptFrame::GoAway(format!("Server goAway ({time_left})"));
    }

    // 2. Gemini Live serverContent
    if let Some(sc) = val.get("serverContent") {
        if let Some(out_audio) = sc
            .get("modelTurn")
            .and_then(|m| m.get("parts"))
            .and_then(|p| p.as_array())
            .and_then(|parts| {
                parts.iter().find_map(|part| {
                    part.get("inlineData")
                        .and_then(|d| d.get("data"))
                        .and_then(|s| s.as_str())
                        .map(str::to_string)
                })
            })
        {
            return ParsedTranscriptFrame::OutputAudioBase64(out_audio);
        }

        if let Some(txt) = sc
            .get("inputTranscription")
            .and_then(|t| t.get("text"))
            .and_then(|t| t.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let final_on_frame = sc.get("turnComplete").and_then(|b| b.as_bool()).unwrap_or(false)
                || sc.get("inputTranscription").and_then(|t| t.get("finished")).and_then(|b| b.as_bool()).unwrap_or(false);
            return if final_on_frame {
                ParsedTranscriptFrame::Final(txt.to_string())
            } else {
                ParsedTranscriptFrame::Interim(txt.to_string())
            };
        }

        if let Some(txt) = sc
            .get("outputTranscription")
            .and_then(|t| t.get("text"))
            .and_then(|t| t.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let final_on_frame = sc.get("turnComplete").and_then(|b| b.as_bool()).unwrap_or(false)
                || sc.get("outputTranscription").and_then(|t| t.get("finished")).and_then(|b| b.as_bool()).unwrap_or(false);
            return if final_on_frame {
                ParsedTranscriptFrame::Final(txt.to_string())
            } else {
                ParsedTranscriptFrame::Interim(txt.to_string())
            };
        }

        if let Some(txt) = sc
            .get("modelTurn")
            .and_then(|m| m.get("parts"))
            .and_then(|p| p.as_array())
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|part| part.get("text").and_then(|t| t.as_str()))
                    .collect::<Vec<_>>()
                    .join("")
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            let turn_done = sc
                .get("turnComplete")
                .and_then(|b| b.as_bool())
                .unwrap_or(false);
            return if turn_done {
                ParsedTranscriptFrame::Final(txt)
            } else {
                ParsedTranscriptFrame::Interim(txt)
            };
        }

        if sc
            .get("turnComplete")
            .and_then(|b| b.as_bool())
            .unwrap_or(false)
        {
            return ParsedTranscriptFrame::TurnComplete;
        }
    }

    // 3. FxckFlow JSON test/custom protocol: {"kind":"interim"|"final","text":"..."}
    if let Some(kind) = val.get("kind").and_then(|k| k.as_str()) {
        let text = val
            .get("text")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if text.is_empty() {
            return ParsedTranscriptFrame::Ignored;
        }
        return match kind {
            "interim" => ParsedTranscriptFrame::Interim(text),
            "final" => ParsedTranscriptFrame::Final(text),
            _ => ParsedTranscriptFrame::Ignored,
        };
    }

    // 4. Deepgram Live v1 JSON
    if let Some(transcript) = val
        .get("channel")
        .and_then(|c| c.get("alternatives"))
        .and_then(|a| a.get(0))
        .and_then(|alt| alt.get("transcript"))
        .and_then(|t| t.as_str())
    {
        let clean = transcript.trim().to_string();
        if clean.is_empty() {
            return ParsedTranscriptFrame::Ignored;
        }
        let is_final = val
            .get("is_final")
            .and_then(|b| b.as_bool())
            .unwrap_or(false);
        return if is_final {
            ParsedTranscriptFrame::Final(clean)
        } else {
            ParsedTranscriptFrame::Interim(clean)
        };
    }

    ParsedTranscriptFrame::Ignored
}

enum WorkerCommand {
    Pcm(Vec<u8>),
    Finish(mpsc::Sender<Result<String, StreamingError>>),
    Cancel,
}

pub struct StreamingHandle {
    tx: mpsc::Sender<WorkerCommand>,
    join: Option<JoinHandle<()>>,
}

impl StreamingHandle {
    pub fn push_pcm(&self, pcm: Vec<u8>) -> Result<(), StreamingError> {
        self.tx
            .send(WorkerCommand::Pcm(pcm))
            .map_err(|_| StreamingError::ChannelClosed)
    }

    pub fn finish(mut self) -> Result<String, StreamingError> {
        let (done_tx, done_rx) = mpsc::channel();
        self.tx
            .send(WorkerCommand::Finish(done_tx))
            .map_err(|_| StreamingError::ChannelClosed)?;
        let res = done_rx
            .recv_timeout(Duration::from_secs(22))
            .map_err(|_| StreamingError::Protocol("Timed out waiting for final transcript".into()))?;
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
        res
    }

    pub fn cancel(mut self) {
        let _ = self.tx.send(WorkerCommand::Cancel);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

pub struct StreamingSession;

impl StreamingSession {
    pub fn start<F>(
        config: StreamingAsrConfig,
        on_event: F,
    ) -> Result<StreamingHandle, StreamingError>
    where
        F: Fn(StreamEvent) + Send + 'static,
    {
        if config.ws_url.trim().is_empty() {
            return Err(StreamingError::MissingUrl);
        }

        let mut req = config
            .ws_url
            .clone()
            .into_client_request()
            .map_err(|e| StreamingError::Connect(redact_auth(&e.to_string())))?;

        if !config.api_key.trim().is_empty() {
            let key = config.api_key.trim();
            match config.auth_scheme {
                StreamingAuthScheme::GoogleApiKeyHeader => {
                    let hv = HeaderValue::from_str(key)
                        .map_err(|e| StreamingError::Connect(redact_auth(&e.to_string())))?;
                    req.headers_mut().insert("x-goog-api-key", hv);
                }
                StreamingAuthScheme::Token => {
                    let hv = HeaderValue::from_str(&format!("Token {key}"))
                        .map_err(|e| StreamingError::Connect(redact_auth(&e.to_string())))?;
                    req.headers_mut().insert("Authorization", hv);
                }
                StreamingAuthScheme::Bearer => {
                    let hv = HeaderValue::from_str(&format!("Bearer {key}"))
                        .map_err(|e| StreamingError::Connect(redact_auth(&e.to_string())))?;
                    req.headers_mut().insert("Authorization", hv);
                }
                StreamingAuthScheme::None => {}
            }
        }

        let (mut socket, _resp) = tungstenite::connect(req)
            .map_err(|e| StreamingError::Connect(redact_auth(&e.to_string())))?;

        // For Gemini Live, send official setup handshake and await setupComplete
        // before emitting Ready or forwarding PCM chunks.
        if config.protocol == StreamingProtocol::GeminiLive {
            let setup_json = build_gemini_live_setup_json(&config).to_string();
            socket
                .send(Message::Text(setup_json.into()))
                .map_err(|e| StreamingError::Protocol(redact_auth(&e.to_string())))?;

            let deadline = Instant::now() + Duration::from_secs(6);
            configure_read_timeout(&mut socket, Duration::from_millis(250));
            let mut setup_ok = false;
            while Instant::now() < deadline {
                match socket.read() {
                    Ok(Message::Text(txt)) => {
                        if matches!(
                            parse_server_transcript_message(txt.as_str()),
                            ParsedTranscriptFrame::SetupComplete
                        ) {
                            setup_ok = true;
                            break;
                        }
                    }
                    Ok(Message::Binary(bin)) => {
                        if let Ok(txt) = std::str::from_utf8(&bin)
                            && matches!(
                                parse_server_transcript_message(txt),
                                ParsedTranscriptFrame::SetupComplete
                            )
                        {
                            setup_ok = true;
                            break;
                        }
                    }
                    Ok(Message::Close(frame)) => {
                        return Err(StreamingError::Protocol(format!(
                            "Gemini Live closed during setup: {}",
                            frame.map(|f| f.reason.to_string()).unwrap_or_default()
                        )));
                    }
                    Ok(_) => {}
                    Err(tungstenite::Error::Io(ref e))
                        if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                    Err(e) => {
                        return Err(StreamingError::Protocol(redact_auth(&e.to_string())));
                    }
                }
            }
            if !setup_ok {
                return Err(StreamingError::Protocol(
                    "Timed out waiting for Gemini setupComplete".to_string(),
                ));
            }
            if config.mode == FxckFlowMode::Ask {
                socket
                    .send(Message::Text(r#"{"realtimeInput":{"activityStart":{}}}"#.into()))
                    .map_err(|e| StreamingError::Protocol(redact_auth(&e.to_string())))?;
            }
        }

        configure_read_timeout(&mut socket, Duration::from_millis(20));
        on_event(StreamEvent::Ready {
            generation: config.generation,
        });

        let (tx, rx) = mpsc::channel::<WorkerCommand>();
        let join = thread::spawn(move || {
            run_streaming_worker(socket, config, rx, on_event);
        });

        Ok(StreamingHandle {
            tx,
            join: Some(join),
        })
    }
}

fn configure_read_timeout(
    socket: &mut WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>,
    timeout: Duration,
) {
    match socket.get_mut() {
        tungstenite::stream::MaybeTlsStream::Plain(tcp) => {
            let _ = tcp.set_read_timeout(Some(timeout));
            let _ = tcp.set_nodelay(true);
        }
        tungstenite::stream::MaybeTlsStream::Rustls(tls) => {
            let _ = tls.get_mut().set_read_timeout(Some(timeout));
            let _ = tls.get_mut().set_nodelay(true);
        }
        _ => {}
    }
}

fn send_audio_chunk<S: std::io::Read + std::io::Write>(
    socket: &mut WebSocket<S>,
    protocol: StreamingProtocol,
    sample_rate_hz: u32,
    pcm: Vec<u8>,
) -> Result<(), tungstenite::Error> {
    match protocol {
        StreamingProtocol::GeminiLive => {
            let frame = build_gemini_live_audio_frame(&pcm, sample_rate_hz);
            socket.send(Message::Text(frame.into()))
        }
        StreamingProtocol::DeepgramV1 | StreamingProtocol::FxckFlowJson => {
            socket.send(Message::Binary(pcm.into()))
        }
    }
}

fn run_streaming_worker<S: std::io::Read + std::io::Write, F: Fn(StreamEvent)>(
    mut socket: WebSocket<S>,
    config: StreamingAsrConfig,
    rx: mpsc::Receiver<WorkerCommand>,
    on_event: F,
) {
    let started = Instant::now();
    let generation = config.generation;
    let audio_cfg = AudioConfig {
        sample_rate_hz: config.sample_rate_hz,
        channels: 1,
        bits_per_sample: 16,
    };
    let mut batcher = AudioBatcher::for_config(
        audio_cfg,
        config.batch_window_ms.max(20),
        config.immediate_flushes,
    );
    let mut meter = VoiceMeter::default();
    let mut silence = HeadSilenceTracker::new(audio_cfg.sample_rate_hz);
    let mut final_segments: Vec<String> = Vec::new();
    let mut latest_interim = String::new();
    let mut first_partial_ms: Option<u64> = None;
    let is_gemini = config.protocol == StreamingProtocol::GeminiLive;
    let is_ask = is_gemini && config.mode == FxckFlowMode::Ask;
    let is_interpret = is_gemini && config.mode == FxckFlowMode::LiveInterpreter;
    let is_translate = is_gemini && config.mode == FxckFlowMode::TranslateText;
    let audio_seen = Cell::new(false);
    let turn_complete = Cell::new(false);
    let interrupted = Cell::new(false);
    let last_output = Cell::new(started);

    let handle_text_msg = |txt: &str,
                           segments: &mut Vec<String>,
                           interim: &mut String,
                           first_partial: &mut Option<u64>| {
        let messages = if is_gemini {
            gemini_frames(txt, config.mode)
        } else {
            vec![parse_server_transcript_message(txt)]
        };
        for frame in messages {
        match frame {
            ParsedTranscriptFrame::Interim(part) => {
                if first_partial.is_none() {
                    *first_partial = Some(started.elapsed().as_millis() as u64);
                }
                *interim = part;
                let combined = join_segments(segments, Some(interim));
                on_event(StreamEvent::Partial {
                    generation,
                    text: combined,
                });
            }
            ParsedTranscriptFrame::Final(seg) => {
                if first_partial.is_none() {
                    *first_partial = Some(started.elapsed().as_millis() as u64);
                }
                interim.clear();
                last_output.set(Instant::now());
                // Dedicated transcriber segments can legitimately repeat words.
                if is_gemini || segments.last().is_none_or(|prev| prev != &seg) {
                    segments.push(seg.clone());
                }
                on_event(StreamEvent::Final {
                    generation,
                    text: seg,
                });
            }
            ParsedTranscriptFrame::TurnComplete => turn_complete.set(true),
            ParsedTranscriptFrame::Interrupted => {
                if is_ask {
                    interrupted.set(true);
                }
            }
            ParsedTranscriptFrame::OutputCaption(caption) => {
                if !is_interpret {
                    last_output.set(Instant::now());
                }
                if first_partial.is_none() {
                    *first_partial = Some(started.elapsed().as_millis() as u64);
                }
                // Caption frames are streamed fragments; do not inject inter-fragment spaces.
                interim.push_str(&caption);
                on_event(StreamEvent::Partial { generation, text: interim.clone() });
            }
            ParsedTranscriptFrame::OutputAudioBase64(b64) => {
                if pcm_chunk_has_signal(&b64) {
                    audio_seen.set(true);
                    last_output.set(Instant::now());
                }
                on_event(StreamEvent::OutputAudio {
                    generation,
                    pcm_24khz_base64: b64,
                });
            }
            ParsedTranscriptFrame::GoAway(msg) => {
                on_event(StreamEvent::RecoverableError {
                    generation,
                    error_family: "go_away".to_string(),
                    message: msg,
                });
            }
            ParsedTranscriptFrame::SetupComplete | ParsedTranscriptFrame::Ignored => {}
        }
        }
    };

    let drain_incoming = |sock: &mut WebSocket<S>,
                          segments: &mut Vec<String>,
                          interim: &mut String,
                          first_partial: &mut Option<u64>|
     -> bool {
        for _ in 0..32 {
            match sock.read() {
                Ok(Message::Text(txt)) => {
                    handle_text_msg(txt.as_str(), segments, interim, first_partial);
                }
                Ok(Message::Binary(bin)) => {
                    if let Ok(txt) = std::str::from_utf8(&bin) {
                        handle_text_msg(txt, segments, interim, first_partial);
                    }
                }
                Ok(Message::Ping(payload)) => {
                    let _ = sock.send(Message::Pong(payload));
                }
                Ok(Message::Close(_)) => return true,
                Ok(_) => {}
                Err(tungstenite::Error::Io(ref e))
                    if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    return false;
                }
                Err(_) => return true,
            }
        }
        false
    };

    loop {
        match rx.recv_timeout(Duration::from_millis(15)) {
            Ok(WorkerCommand::Pcm(chunk)) => {
                let level = meter.observe_pcm_i16_le(&chunk);
                silence.observe(&chunk);
                on_event(StreamEvent::AudioLevel {
                    generation,
                    level,
                    head_silence_resolved: silence.is_resolved(),
                    head_silence_ms: silence.silence_ms(),
                });

                if let Some(batches) = batcher.add(chunk) {
                    for b in batches {
                        if let Err(err) = send_audio_chunk(
                            &mut socket,
                            config.protocol,
                            config.sample_rate_hz,
                            b,
                        ) {
                            on_event(StreamEvent::RecoverableError {
                                generation,
                                error_family: "ws_send".to_string(),
                                message: redact_auth(&err.to_string()),
                            });
                            return;
                        }
                    }
                }
                let _ = drain_incoming(
                    &mut socket,
                    &mut final_segments,
                    &mut latest_interim,
                    &mut first_partial_ms,
                );
            }
            Ok(WorkerCommand::Finish(reply_tx)) => {
                let leftover = batcher.flush_flattened();
                if !leftover.is_empty() {
                    let _ = send_audio_chunk(
                        &mut socket,
                        config.protocol,
                        config.sample_rate_hz,
                        leftover,
                    );
                }
                let close_ctrl = match config.protocol {
                    StreamingProtocol::GeminiLive if is_ask => r#"{"realtimeInput":{"activityEnd":{}}}"#,
                    StreamingProtocol::GeminiLive => build_gemini_live_audio_stream_end(),
                    StreamingProtocol::DeepgramV1 => r#"{"type":"CloseStream"}"#,
                    StreamingProtocol::FxckFlowJson => r#"{"kind":"commit"}"#,
                };
                let _ = socket.send(Message::Text(close_ctrl.into()));

                let requested_end = Instant::now();
                let deadline = requested_end + Duration::from_secs(if is_ask || is_interpret || is_translate { 16 } else { 4 });
                let mut confirmed_end = false;
                while Instant::now() < deadline {
                    let disconnected = drain_incoming(
                        &mut socket,
                        &mut final_segments,
                        &mut latest_interim,
                        &mut first_partial_ms,
                    );
                    if interrupted.get() {
                        break;
                    }
                    if is_gemini && turn_complete.get() {
                        confirmed_end = true;
                        break;
                    }
                    if disconnected {
                        break;
                    }
                    // The streaming transcription/translation models have no turn boundary.
                    // Drain after our mic-end signal and count only committed input or actual translated audio.
                    if is_gemini && !is_ask
                        && (if is_interpret { audio_seen.get() } else if is_translate { !latest_interim.trim().is_empty() } else { !final_segments.is_empty() && latest_interim.is_empty() })
                        && requested_end.max(last_output.get()).elapsed() >= Duration::from_millis(1100)
                    {
                        confirmed_end = true;
                        break;
                    }
                    thread::sleep(Duration::from_millis(15));
                }
                let _ = socket.close(None);
                on_event(StreamEvent::Closed {
                    generation,
                    reason: "finished".to_string(),
                });

                if is_gemini {
                    let result_received = if is_ask || is_interpret {
                        audio_seen.get()
                    } else if is_translate {
                        !latest_interim.trim().is_empty()
                    } else {
                        !final_segments.is_empty() && latest_interim.trim().is_empty()
                    };
                    if !confirmed_end || !result_received {
                        let msg = if is_ask || is_interpret {
                            "No complete response audio received"
                        } else if is_translate {
                            "No complete translation text received"
                        } else { "No complete transcript received" };
                        let _ = reply_tx.send(Err(StreamingError::Protocol(msg.into())));
                        return;
                    }
                }

                let raw_text = if is_ask || is_interpret || is_translate {
                    latest_interim.trim().to_string()
                } else {
                    join_segments(&final_segments, Some(&latest_interim))
                };
                on_event(StreamEvent::Completed {
                    generation,
                    raw_text: raw_text.clone(),
                    duration_ms: started.elapsed().as_millis() as u64,
                    time_to_first_partial_ms: first_partial_ms,
                });
                let _ = reply_tx.send(Ok(raw_text));
                return;
            }
            Ok(WorkerCommand::Cancel) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = socket.close(None);
                on_event(StreamEvent::Closed {
                    generation,
                    reason: "cancelled".to_string(),
                });
                return;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = drain_incoming(
                    &mut socket,
                    &mut final_segments,
                    &mut latest_interim,
                    &mut first_partial_ms,
                );
            }
        }
    }
}

// Gemini sends PCM packets during silence. Treat four samples above roughly -46 dBFS
// as a signal floor, not a speech detector; do not let quiet padding defer completion.
fn pcm_chunk_has_signal(base64: &str) -> bool {
    B64.decode(base64).is_ok_and(|bytes| {
        bytes.chunks_exact(2)
            .filter(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() >= 192)
            .take(4)
            .count() == 4
    })
}

fn redact_auth(msg: &str) -> String {
    if let Some(idx) = msg.find("key=") {
        let prefix = &msg[..idx + 4];
        format!("{prefix}[REDACTED]")
    } else {
        msg.to_string()
    }
}

fn join_segments(segments: &[String], tail: Option<&str>) -> String {
    let mut parts: Vec<&str> = segments.iter().map(String::as_str).collect();
    if let Some(t) = tail.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(t);
    }
    parts.join(" ")
}

/// Embedded local WebSocket ASR test server for PC verification and offline
/// testing. Speaks both FxckFlow JSON/binary AND Gemini Live `setup` / `realtimeInput` / `audioStreamEnd`.
pub struct LocalMockAsrServer {
    addr: String,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl LocalMockAsrServer {
    pub fn start(canned_final: Option<String>) -> Result<Self, StreamingError> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| StreamingError::Connect(e.to_string()))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| StreamingError::Connect(e.to_string()))?;
        let addr = listener
            .local_addr()
            .map_err(|e| StreamingError::Connect(e.to_string()))?
            .to_string();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);

        let join = thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let text_opt = canned_final.clone();
                        thread::spawn(move || handle_mock_client(stream, text_opt));
                    }
                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(15));
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(Self {
            addr,
            stop,
            join: Some(join),
        })
    }

    pub fn ws_url(&self) -> String {
        format!("ws://{}/listen", self.addr)
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for LocalMockAsrServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn handle_mock_client(stream: TcpStream, canned_final: Option<String>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(mut ws) = tungstenite::accept(stream) else {
        return;
    };

    let mut total_bytes: usize = 0;
    let mut chunk_count: usize = 0;
    let mut gemini_mode = false;
    let mut gemini_audio = false;
    let mut gemini_manual_activity = false;
    let mut activity_started = false;

    loop {
        match ws.read() {
            Ok(Message::Binary(data)) => {
                total_bytes += data.len();
                chunk_count += 1;
                let preview = build_preview(&canned_final, total_bytes, chunk_count);
                let frame = serde_json::json!({ "kind": "interim", "text": preview }).to_string();
                if ws.send(Message::Text(frame.into())).is_err() {
                    break;
                }
            }
            Ok(Message::Text(txt)) => {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(txt.as_str()) {
                    if val.get("setup").is_some() {
                        gemini_mode = true;
                        gemini_audio = val["setup"]["generationConfig"]["responseModalities"][0] == "AUDIO";
                        gemini_manual_activity = val["setup"]["realtimeInputConfig"]["automaticActivityDetection"]["disabled"] == true;
                        let _ = ws.send(Message::Text(r#"{"setupComplete":{}}"#.into()));
                        continue;
                    }
                    if let Some(ri) = val.get("realtimeInput") {
                        if ri.get("activityStart").is_some() {
                            activity_started = true;
                            continue;
                        }
                        if let Some(data_b64) = ri
                            .get("audio")
                            .and_then(|a| a.get("data"))
                            .and_then(|d| d.as_str())
                        {
                            if gemini_manual_activity && !activity_started {
                                let _ = ws.close(None);
                                break;
                            }
                            if let Ok(decoded) = B64.decode(data_b64) {
                                total_bytes += decoded.len();
                            }
                            chunk_count += 1;
                            let preview = build_preview(&canned_final, total_bytes, chunk_count);
                            let frame = serde_json::json!({
                                "serverContent": {
                                    "interimInputTranscription": { "text": preview }
                                }
                            })
                            .to_string();
                            let _ = ws.send(Message::Text(frame.into()));
                            continue;
                        }
                        if (gemini_manual_activity && activity_started && ri.get("activityEnd").is_some())
                            || (!gemini_manual_activity && ri["audioStreamEnd"] == true)
                        {
                            let final_text = build_final(&canned_final, total_bytes);
                            let frame = if gemini_audio {
                                serde_json::json!({
                                    "serverContent": {
                                        "modelTurn": { "parts": [{ "inlineData": { "mimeType": "audio/pcm;rate=24000", "data": "AAQA/AAEAPw=" } }] },
                                        "outputTranscription": { "text": final_text },
                                        "turnComplete": true
                                    }
                                })
                            } else {
                                serde_json::json!({
                                    "serverContent": {
                                        "inputTranscription": { "text": final_text },
                                        "turnComplete": true
                                    }
                                })
                            }.to_string();
                            let _ = ws.send(Message::Text(frame.into()));
                            let _ = ws.close(None);
                            break;
                        }
                    }
                }

                if txt.contains("CloseStream") || txt.contains("commit") {
                    let final_text = build_final(&canned_final, total_bytes);
                    let frame = if gemini_mode {
                        serde_json::json!({
                            "serverContent": {
                                "modelTurn": { "parts": [{ "text": final_text }] },
                                "turnComplete": true
                            }
                        })
                        .to_string()
                    } else {
                        serde_json::json!({ "kind": "final", "text": final_text }).to_string()
                    };
                    let _ = ws.send(Message::Text(frame.into()));
                    let _ = ws.close(None);
                    break;
                }
            }
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

fn build_preview(canned_final: &Option<String>, total_bytes: usize, chunk_count: usize) -> String {
    if let Some(full) = canned_final {
        let words: Vec<&str> = full.split_whitespace().collect();
        let take = chunk_count.min(words.len()).max(1);
        words[..take].join(" ")
    } else {
        let ms = (total_bytes * 1000) / 32_000;
        format!("streaming {ms}ms ({chunk_count} chunks)...")
    }
}

fn build_final(canned_final: &Option<String>, total_bytes: usize) -> String {
    canned_final.clone().unwrap_or_else(|| {
        let ms = (total_bytes * 1000) / 32_000;
        format!("FxckFlow local stream captured {ms}ms of 16kHz PCM audio")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;


    #[test]
    fn protocol_modes_do_not_cross_input_output_or_interim_fields() {
        use ParsedTranscriptFrame::*;
        let envelope = r#"{"serverContent":{"inputTranscription":{"text":"My question"},"outputTranscription":{"text":" The answer"},"modelTurn":{"parts":[{"inlineData":{"mimeType":"audio/pcm;rate=24000","data":"AQI="}},{"inlineData":{"mimeType":"audio/pcm;rate=24000","data":"AwQ="}},{"inlineData":{"mimeType":"image/png","data":"AQI="}}]},"turnComplete":true}}"#;
        assert_eq!(gemini_frames(envelope, FxckFlowMode::Ask), vec![
            OutputAudioBase64("AQI=".into()), OutputAudioBase64("AwQ=".into()),
            OutputCaption(" The answer".into()), TurnComplete,
        ]);
        assert_eq!(gemini_frames(envelope, FxckFlowMode::LiveInterpreter), gemini_frames(envelope, FxckFlowMode::Ask));
        assert_eq!(gemini_frames(envelope, FxckFlowMode::Dictate), vec![Final("My question".into()), TurnComplete]);
        let interim = r#"{"serverContent":{"interimInputTranscription":{"text":"maybe"}}}"#;
        assert_eq!(gemini_frames(interim, FxckFlowMode::Dictate), vec![Interim("maybe".into())]);
        assert_eq!(gemini_frames(envelope, FxckFlowMode::TranslateText), vec![OutputCaption(" The answer".into()), TurnComplete]);
        assert!(gemini_frames(interim, FxckFlowMode::TranslateText).is_empty());
        assert!(gemini_frames(interim, FxckFlowMode::Ask).is_empty());
        assert_eq!(gemini_frames(r#"{"serverContent":{"interrupted":true}}"#, FxckFlowMode::Ask), vec![Interrupted]);
    }

    #[test]
    fn audio_modes_use_only_audio_and_translation_settings_are_nested() {
        let mut cfg = StreamingAsrConfig::default();
        cfg.mode = FxckFlowMode::Ask;
        let ask = build_gemini_live_setup_json(&cfg);
        assert_eq!(ask["setup"]["generationConfig"]["responseModalities"], serde_json::json!(["AUDIO"]));
        assert!(ask["setup"]["outputAudioTranscription"].is_object());
        assert_eq!(ask["setup"]["realtimeInputConfig"]["automaticActivityDetection"]["disabled"], true);
        cfg.mode = FxckFlowMode::LiveInterpreter;
        cfg.target_language = Some("fr".into());
        let interpret = build_gemini_live_setup_json(&cfg);
        assert_eq!(interpret["setup"]["generationConfig"]["responseModalities"], serde_json::json!(["AUDIO"]));
        assert_eq!(interpret["setup"]["generationConfig"]["translationConfig"],
                   serde_json::json!({"targetLanguageCode":"fr","echoTargetLanguage":false}));
        assert!(interpret["setup"]["translationConfig"].is_null());
        cfg.mode = FxckFlowMode::TranslateText;
        let translate = build_gemini_live_setup_json(&cfg);
        assert_eq!(translate["setup"]["generationConfig"]["responseModalities"], serde_json::json!(["AUDIO"]));
        assert_eq!(translate["setup"]["generationConfig"]["translationConfig"]["echoTargetLanguage"], true);
    }

    #[test]
    fn streaming_transcriber_drains_final_segments_without_a_turn_complete() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let _ = ws.read().unwrap();
            ws.send(Message::Text(r#"{"setupComplete":{}}"#.into())).unwrap();
            ws.send(Message::Text(r#"{"serverContent":{"inputTranscription":{"text":"first"}}}"#.into())).unwrap();
            while let Ok(m) = ws.read() {
                if matches!(m, Message::Text(ref s) if s.contains("audioStreamEnd")) {
                    thread::sleep(Duration::from_millis(230));
                    ws.send(Message::Text(r#"{"serverContent":{"inputTranscription":{"text":"second"}}}"#.into())).unwrap();
                }
            }
        });
        let cfg = StreamingAsrConfig { ws_url: format!("ws://{addr}"), auth_scheme: StreamingAuthScheme::None, ..Default::default() };
        let result = StreamingSession::start(cfg, |_| {}).unwrap().finish().unwrap();
        assert_eq!(result, "first second");
        server.join().unwrap();
    }


    #[test]
    fn translation_text_never_accepts_input_or_audio_as_translated_text() {
        for send_caption in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let server = thread::spawn(move || {
                let (stream, _) = listener.accept().unwrap();
                let mut ws = tungstenite::accept(stream).unwrap();
                let _ = ws.read().unwrap();
                ws.send(Message::Text(r#"{"setupComplete":{}}"#.into())).unwrap();
                while let Ok(m) = ws.read() {
                    if matches!(m, Message::Text(ref s) if s.contains("audioStreamEnd")) {
                        ws.send(Message::Text(r#"{"serverContent":{"inputTranscription":{"text":"Good morning"},"modelTurn":{"parts":[{"inlineData":{"mimeType":"audio/pcm;rate=24000","data":"AQI="}}]}}}"#.into())).unwrap();
                        if send_caption {
                            ws.send(Message::Text(r#"{"serverContent":{"outputTranscription":{"text":"Buenos"}}}"#.into())).unwrap();
                            ws.send(Message::Text(r#"{"serverContent":{"outputTranscription":{"text":" días"}}}"#.into())).unwrap();
                        } else {
                            ws.close(None).unwrap();
                            break;
                        }
                    }
                }
            });
            let cfg = StreamingAsrConfig { ws_url: format!("ws://{addr}"), auth_scheme: StreamingAuthScheme::None, mode: FxckFlowMode::TranslateText, ..Default::default() };
            let result = StreamingSession::start(cfg, |event| {
                assert!(!matches!(event, StreamEvent::OutputAudio { .. }));
            }).unwrap().finish();
            if send_caption {
                assert_eq!(result.unwrap(), "Buenos días");
            } else {
                assert!(result.is_err());
            }
            server.join().unwrap();
        }
    }

    #[test]
    fn audio_only_success_differs_from_microphone_echo() {
        for (mode, sent_audio, success) in [
            (FxckFlowMode::LiveInterpreter, true, true),
            (FxckFlowMode::Ask, true, true),
            (FxckFlowMode::Ask, false, false),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let server = thread::spawn(move || {
                let (stream, _) = listener.accept().unwrap();
                let mut ws = tungstenite::accept(stream).unwrap();
                let _ = ws.read().unwrap();
                ws.send(Message::Text(r#"{"setupComplete":{}}"#.into())).unwrap();
                let mut activity_count = 0;
                while let Ok(m) = ws.read() {
                    if matches!(m, Message::Text(ref s) if s.contains("activityStart")) {
                        activity_count += 1;
                    }
                    if matches!(m, Message::Text(ref s) if s.contains("audioStreamEnd") || s.contains("activityEnd")) {
                        assert_eq!(activity_count, usize::from(mode == FxckFlowMode::Ask));
                        assert!(matches!(m, Message::Text(ref s) if s.contains(if mode == FxckFlowMode::Ask { "activityEnd" } else { "audioStreamEnd" })));
                        let mut content = serde_json::json!({"inputTranscription":{"text":"user mic only"}});
                        if sent_audio {
                            content["modelTurn"] = serde_json::json!({"parts":[{"inlineData":{"mimeType":"audio/pcm;rate=24000","data":"AAQA/AAEAPw="}}]});
                        }
                        if mode == FxckFlowMode::Ask {
                            content["turnComplete"] = serde_json::Value::Bool(true);
                        }
                        ws.send(Message::Text(serde_json::json!({"serverContent": content}).to_string().into())).unwrap();
                    }
                }
            });
            let cfg = StreamingAsrConfig { ws_url: format!("ws://{addr}"), auth_scheme: StreamingAuthScheme::None, mode, ..Default::default() };
            let result = StreamingSession::start(cfg, |_| {}).unwrap().finish();
            if success {
                assert_eq!(result.unwrap(), "");
            } else {
                assert!(result.is_err());
            }
            server.join().unwrap();
        }
    }

    #[test]
    fn parses_gemini_live_deepgram_and_fxckflow_frames() {
        assert_eq!(
            parse_server_transcript_message(r#"{"setupComplete":{}}"#),
            ParsedTranscriptFrame::SetupComplete
        );

        let gem_interim = r#"{"serverContent":{"inputTranscription":{"text":"Namaste duniya"}}}"#;
        assert_eq!(
            parse_server_transcript_message(gem_interim),
            ParsedTranscriptFrame::Interim("Namaste duniya".into())
        );

        let gem_final = r#"{"serverContent":{"modelTurn":{"parts":[{"text":"Hello world"}]},"turnComplete":true}}"#;
        assert_eq!(
            parse_server_transcript_message(gem_final),
            ParsedTranscriptFrame::Final("Hello world".into())
        );

        let dg_final = r#"{"type":"Results","is_final":true,"channel":{"alternatives":[{"transcript":"hello world"}]}}"#;
        assert_eq!(
            parse_server_transcript_message(dg_final),
            ParsedTranscriptFrame::Final("hello world".into())
        );
    }

    #[test]
    fn builds_official_gemini_live_setup_and_audio_frames() {
        let cfg = StreamingAsrConfig::default();
        let setup = build_gemini_live_setup_json(&cfg);
        assert_eq!(setup["setup"]["model"], "models/gemini-3.5-transcribe-live");
        assert_eq!(setup["setup"]["generationConfig"]["responseModalities"][0], "TEXT");

        let audio_json: serde_json::Value =
            serde_json::from_str(&build_gemini_live_audio_frame(&[1, 2, 3, 4], 16_000)).unwrap();
        assert_eq!(
            audio_json["realtimeInput"]["audio"]["mimeType"],
            "audio/pcm;rate=16000"
        );
        assert_eq!(audio_json["realtimeInput"]["audio"]["data"], "AQIDBA==");
        assert_eq!(
            build_gemini_live_audio_stream_end(),
            r#"{"realtimeInput":{"audioStreamEnd":true}}"#
        );
    }

    #[test]
    fn streams_gemini_live_protocol_against_local_mock_server() {
        let server = LocalMockAsrServer::start(Some(
            "Gemini live protocol verified locally.".to_string(),
        ))
        .unwrap();

        let events = Arc::new(Mutex::new(Vec::<StreamEvent>::new()));
        let events_cb = Arc::clone(&events);

        let cfg = StreamingAsrConfig {
            ws_url: server.ws_url(),
            api_key: String::new(),
            auth_scheme: StreamingAuthScheme::None,
            protocol: StreamingProtocol::GeminiLive,
            mode: FxckFlowMode::Dictate,
            model: "models/gemini-3.5-transcribe-live".to_string(),
            target_language: None,
            generation: 7,
            batch_window_ms: 40,
            immediate_flushes: 2,
            sample_rate_hz: 16_000,
        };

        let handle = StreamingSession::start(cfg, move |ev| {
            events_cb.lock().unwrap().push(ev);
        })
        .unwrap();

        let speech = vec![0x20_u8; 1280];
        for _ in 0..4 {
            handle.push_pcm(speech.clone()).unwrap();
            thread::sleep(Duration::from_millis(25));
        }

        let transcript = handle.finish().unwrap();
        assert_eq!(transcript, "Gemini live protocol verified locally.");

        let collected = events.lock().unwrap();
        assert!(collected.iter().any(|e| matches!(e, StreamEvent::Ready { generation: 7 })));
        assert!(collected.iter().any(|e| matches!(e, StreamEvent::Partial { generation: 7, .. })));
        assert!(collected.iter().any(|e| matches!(e, StreamEvent::Completed { generation: 7, .. })));

        server.stop();
    }
}

#[cfg(test)]
mod stress_failure_tests {
    use super::*;

    #[test]
    fn same_frame_completion_commits_transcription() {
        assert!(matches!(
            parse_server_transcript_message(r#"{"serverContent":{"inputTranscription":{"text":"complete"},"turnComplete":true}}"#),
            ParsedTranscriptFrame::Final(text) if text == "complete"
        ));
    }

    // Fake provider returns only a preview and disconnects at end of input.
    #[test]
    fn interrupted_gemini_session_does_not_commit_partial_text() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let fake = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut ws = tungstenite::accept(tcp).unwrap();
            ws.read().unwrap();
            ws.send(Message::Text(r#"{"setupComplete":{}}"#.into())).unwrap();
            ws.read().unwrap();
            ws.send(Message::Text(r#"{"serverContent":{"interimInputTranscription":{"text":"unfinished sentence"}}}"#.into())).unwrap();
            while let Ok(m) = ws.read() {
                if matches!(m, Message::Text(ref s) if s.contains("audioStreamEnd")) { break; }
            }
            drop(ws);
        });
        let cfg = StreamingAsrConfig {
            ws_url: url,
            api_key: String::new(),
            auth_scheme: StreamingAuthScheme::None,
            protocol: StreamingProtocol::GeminiLive,
            mode: FxckFlowMode::Dictate,
            model: "fixture".into(),
            target_language: None,
            generation: 42,
            batch_window_ms: 20,
            immediate_flushes: 2,
            sample_rate_hz: 16_000,
        };
        let handle = StreamingSession::start(cfg, |_| {}).unwrap();
        handle.push_pcm(vec![0x20; 1280]).unwrap();
        let result = handle.finish();
        fake.join().unwrap();
        assert!(result.is_err(), "incomplete input must not be committed: {result:?}");
    }
}


#[cfg(test)]
mod stress_modes {
    use super::*;

    #[test]
    fn mode_wire_contract_and_repeated_loopback_sessions() {
        use FxckFlowMode::{Ask, Dictate, LiveInterpreter, TranslateText};
        let server = LocalMockAsrServer::start(Some("verified loopback".into())).unwrap();
        for mode in [Dictate, TranslateText, LiveInterpreter, Ask] {
            for generation in 1..=8 {
                let cfg = StreamingAsrConfig {
                    ws_url: server.ws_url(),
                    api_key: String::new(),
                    auth_scheme: StreamingAuthScheme::None,
                    protocol: StreamingProtocol::GeminiLive,
                    mode,
                    model: "fixture".into(),
                    target_language: Some("en".into()),
                    generation,
                    batch_window_ms: 20,
                    immediate_flushes: 2,
                    sample_rate_hz: 16000,
                };
                let setup = build_gemini_live_setup_json(&cfg);
                assert!(setup["setup"]["inputAudioTranscription"].is_object());
                if matches!(mode, LiveInterpreter | TranslateText) {
                    assert_eq!(setup["setup"]["generationConfig"]["translationConfig"]["targetLanguageCode"], "en");
                } else {
                    assert!(setup["setup"]["generationConfig"]["translationConfig"].is_null());
                }
                assert_eq!(setup["setup"]["systemInstruction"].is_object(), mode == Ask);
                let h = StreamingSession::start(cfg, |_| {}).unwrap();
                h.push_pcm(vec![32; 1280]).unwrap();
                if generation % 2 == 0 {
                    h.cancel();
                } else {
                    assert_eq!(h.finish().unwrap(), "verified loopback");
                }
            }
        }
    }
}

