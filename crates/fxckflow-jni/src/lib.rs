//! Android JNI bridge (`libfxckflow_jni.so`) exposing `fxckflow-core` audio DSP,
//! product modes, dictation state machine, Gemini Live / WebSocket streaming ASR,
//! focus-guard & insertion policies, SQLite storage, and REST Gemini/Whisper
//! adapters to Kotlin (`com.fxckflow.rust.FxckFlowNativeBridge`).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

use fxckflow_core::audio::{AudioConfig, HeadSilenceTracker, VoiceMeter, wav_header};
use fxckflow_core::modes::FxckFlowMode;
use fxckflow_core::personalization::{
    AppCategorizer, DictionaryEntry, SnippetRule, StyleCategory, TextPersonalizer, WritingStyle,
};
use fxckflow_core::policy::{
    FocusIdentity, FocusSnapshot, can_safely_undo, compose_node_text_edit,
    decide_bubble_visibility, evaluate_commit_guard, plan_insertion_tiers,
};
use fxckflow_core::state::{DictationErrorKind, DictationStateMachine, DictationStatus};
use fxckflow_core::storage::{FlowStore, NewTranscription};
use fxckflow_core::streaming::{
    LocalMockAsrServer, StreamEvent, StreamingAsrConfig, StreamingHandle, StreamingSession,
};
use fxckflow_core::transport::{
    AsrConfig, rewrite_transcript, transcribe_pcm,
};
use jni::JNIEnv;
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jfloat, jint, jlong, jstring};
use serde::{Deserialize, Serialize};

struct EngineRuntime {
    meter: VoiceMeter,
    silence: HeadSilenceTracker,
    state: DictationStateMachine,
    store: Option<FlowStore>,
    stream: Option<StreamingHandle>,
    stream_events: Arc<Mutex<VecDeque<StreamEvent>>>,
    mock_server: Option<LocalMockAsrServer>,
}

impl EngineRuntime {
    fn new() -> Self {
        let cfg = AudioConfig::default();
        Self {
            meter: VoiceMeter::default(),
            silence: HeadSilenceTracker::new(cfg.sample_rate_hz),
            state: DictationStateMachine::default(),
            store: None,
            stream: None,
            stream_events: Arc::new(Mutex::new(VecDeque::with_capacity(128))),
            mock_server: None,
        }
    }
}

static RUNTIME: OnceLock<Mutex<EngineRuntime>> = OnceLock::new();

fn runtime() -> &'static Mutex<EngineRuntime> {
    RUNTIME.get_or_init(|| Mutex::new(EngineRuntime::new()))
}

fn read_jstring(env: &mut JNIEnv, s: JString) -> Option<String> {
    if s.is_null() {
        return None;
    }
    env.get_string(&s).ok().map(Into::into)
}

fn make_jstring(env: &mut JNIEnv, val: &str) -> jstring {
    match env.new_string(val) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[derive(Serialize)]
struct AudioFrameMetrics {
    level: f32,
    head_silence_resolved: bool,
    head_silence_ms: u64,
}

#[derive(Deserialize)]
struct ComposeEditRequest {
    existing: String,
    sel_start_utf16: Option<usize>,
    sel_end_utf16: Option<usize>,
    dictated: String,
}

#[derive(Serialize)]
struct TranscribeOutcome {
    ok: bool,
    final_text: String,
    audio_only: bool,
    raw_text: String,
    translated_text: Option<String>,
    error: Option<String>,
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeInitStorage(
    mut env: JNIEnv,
    _class: JClass,
    db_path: JString,
) -> jboolean {
    let Some(path) = read_jstring(&mut env, db_path) else {
        return 0;
    };
    let Ok(store) = FlowStore::open(&path) else {
        return 0;
    };
    let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    rt.store = Some(store);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeResetAudioSession(
    _env: JNIEnv,
    _class: JClass,
    sample_rate_hz: jint,
) {
    let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    rt.meter.reset();
    rt.silence = HeadSilenceTracker::new(sample_rate_hz.max(8000) as u32);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeObserveAudioFrame(
    mut env: JNIEnv,
    _class: JClass,
    pcm_bytes: JByteArray,
) -> jstring {
    let Ok(bytes) = env.convert_byte_array(pcm_bytes) else {
        return std::ptr::null_mut();
    };
    let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let level = rt.meter.observe_pcm_i16_le(&bytes);
    rt.silence.observe(&bytes);
    let metrics = AudioFrameMetrics {
        level,
        head_silence_resolved: rt.silence.is_resolved(),
        head_silence_ms: rt.silence.silence_ms(),
    };
    let json = serde_json::to_string(&metrics).unwrap_or_else(|_| "{}".to_string());
    make_jstring(&mut env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeObserveAudioLevel(
    env: JNIEnv,
    _class: JClass,
    pcm_bytes: JByteArray,
) -> jfloat {
    let Ok(bytes) = env.convert_byte_array(pcm_bytes) else {
        return 0.0;
    };
    let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    rt.silence.observe(&bytes);
    rt.meter.observe_pcm_i16_le(&bytes)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeBuildWavHeader(
    env: JNIEnv,
    _class: JClass,
    sample_rate_hz: jint,
    channels: jint,
    bits_per_sample: jint,
    total_audio_len: jlong,
) -> jni::sys::jbyteArray {
    let hdr = wav_header(
        sample_rate_hz.max(1) as u32,
        channels.max(1) as u16,
        bits_per_sample.max(8) as u16,
        total_audio_len.max(0) as u32,
    );
    match env.byte_array_from_slice(&hdr) {
        Ok(arr) => arr.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeBeginDictation(
    _env: JNIEnv,
    _class: JClass,
    now_ms: jlong,
) -> jlong {
    let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    match rt.state.begin_session(now_ms.max(0) as u64) {
        Ok(gen_id) => gen_id as jlong,
        Err(_) => -1,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeTransitionDictation(
    mut env: JNIEnv,
    _class: JClass,
    generation: jlong,
    status_kind: JString,
    error_message: JString,
    now_ms: jlong,
) -> jboolean {
    let Some(kind) = read_jstring(&mut env, status_kind) else {
        return 0;
    };
    let err_msg = read_jstring(&mut env, error_message).unwrap_or_default();
    let target = match kind.as_str() {
        "idle" => DictationStatus::Idle,
        "initializing" => DictationStatus::Initializing,
        "listening" => DictationStatus::Listening,
        "processing" => DictationStatus::Processing,
        "dismissed" => DictationStatus::Dismissed,
        "error" => DictationStatus::Error {
            reason: DictationErrorKind::Internal,
            message: err_msg,
        },
        _ => return 0,
    };
    let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    match rt
        .state
        .transition(generation.max(0) as u64, target, now_ms.max(0) as u64)
    {
        Ok(()) => 1,
        Err(_) => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeForceResetDictation(
    _env: JNIEnv,
    _class: JClass,
    now_ms: jlong,
) {
    let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    rt.state.force_reset(now_ms.max(0) as u64);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeStartStreaming(
    mut env: JNIEnv,
    _class: JClass,
    streaming_config_json: JString,
) -> jstring {
    let Some(raw) = read_jstring(&mut env, streaming_config_json) else {
        return make_jstring(&mut env, r#"{"ok":false,"error":"Missing streaming config"}"#);
    };
    let Ok(cfg) = serde_json::from_str::<StreamingAsrConfig>(&raw) else {
        return make_jstring(&mut env, r#"{"ok":false,"error":"Invalid streaming config JSON"}"#);
    };

    let queue = {
        let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(old) = rt.stream.take() {
            old.cancel();
        }
        let mut q = rt.stream_events.lock().unwrap_or_else(|e| e.into_inner());
        q.clear();
        Arc::clone(&rt.stream_events)
    };

    let q_cb = Arc::clone(&queue);
    match StreamingSession::start(cfg, move |ev| {
        let mut q = q_cb.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= 128 {
            q.pop_front();
        }
        q.push_back(ev);
    }) {
        Ok(handle) => {
            let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
            rt.stream = Some(handle);
            make_jstring(&mut env, r#"{"ok":true}"#)
        }
        Err(err) => {
            let msg = serde_json::json!({"ok": false, "error": err.to_string()}).to_string();
            make_jstring(&mut env, &msg)
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativePushStreamingPcm(
    env: JNIEnv,
    _class: JClass,
    pcm_bytes: JByteArray,
) -> jboolean {
    let Ok(bytes) = env.convert_byte_array(pcm_bytes) else {
        return 0;
    };
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let Some(handle) = rt.stream.as_ref() else {
        return 0;
    };
    u8::from(handle.push_pcm(bytes).is_ok())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativePollStreamingEvents(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let queue = {
        let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
        Arc::clone(&rt.stream_events)
    };
    let drained: Vec<StreamEvent> = {
        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
        q.drain(..).collect()
    };
    let out = serde_json::to_string(&drained).unwrap_or_else(|_| "[]".to_string());
    make_jstring(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeFinishStreamingAndProcess(
    mut env: JNIEnv,
    _class: JClass,
    asr_config_json: JString,
    mode_json: JString,
    _target_language: JString,
    package_name: JString,
    browser_host: JString,
    duration_ms: jlong,
    now_ms: jlong,
) -> jstring {
    let handle = {
        let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
        rt.stream.take()
    };
    let Some(handle) = handle else {
        return make_outcome(&mut env, false, "", "", None, Some("No active streaming session"));
    };

    let raw_text = match handle.finish() {
        Ok(text) => text,
        Err(err) => return make_outcome(&mut env, false, "", "", None, Some(&err.to_string())),
    };

    let asr_cfg = read_jstring(&mut env, asr_config_json)
        .and_then(|s| serde_json::from_str::<AsrConfig>(&s).ok())
        .unwrap_or_default();
    let mode = read_jstring(&mut env, mode_json)
        .and_then(|s| serde_json::from_str::<FxckFlowMode>(&s).ok())
        .unwrap_or(FxckFlowMode::Dictate);
    let pkg = read_jstring(&mut env, package_name);
    let host = read_jstring(&mut env, browser_host);
    if raw_text.trim().is_empty() {
        if matches!(mode, FxckFlowMode::Ask | FxckFlowMode::LiveInterpreter) {
            // The streaming worker only returns a successful blank result for confirmed output audio.
            return make_outcome(&mut env, true, "", "", None, None);
        }
        return make_outcome(&mut env, false, "", "", None, Some("No speech detected"));
    }
    finalize_and_persist(
        &mut env,
        &asr_cfg,
        mode,
        &raw_text,
        pkg,
        host,
        duration_ms,
        now_ms,
        "gemini-live",
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeCancelStreaming(
    _env: JNIEnv,
    _class: JClass,
) {
    let handle = {
        let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
        rt.stream.take()
    };
    if let Some(h) = handle {
        h.cancel();
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeStartLocalMockAsr(
    mut env: JNIEnv,
    _class: JClass,
    canned_text: JString,
) -> jstring {
    let canned = read_jstring(&mut env, canned_text).filter(|s| !s.trim().is_empty());
    let mut rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(old) = rt.mock_server.take() {
        old.stop();
    }
    match LocalMockAsrServer::start(canned) {
        Ok(srv) => {
            let url = srv.ws_url();
            rt.mock_server = Some(srv);
            make_jstring(&mut env, &url)
        }
        Err(_) => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeDecideBubbleVisibility(
    mut env: JNIEnv,
    _class: JClass,
    focus_json: JString,
    allow_own_app: jboolean,
) -> jstring {
    let Some(raw) = read_jstring(&mut env, focus_json) else {
        return std::ptr::null_mut();
    };
    let Ok(snap) = serde_json::from_str::<FocusSnapshot>(&raw) else {
        return std::ptr::null_mut();
    };
    let decision = decide_bubble_visibility(&snap, allow_own_app != 0);
    let out = serde_json::to_string(&decision).unwrap_or_else(|_| "{}".to_string());
    make_jstring(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeEvaluateCommitGuard(
    mut env: JNIEnv,
    _class: JClass,
    start_focus_json: JString,
    current_focus_json: JString,
) -> jstring {
    let (Some(start_raw), Some(cur_raw)) = (
        read_jstring(&mut env, start_focus_json),
        read_jstring(&mut env, current_focus_json),
    ) else {
        return make_jstring(&mut env, r#"{"decision":"fallback_to_copy","reason":"no_editable_focus"}"#);
    };
    let (Ok(start), Ok(cur)) = (
        serde_json::from_str::<FocusIdentity>(&start_raw),
        serde_json::from_str::<FocusSnapshot>(&cur_raw),
    ) else {
        return make_jstring(&mut env, r#"{"decision":"fallback_to_copy","reason":"no_editable_focus"}"#);
    };
    let decision = evaluate_commit_guard(&start, &cur);
    let out = serde_json::to_string(&decision).unwrap_or_else(|_| "{}".to_string());
    make_jstring(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeCanSafelyUndo(
    mut env: JNIEnv,
    _class: JClass,
    text_before_cursor: JString,
    last_injected: JString,
) -> jboolean {
    let (Some(before), Some(last)) = (
        read_jstring(&mut env, text_before_cursor),
        read_jstring(&mut env, last_injected),
    ) else {
        return 0;
    };
    u8::from(can_safely_undo(&before, &last))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativePlanInsertion(
    mut env: JNIEnv,
    _class: JClass,
    focus_json: JString,
) -> jstring {
    let Some(raw) = read_jstring(&mut env, focus_json) else {
        return std::ptr::null_mut();
    };
    let Ok(snap) = serde_json::from_str::<FocusSnapshot>(&raw) else {
        return std::ptr::null_mut();
    };
    let tiers = plan_insertion_tiers(&snap);
    let out = serde_json::to_string(&tiers).unwrap_or_else(|_| "[]".to_string());
    make_jstring(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeComposeNodeEdit(
    mut env: JNIEnv,
    _class: JClass,
    request_json: JString,
) -> jstring {
    let Some(raw) = read_jstring(&mut env, request_json) else {
        return std::ptr::null_mut();
    };
    let Ok(req) = serde_json::from_str::<ComposeEditRequest>(&raw) else {
        return std::ptr::null_mut();
    };
    let edit = compose_node_text_edit(
        &req.existing,
        req.sel_start_utf16,
        req.sel_end_utf16,
        &req.dictated,
    );
    let out = serde_json::to_string(&edit).unwrap_or_else(|_| "{}".to_string());
    make_jstring(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeTranscribeAndProcess(
    mut env: JNIEnv,
    _class: JClass,
    pcm_bytes: JByteArray,
    asr_config_json: JString,
    mode_json: JString,
    _target_language: JString,
    package_name: JString,
    browser_host: JString,
    duration_ms: jlong,
    now_ms: jlong,
) -> jstring {
    let Ok(pcm) = env.convert_byte_array(pcm_bytes) else {
        return make_outcome(&mut env, false, "", "", None, Some("Failed to read PCM bytes"));
    };
    let Some(cfg_raw) = read_jstring(&mut env, asr_config_json) else {
        return make_outcome(&mut env, false, "", "", None, Some("Missing ASR config"));
    };
    let Ok(asr_cfg) = serde_json::from_str::<AsrConfig>(&cfg_raw) else {
        return make_outcome(&mut env, false, "", "", None, Some("Invalid ASR config JSON"));
    };
    let mode = read_jstring(&mut env, mode_json)
        .and_then(|s| serde_json::from_str::<FxckFlowMode>(&s).ok())
        .unwrap_or(FxckFlowMode::Dictate);
    if matches!(mode, FxckFlowMode::Ask | FxckFlowMode::LiveInterpreter | FxckFlowMode::TranslateText) {
        return make_outcome(&mut env, false, "", "", None, Some("This mode requires a live response"));
    }
    let pkg = read_jstring(&mut env, package_name);
    let host = read_jstring(&mut env, browser_host);

    let hints = {
        let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(store) = rt.store.as_ref() {
            let dict = store.list_dictionary_words().unwrap_or_default();
            let snips = store.list_snippets().unwrap_or_default();
            TextPersonalizer::new(dict, snips).vocabulary_hints()
        } else {
            Vec::new()
        }
    };

    let raw_text = match transcribe_pcm(&asr_cfg, &pcm, AudioConfig::default(), &hints) {
        Ok(text) => text,
        Err(err) => return make_outcome(&mut env, false, "", "", None, Some(&err.to_string())),
    };

    finalize_and_persist(
        &mut env,
        &asr_cfg,
        mode,
        &raw_text,
        pkg,
        host,
        duration_ms,
        now_ms,
        &asr_cfg.model,
    )
}

#[allow(clippy::too_many_arguments)]
fn finalize_and_persist(
    env: &mut JNIEnv,
    asr_cfg: &AsrConfig,
    mode: FxckFlowMode,
    raw_text: &str,
    pkg: Option<String>,
    host: Option<String>,
    duration_ms: jlong,
    now_ms: jlong,
    backend_label: &str,
) -> jstring {
    let category = AppCategorizer::categorize(pkg.as_deref(), host.as_deref());
    let (style, personalizer) = {
        let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(store) = rt.store.as_ref() {
            let style = store
                .get_style_preference(category)
                .unwrap_or(WritingStyle::Natural);
            let dict = store.list_dictionary_words().unwrap_or_default();
            let snips = store.list_snippets().unwrap_or_default();
            (style, TextPersonalizer::new(dict, snips))
        } else {
            (WritingStyle::Natural, TextPersonalizer::default())
        }
    };

    let final_text = if mode == FxckFlowMode::Dictate {
        let rewritten = rewrite_transcript(asr_cfg, raw_text, category, style)
            .unwrap_or_else(|_| raw_text.to_string());
        personalizer.apply(&rewritten, style)
    } else {
        // Preserve response captions and translate the actual transcript, not a styled rewrite.
        raw_text.to_string()
    };

    let translated_text = (mode == FxckFlowMode::TranslateText).then(|| final_text.clone());

    {
        let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(store) = rt.store.as_ref() {
            let _ = store.insert_transcription(&NewTranscription {
                created_at_ms: now_ms,
                raw_text: raw_text.to_string(),
                final_text: translated_text.clone().unwrap_or_else(|| final_text.clone()),
                package_name: pkg,
                style_category: category,
                duration_ms,
                backend: backend_label.to_string(),
            });
        }
    }

    make_outcome(env, true, &final_text, raw_text, translated_text, None)
}

fn make_outcome(
    env: &mut JNIEnv,
    ok: bool,
    final_text: &str,
    raw_text: &str,
    translated_text: Option<String>,
    error: Option<&str>,
) -> jstring {
    let out = TranscribeOutcome {
        ok,
        final_text: final_text.to_string(),
        audio_only: ok && final_text.is_empty() && raw_text.is_empty(),
        raw_text: raw_text.to_string(),
        translated_text,
        error: error.map(str::to_string),
    };
    let json = serde_json::to_string(&out).unwrap_or_else(|_| "{}".to_string());
    make_jstring(env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeProcessAndRecord(
    mut env: JNIEnv,
    _class: JClass,
    raw_text: JString,
    package_name: JString,
    browser_host: JString,
    duration_ms: jlong,
    backend: JString,
    now_ms: jlong,
) -> jstring {
    let Some(raw) = read_jstring(&mut env, raw_text) else {
        return std::ptr::null_mut();
    };
    let pkg = read_jstring(&mut env, package_name);
    let host = read_jstring(&mut env, browser_host);
    let backend_str = read_jstring(&mut env, backend).unwrap_or_else(|| "unknown".into());

    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = rt.store.as_ref() else {
        return std::ptr::null_mut();
    };
    match store.process_and_record(
        &raw,
        pkg.as_deref(),
        host.as_deref(),
        duration_ms,
        &backend_str,
        now_ms,
    ) {
        Ok(rec) => {
            let out = serde_json::to_string(&rec).unwrap_or_else(|_| "{}".to_string());
            make_jstring(&mut env, &out)
        }
        Err(_) => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeListHistory(
    mut env: JNIEnv,
    _class: JClass,
    limit: jint,
) -> jstring {
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = rt.store.as_ref() else {
        return make_jstring(&mut env, "[]");
    };
    let list = store
        .list_transcriptions(limit.max(1) as usize)
        .unwrap_or_default();
    let out = serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string());
    make_jstring(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeGetStats(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let stats = rt
        .store
        .as_ref()
        .and_then(|s| s.stats().ok())
        .unwrap_or_default();
    let out = serde_json::to_string(&stats).unwrap_or_else(|_| "{}".to_string());
    make_jstring(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeListDictionaryWords(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let list = rt
        .store
        .as_ref()
        .and_then(|s| s.list_dictionary_words().ok())
        .unwrap_or_default();
    let out = serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string());
    make_jstring(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeUpsertDictionaryWord(
    mut env: JNIEnv,
    _class: JClass,
    trigger: JString,
    replacement: JString,
    case_sensitive: jboolean,
    now_ms: jlong,
) -> jboolean {
    let (Some(trig), Some(repl)) = (
        read_jstring(&mut env, trigger),
        read_jstring(&mut env, replacement),
    ) else {
        return 0;
    };
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = rt.store.as_ref() else {
        return 0;
    };
    let entry = DictionaryEntry {
        trigger: trig,
        replacement: repl,
        case_sensitive: case_sensitive != 0,
    };
    u8::from(store.upsert_dictionary_word(&entry, now_ms).is_ok())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeDeleteDictionaryWord(
    mut env: JNIEnv,
    _class: JClass,
    trigger: JString,
) -> jboolean {
    let Some(trig) = read_jstring(&mut env, trigger) else {
        return 0;
    };
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = rt.store.as_ref() else {
        return 0;
    };
    u8::from(store.delete_dictionary_word(&trig).is_ok())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeListSnippets(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let list = rt
        .store
        .as_ref()
        .and_then(|s| s.list_snippets().ok())
        .unwrap_or_default();
    let out = serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string());
    make_jstring(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeUpsertSnippet(
    mut env: JNIEnv,
    _class: JClass,
    trigger: JString,
    expansion: JString,
    now_ms: jlong,
) -> jboolean {
    let (Some(trig), Some(exp)) = (
        read_jstring(&mut env, trigger),
        read_jstring(&mut env, expansion),
    ) else {
        return 0;
    };
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = rt.store.as_ref() else {
        return 0;
    };
    let rule = SnippetRule {
        trigger: trig,
        expansion: exp,
    };
    u8::from(store.upsert_snippet(&rule, now_ms).is_ok())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeDeleteSnippet(
    mut env: JNIEnv,
    _class: JClass,
    trigger: JString,
) -> jboolean {
    let Some(trig) = read_jstring(&mut env, trigger) else {
        return 0;
    };
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = rt.store.as_ref() else {
        return 0;
    };
    u8::from(store.delete_snippet(&trig).is_ok())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeListStylePreferences(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let list = rt
        .store
        .as_ref()
        .and_then(|s| s.list_style_preferences().ok())
        .unwrap_or_default();
    let out = serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string());
    make_jstring(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeSetStylePreference(
    mut env: JNIEnv,
    _class: JClass,
    category_json: JString,
    style_json: JString,
) -> jboolean {
    let (Some(cat_raw), Some(style_raw)) = (
        read_jstring(&mut env, category_json),
        read_jstring(&mut env, style_json),
    ) else {
        return 0;
    };
    let (Ok(cat), Ok(style)) = (
        serde_json::from_str::<StyleCategory>(&cat_raw),
        serde_json::from_str::<WritingStyle>(&style_raw),
    ) else {
        return 0;
    };
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = rt.store.as_ref() else {
        return 0;
    };
    u8::from(store.set_style_preference(cat, style).is_ok())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeSearchHistory(
    mut env: JNIEnv,
    _class: JClass,
    query: JString,
    limit: jint,
) -> jstring {
    let q = read_jstring(&mut env, query).unwrap_or_default();
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = rt.store.as_ref() else {
        return make_jstring(&mut env, "[]");
    };
    let list = store
        .search_transcriptions(&q, limit.max(1) as usize)
        .unwrap_or_default();
    let out = serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string());
    make_jstring(&mut env, &out)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeDeleteHistoryItem(
    _env: JNIEnv,
    _class: JClass,
    id: jlong,
) -> jboolean {
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = rt.store.as_ref() else {
        return 0;
    };
    u8::from(store.delete_transcription(id).map(|n| n > 0).unwrap_or(false))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeClearHistory(
    _env: JNIEnv,
    _class: JClass,
) -> jint {
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = rt.store.as_ref() else {
        return 0;
    };
    store.clear_transcriptions().unwrap_or(0) as jint
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_fxckflow_rust_FxckFlowNativeBridge_nativeExportHistoryMarkdown(
    mut env: JNIEnv,
    _class: JClass,
    limit: jint,
) -> jstring {
    let rt = runtime().lock().unwrap_or_else(|e| e.into_inner());
    let Some(store) = rt.store.as_ref() else {
        return make_jstring(&mut env, "");
    };
    let md = store
        .export_transcriptions_markdown(limit.max(1) as usize)
        .unwrap_or_default();
    make_jstring(&mut env, &md)
}
