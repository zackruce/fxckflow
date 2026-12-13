//! PC local test runner & streaming ASR workbench for FxckFlow.
//! Tests Gemini Live (`BidiGenerateContent`), Gemini 3.5 Transcribe recorded,
//! Gemini translation, audio metering, personalization, focus-identity commit
//! guards, and SQLite history locally.

use std::env;
use std::fs;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fxckflow_core::audio::AudioConfig;
use fxckflow_core::modes::{CloudProviderKind, FxckFlowMode};
use fxckflow_core::personalization::{DictionaryEntry, SnippetRule, StyleCategory, WritingStyle};
use fxckflow_core::policy::{
    FocusIdentity, FocusSnapshot, can_safely_undo, compose_node_text_edit,
    decide_bubble_visibility, evaluate_commit_guard, plan_insertion_tiers,
};
use fxckflow_core::storage::FlowStore;
use fxckflow_core::streaming::{
    LocalMockAsrServer, StreamEvent, StreamingAsrConfig, StreamingAuthScheme, StreamingProtocol,
    StreamingSession,
};
use fxckflow_core::transport::{AsrConfig, transcribe_gemini_recorded, translate_text_gemini};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("test-streaming");

    match cmd {
        "test-streaming" => run_streaming_demo(&args[1..]),
        "test-policy" => run_policy_demo(),
        "stream-wav" => run_stream_wav(&args[1..]),
        "test-recorded" => run_recorded_wav(&args[1..]),
        "test-translate" => run_translate_wav(&args[1..]),
        "help" | "--help" | "-h" => print_help(),
        other => {
            eprintln!("Unknown command: {other}");
            print_help();
            std::process::exit(2);
        }
    }
}

fn print_help() {
    println!(
        "FxckFlow PC Test Runner\n\nCommands:\n  test-streaming [--gemini-key <key>] [--ws <url>]   Stream synthetic 16kHz PCM via Gemini Live (or local mock)\n  stream-wav <file.wav> [--gemini-key <key>]         Stream 16kHz PCM WAV over Gemini Live\n  test-recorded <file.wav> --gemini-key <key>        Transcribe WAV via Gemini 3.5 Transcribe recorded API\n  test-translate <file.wav> --to <lang> --gemini-key <key>  Transcribe + translate without overwriting source\n  test-policy                                        Verify bubble visibility, commit guard, safe undo, UTF-16 splice"
    );
}

fn read_wav_pcm(wav_path: &str) -> Vec<u8> {
    let bytes = fs::read(wav_path).expect("failed to read wav file");
    if bytes.len() > 44 && &bytes[0..4] == b"RIFF" {
        bytes[44..].to_vec()
    } else {
        bytes
    }
}

fn run_recorded_wav(args: &[String]) {
    let Some(wav_path) = args.first() else {
        eprintln!("Usage: fxckflow-cli test-recorded <file.wav> --gemini-key <key>");
        std::process::exit(2);
    };
    let key = flag_val(args, "--gemini-key").or_else(|| env::var("GEMINI_API_KEY").ok().filter(|v| !v.trim().is_empty())).unwrap_or_default();
    let pcm = read_wav_pcm(wav_path);
    let cfg = AsrConfig {
        provider: CloudProviderKind::GeminiRecorded,
        api_key: key,
        model: "gemini-3.5-transcribe".to_string(),
        ..Default::default()
    };
    let t0 = SystemTime::now();
    let transcript = transcribe_gemini_recorded(&cfg, &pcm, AudioConfig::default())
        .expect("recorded gemini transcription failed");
    let ms = t0.elapsed().unwrap_or_default().as_millis();
    println!("[recorded {ms}ms] {transcript}");
}

fn run_translate_wav(args: &[String]) {
    let Some(wav_path) = args.first() else {
        eprintln!("Usage: fxckflow-cli test-translate <file.wav> --to <lang> --gemini-key <key>");
        std::process::exit(2);
    };
    let key = flag_val(args, "--gemini-key").or_else(|| env::var("GEMINI_API_KEY").ok().filter(|v| !v.trim().is_empty())).unwrap_or_default();
    let target = flag_val(args, "--to").unwrap_or_else(|| "Hindi".to_string());
    let pcm = read_wav_pcm(wav_path);

    let live_cfg = StreamingAsrConfig {
        ws_url: fxckflow_core::streaming::DEFAULT_GEMINI_LIVE_ENDPOINT.to_string(),
        api_key: key.clone(),
        auth_scheme: StreamingAuthScheme::GoogleApiKeyHeader,
        protocol: StreamingProtocol::GeminiLive,
        ..Default::default()
    };
    let handle = StreamingSession::start(live_cfg, |_| {}).expect("start live session");
    for chunk in pcm.chunks(1280) {
        handle.push_pcm(chunk.to_vec()).unwrap();
        thread::sleep(Duration::from_millis(20));
    }
    let original = handle.finish().expect("gemini live transcription failed");
    let trans_model = flag_val(args, "--model").unwrap_or_else(|| "gemini-3.5-flash".to_string());
    let translated = translate_text_gemini(&key, &trans_model, &original, &target)
        .expect("gemini translation failed");
    println!("[original]   {original}");
    println!("[translated] ({target}) {translated}");
}

fn run_streaming_demo(args: &[String]) {
    let ws_override = flag_val(args, "--ws");
    let gemini_key = flag_val(args, "--gemini-key").or_else(|| env::var("GEMINI_API_KEY").ok().filter(|v| !v.trim().is_empty())).unwrap_or_default();

    let use_real_gemini = !gemini_key.is_empty() && ws_override.is_none();
    let mock_server = if ws_override.is_none() && !use_real_gemini {
        Some(
            LocalMockAsrServer::start(Some(
                "Hey team fuck flow streaming ASR works fast in rust.".to_string(),
            ))
            .expect("failed to start local mock WS server"),
        )
    } else {
        None
    };

    let (ws_url, auth_scheme, api_key) = if use_real_gemini {
        (
            fxckflow_core::streaming::DEFAULT_GEMINI_LIVE_ENDPOINT.to_string(),
            StreamingAuthScheme::GoogleApiKeyHeader,
            gemini_key,
        )
    } else if let Some(url) = ws_override {
        (url, StreamingAuthScheme::None, String::new())
    } else {
        (
            mock_server.as_ref().unwrap().ws_url(),
            StreamingAuthScheme::None,
            String::new(),
        )
    };

    println!("[FxckFlow PC] Connecting Gemini Live WebSocket: {ws_url}");
    let store = FlowStore::open_in_memory().expect("sqlite in-memory");
    store
        .upsert_dictionary_word(
            &DictionaryEntry {
                trigger: "fuck flow".into(),
                replacement: "FxckFlow".into(),
                case_sensitive: false,
            },
            now_ms(),
        )
        .unwrap();
    store
        .upsert_snippet(
            &SnippetRule {
                trigger: "my link".into(),
                expansion: "https://fxckflow.local".into(),
            },
            now_ms(),
        )
        .unwrap();
    store
        .set_style_preference(StyleCategory::Personal, WritingStyle::Casual)
        .unwrap();

    let cfg = StreamingAsrConfig {
        ws_url,
        api_key,
        auth_scheme,
        protocol: StreamingProtocol::GeminiLive,
        mode: FxckFlowMode::Dictate,
        model: "models/gemini-3.5-transcribe-live".to_string(),
        target_language: None,
        generation: 1,
        batch_window_ms: 80,
        immediate_flushes: 2,
        sample_rate_hz: 16_000,
    };

    let handle = StreamingSession::start(cfg, |ev| match ev {
        StreamEvent::Ready { generation } => println!("[event] ready (gen={generation})"),
        StreamEvent::AudioLevel {
            level,
            head_silence_resolved,
            head_silence_ms,
            ..
        } => {
            let bars = (level * 12.0).round() as usize;
            println!(
                "[meter] [{:<12}] {:.2} (speech={}, head_silence={}ms)",
                "#".repeat(bars),
                level,
                head_silence_resolved,
                head_silence_ms
            );
        }
        StreamEvent::Partial { text, .. } => println!("[partial] \"{text}\""),
        StreamEvent::Final { text, .. } => println!("[final] \"{text}\""),
        StreamEvent::Completed {
            raw_text,
            duration_ms,
            time_to_first_partial_ms,
            ..
        } => {
            println!(
                "[completed] {duration_ms}ms first_partial={time_to_first_partial_ms:?}ms raw=\"{raw_text}\""
            );
        }
        StreamEvent::RecoverableError {
            error_family,
            message,
            ..
        } => eprintln!("[recoverable:{error_family}] {message}"),
        StreamEvent::Closed { reason, .. } => println!("[closed] {reason}"),
        StreamEvent::OutputAudio { .. } => println!("[output-audio] 24kHz PCM chunk"),
    })
    .expect("start streaming session");

    let silence_frame = vec![0_u8; 1280];
    let mut speech_frame = Vec::with_capacity(1280);
    for i in 0..640 {
        let sample = (((i as f32) * 0.2).sin() * 9000.0) as i16;
        speech_frame.extend_from_slice(&sample.to_le_bytes());
    }

    for _ in 0..2 {
        handle.push_pcm(silence_frame.clone()).unwrap();
        thread::sleep(Duration::from_millis(40));
    }
    for _ in 0..6 {
        handle.push_pcm(speech_frame.clone()).unwrap();
        thread::sleep(Duration::from_millis(40));
    }

    let raw_text = handle.finish().expect("finish streaming");
    let rec = store
        .process_and_record(
            &raw_text,
            Some("com.whatsapp"),
            None,
            320,
            "gemini-live",
            now_ms(),
        )
        .unwrap();

    println!(
        "\n[FxckFlow Final Result]\n  category : {:?}\n  raw      : {}\n  final    : {}\n  words    : {}",
        rec.style_category, rec.raw_text, rec.final_text, rec.word_count
    );

    if let Some(srv) = mock_server {
        srv.stop();
    }
}

fn run_stream_wav(args: &[String]) {
    let Some(wav_path) = args.first() else {
        eprintln!("Usage: fxckflow-cli stream-wav <file.wav> [--gemini-key <key>]");
        std::process::exit(2);
    };
    let pcm = read_wav_pcm(wav_path);

    let gemini_key = flag_val(args, "--gemini-key").or_else(|| env::var("GEMINI_API_KEY").ok().filter(|v| !v.trim().is_empty())).unwrap_or_default();
    let mock = if gemini_key.is_empty() {
        Some(LocalMockAsrServer::start(None).unwrap())
    } else {
        None
    };

    let cfg = StreamingAsrConfig {
        ws_url: mock
            .as_ref()
            .map(LocalMockAsrServer::ws_url)
            .unwrap_or_else(|| fxckflow_core::streaming::DEFAULT_GEMINI_LIVE_ENDPOINT.to_string()),
        api_key: gemini_key.clone(),
        auth_scheme: if gemini_key.is_empty() {
            StreamingAuthScheme::None
        } else {
            StreamingAuthScheme::GoogleApiKeyHeader
        },
        protocol: StreamingProtocol::GeminiLive,
        ..Default::default()
    };

    let handle = StreamingSession::start(cfg, |ev| {
        if let StreamEvent::Partial { text, .. } = ev {
            println!("[partial] {text}");
        }
    })
    .unwrap();

    for chunk in pcm.chunks(1280) {
        handle.push_pcm(chunk.to_vec()).unwrap();
        thread::sleep(Duration::from_millis(20));
    }
    let final_text = handle.finish().unwrap();
    println!("[final] {final_text}");
    if let Some(m) = mock {
        m.stop();
    }
}

fn run_policy_demo() {
    let snap = FocusSnapshot {
        package_name: Some("com.whatsapp".into()),
        window_id: Some(12),
        editor_class: Some("android.widget.EditText".into()),
        input_type: 1,
        has_editable_focus: true,
        has_accessibility_input_connection: true,
        is_input_connection_alive: true,
        has_editable_node: true,
        ..Default::default()
    };
    let start_id = FocusIdentity::from_snapshot(&snap);
    let moved = FocusSnapshot {
        package_name: Some("com.google.android.gm".into()),
        ..snap.clone()
    };
    println!("visibility  : {}", serde_json::to_string(&decide_bubble_visibility(&snap, false)).unwrap());
    println!("commit-same : {}", serde_json::to_string(&evaluate_commit_guard(&start_id, &snap)).unwrap());
    println!("commit-moved: {}", serde_json::to_string(&evaluate_commit_guard(&start_id, &moved)).unwrap());
    println!("safe-undo   : {}", can_safely_undo("Hey FxckFlow", "FxckFlow"));
    println!("tiers       : {}", serde_json::to_string(&plan_insertion_tiers(&snap)).unwrap());
    println!(
        "splice      : {}",
        serde_json::to_string(&compose_node_text_edit("Hello world", Some(5), Some(5), "FxckFlow")).unwrap()
    );
}

fn flag_val(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == name)
        .map(|w| w[1].clone())
}
