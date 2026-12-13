# AGENTS.md — AI Agent Guide for FxckFlow

This file gives AI coding agents the exact map, commands, contracts, and guardrails needed to navigate, build, test, and extend **FxckFlow** safely.

---

## 1. Repository Map

| Path | Role |
|---|---|
| `Cargo.toml` | Rust workspace root (`fxckflow-core`, `fxckflow-jni`, `fxckflow-cli`). |
| `crates/fxckflow-core/src/modes.rs` | Typed `FxckFlowMode` enum (`Dictate`, `TranslateText`, `LiveInterpreter`, `Ask`, `LocalDictation`) & feature flags. |
| `crates/fxckflow-core/src/streaming.rs` | Official Gemini Live (`BidiGenerateContent`) WebSocket client, Deepgram V1 parser, and `LocalMockAsrServer`. |
| `crates/fxckflow-core/src/transport.rs` | Recorded REST transcription, text translation, and style rewrite prompts. |
| `crates/fxckflow-core/src/audio.rs` | 16 kHz mono PCM WAV encoding, adaptive noise-floor voice meter, head-silence tracker, audio batcher. |
| `crates/fxckflow-core/src/state.rs` | Generation-fenced dictation lifecycle state machine + timeouts. |
| `crates/fxckflow-core/src/policy.rs` | Bubble visibility (banking/password hiding), focus-identity commit guard, safe undo, insertion tiers, UTF-16 splice. |
| `crates/fxckflow-core/src/storage.rs` | SQLite persistence for dictionary, snippets, per-app styles, and dictation history. |
| `crates/fxckflow-core/src/personalization.rs` | App/host categorization, snippet expansion, word-boundary dictionary replacement. |
| `crates/fxckflow-jni/src/lib.rs` | JNI `cdylib` (`libfxckflow_jni.so`) exposing `fxckflow-core` to Kotlin (`com.fxckflow.rust.FxckFlowNativeBridge`). |
| `crates/fxckflow-cli/src/main.rs` | PC test runner (`test-streaming`, `stream-wav`, `test-recorded`, `test-translate`, `test-policy`). Reads `--gemini-key` or `GEMINI_API_KEY`. |
| `android-app/app/src/main/java/com/fxckflow/rust/FxckFlowNativeBridge.kt` | Kotlin `external` JNI declarations binding `libfxckflow_jni.so`. |
| `android-app/app/src/main/java/com/fxckflow/app/SettingsStore.kt` | `SessionCredentialHolder` (BYO Gemini API key in `MODE_PRIVATE` SharedPreferences), `FxckFlowSettings`, `SettingsStore`. |
| `android-app/app/src/main/java/com/fxckflow/app/ui/MainActivity.kt` | Jetpack Compose Liquid Glass UI: Home (`HomeDeck`), History, Library, Settings (`SettingsIndex`), `GeminiApiKeyScreen` (tab 13), `OfflineSettings` (tab 8), `VoiceModeSettings` (tab 12). |
| `android-app/app/src/main/java/com/fxckflow/app/service/FxckFlowService.kt` | Foreground service owning the floating bubble overlay, `AudioRecord` 16 kHz capture, `AudioTrack` playback, shake-to-undo, and streaming/offline dispatch. |
| `android-app/app/src/main/java/com/fxckflow/app/service/FxckFlowAccessibilityService.kt` | Focus observation, sensitive/password field detection, multi-tier text injection, and undo. |
| `android-app/app/src/main/java/com/fxckflow/app/local/WhisperOffline.kt` | Pinned SHA-256 `ggml-base.en-q5_1.bin` model downloader, atomic install, signal-floor guard, and `libfxckflow_whisper.so` JNI wrapper. |
| `android-app/app/src/main/cpp/offline/` | `bridge.cpp` + `CMakeLists.txt` for compiling `whisper.cpp` with 16 KiB ARM64 page alignment. |
| `android-app/app/build.gradle.kts` | `com.fxckflow.app`, `minSdk = 33`, `compileSdk = 35`, `targetSdk = 35`, `ndkVersion = "27.2.12479018"`. |

---

## 2. Canonical Build & Verification Commands

Always run verification from the repository root.

### Rust Unit Tests & CLI Smoke Checks (Fastest Loop)
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\test-pc.ps1
```
Or directly (Windows / macOS / Linux):
```bash
cargo test --workspace
cargo run -p fxckflow-cli -- test-streaming
cargo run -p fxckflow-cli -- test-policy
```
Expected baseline: **30/30 tests pass** in `fxckflow-core`, zero compiler warnings, `test-streaming` and `test-policy` exit 0.

### Full Android Build (Rust JNI + Debug APK)
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\build-android.ps1
```
- Respects `$env:JAVA_HOME` (falls back to Eclipse Adoptium under `$env:ProgramFiles`).
- Uses `.tools/android-sdk/ndk/27.2.12479018`, `.tools/gradle/gradle-8.10.2/bin/gradle.bat`, and `.tools/bin/cargo-ndk.exe`.
- Builds `libfxckflow_jni.so` for `arm64-v8a`, `armeabi-v7a`, `x86_64` into `android-app/app/src/main/jniLibs/` (gitignored) and produces `android-app/app/build/outputs/apk/debug/app-debug.apk`.

### Offline `whisper.cpp` Native Build (Optional)
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\build-offline.ps1
```
Builds `libfxckflow_whisper.so` from `.tools/whisper.cpp` (pinned commit) into `android-app/app/src/main/jniLibs/`.

### Emulator Launch & Deploy
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\start-emulator.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File .\deploy-emulator.ps1
```

---

## 3. Architecture & Contracts to Preserve

1. **JNI Signature Parity**: Any function added or changed in `crates/fxckflow-jni/src/lib.rs` must match `android-app/app/src/main/java/com/fxckflow/rust/FxckFlowNativeBridge.kt` exactly (method name, package prefix `Java_com_fxckflow_rust_FxckFlowNativeBridge_*`, parameter types).
2. **Mode Wire Names**: Mode strings are shared across Rust (`modes.rs`), `SettingsStore.kt`, and `FxckFlowService.kt`:
   - `"dictate"`, `"translate_text"`, `"live_interpreter"`, `"ask"`, `"local_dictation"`
   - Model selection lives in `FxckFlowSettings.effectiveLiveModel()` and `streaming.rs`.
3. **BYO Credential Flow**:
   - User keys are stored in `SessionCredentialHolder` (`fxckflow_credentials` / `byo_gemini_api_key`).
   - `SessionCredentialHolder.keyFor(endpoint)` enforces TLS (`https`/`wss`) and strict host allow-listing (`generativelanguage.googleapis.com`, port 443, no userinfo). Never relax this check.
   - `MainActivity.kt` tab `13` (`GeminiApiKeyScreen`) owns the BYO key UI and embedded Google AI Studio instructions; `keyEpoch` triggers recomposition of Home/Settings status when the key is saved or removed.
4. **Generation Fencing**: Audio callbacks and streaming events carry a monotonically increasing `generation` ID (`state.rs`). Always ignore stale-generation callbacks in `FxckFlowService.kt` so rapid cancel/restart cycles cannot corrupt text insertion.

---

## 4. How to Extend FxckFlow

- **Adding a new voice mode**:
  1. Add variant + serde wire name in `crates/fxckflow-core/src/modes.rs` and unit test it.
  2. Handle protocol setup/parsing in `crates/fxckflow-core/src/streaming.rs` (and `transport.rs` if recorded fallback applies).
  3. Add toggle/model routing in `SettingsStore.kt` (`FxckFlowSettings`, `SettingsStore.load/save`, `withFixedCloudRoutes`, `effectiveLiveModel`).
  4. Wire bubble mode selector & finalization behavior in `FxckFlowService.kt` and toggle in `MainActivity.kt` (`VoiceModeSettings`).
  5. Run `test-pc.ps1` and `build-android.ps1`.
- **Adding a new Settings screen**:
  1. Assign a new tab integer in `MainActivity.kt`, add the branch in `when (tab)`, update `backTo` if it shouldn't return to tab `3` (Settings), and add a `SettingsLink` entry in `SettingsIndex`.
  2. Verify with `build-android.ps1`.

---

## 5. Security, Privacy & Git Hygiene Guardrails

- **Never commit secrets or keys**: Do not commit `.env`, `fxckflow_private_gemini_key.txt`, or any hardcoded `AIza...` / API tokens.
- **Keep `android:allowBackup="false"`** in `AndroidManifest.xml` so BYO keys and local SQLite dictation history are never uploaded to cloud backups.
- **Never commit third-party APKs or generated binaries**: `.gitignore` excludes `target/`, `.tools/`, `*.apk`, `*.apks`, `extracted_apks/`, `re_evidence/`, `android-app/app/src/main/jniLibs/`, and Gradle build outputs.
- **Never auto-install on an unapproved physical device**: Only target the emulator unless the user explicitly approves a physical device serial.
