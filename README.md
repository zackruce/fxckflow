<div align="center">

<img src="fxckflow-design/fxckflow_brand_icon.svg" alt="FxckFlow Logo" width="96" height="96" />

# FxckFlow

**System-wide voice dictation, live translation, spoken interpreter, and voice Q&A for Android — powered by Rust, Jetpack Compose, `whisper.cpp`, and your own free Gemini API key.**

[![Rust](https://img.shields.io/badge/Rust-Core%20%2B%20JNI-000000?style=flat-square&logo=rust&logoColor=white)](Cargo.toml)
[![Kotlin](https://img.shields.io/badge/Kotlin-Jetpack%20Compose-7F52FF?style=flat-square&logo=kotlin&logoColor=white)](android-app/)
[![Android](https://img.shields.io/badge/Android-API%2033%2B-3DDC84?style=flat-square&logo=android&logoColor=white)](android-app/app/build.gradle.kts)
[![Offline](https://img.shields.io/badge/Offline-whisper.cpp-FF6F00?style=flat-square)](android-app/app/src/main/cpp/offline/)
[![Gemini API](https://img.shields.io/badge/Gemini%20API-BYO%20Free%20Key-4285F4?style=flat-square&logo=google&logoColor=white)](https://aistudio.google.com/apikey)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue?style=flat-square)](LICENSE)

</div>

---

> [!IMPORTANT]
> **Bring Your Own Free Gemini API Key (Zero Hardcoded Keys)**
> FxckFlow never ships with a bundled or personal API key. Cloud voice modes (**Dictate**, **Translate**, **Interpret**, **Ask**) use **your own free Gemini API key** from Google AI Studio, stored locally on-device with `android:allowBackup="false"`. Need 100% offline dictation with no key at all? Switch to **Local Offline (`whisper.cpp`)** inside the app.

---

## ✨ Voice Modes

| Mode | Wire Name | Engine | Output |
|---|---|---|---|
| **Dictate** | `dictate` | Gemini Live WebSocket (with REST fallback) | Clean punctuation & style-matched text injected at cursor |
| **Translate** | `translate_text` | Gemini Live / REST | Spoken audio translated directly into target-language text |
| **Interpret** | `live_interpreter` | Gemini Live Audio (`BidiGenerateContent`) | Real-time spoken translation played back via `AudioTrack` |
| **Ask** | `ask` | Gemini Live / REST | Hands-free voice Q&A with answer card or inline insertion |
| **Local Offline** | `local_dictation` | On-device `whisper.cpp` (`ggml-base.en-q5_1.bin`) | 100% private offline English dictation, zero API key required |

### Core Capabilities
- **Floating Liquid Glass Bubble** — Drag-and-snap overlay (`FxckFlowService`) that stays out of the way and automatically hides on password and banking fields.
- **Focus-Identity Commit Guard & Safe Undo** — Rust policy engine (`policy.rs`) verifies the target editor hasn't changed before splicing UTF-16 text, with shake-to-undo recovery.
- **Personalization Engine** — Local SQLite dictionary, custom voice snippets, per-app tone/style rules, and dictation history (`storage.rs`, `personalization.rs`).
- **Strict Credential Isolation** — `SessionCredentialHolder` stores your BYO key in private app storage and enforces HTTPS/WSS + strict `generativelanguage.googleapis.com:443` host allow-listing.

---

## 🏗️ Architecture & Voice-to-Text Pipeline

### System Architecture

```mermaid
flowchart TB
    subgraph Android["Android App (Kotlin + Jetpack Compose)"]
        UI["MainActivity<br/>Home / History / Library / Settings<br/>+ Embedded Gemini API Key Guide"]
        STORE["SettingsStore &<br/>SessionCredentialHolder<br/>(MODE_PRIVATE, allowBackup=false)"]
        SVC["FxckFlowService<br/>Floating Bubble • AudioRecord 16 kHz<br/>AudioTrack • Shake-to-Undo"]
        ACC["FxckFlowAccessibilityService<br/>Focus Guard • Password Detection<br/>Multi-Tier Text Injection"]
        JNI_KT["FxckFlowNativeBridge.kt"]
        OFFLINE_KT["WhisperOffline.kt"]
    end

    subgraph Native["Native Libraries (JNI)"]
        RUST_JNI["fxckflow-jni<br/>(libfxckflow_jni.so)"]
        RUST_CORE["fxckflow-core (Rust)<br/>DSP/VAD • State Machine • Policy<br/>Personalization • SQLite • Gemini WS/REST"]
        WHISPER["whisper.cpp C++ Bridge<br/>(libfxckflow_whisper.so)"]
    end

    subgraph Cloud["Cloud (BYO Free Key)"]
        GEMINI["Google Gemini API<br/>generativelanguage.googleapis.com<br/>(Live WebSocket + REST)"]
    end

    UI <--> STORE
    SVC <--> STORE
    SVC <--> ACC
    SVC --> JNI_KT --> RUST_JNI --> RUST_CORE
    SVC --> OFFLINE_KT --> WHISPER
    RUST_CORE <-- "WSS / HTTPS (TLS + Host Allow-List)" --> GEMINI
```

### Voice-to-Text Pipeline

```mermaid
sequenceDiagram
    actor User
    participant Bubble as FxckFlowService (Bubble)
    participant DSP as Rust DSP & State Machine
    participant Engine as Whisper (Local) / Gemini (Cloud)
    participant Policy as Rust Personalization & Policy
    participant Acc as Accessibility Service

    User->>Bubble: Tap / Hold floating bubble & speak
    Bubble->>DSP: Stream 16 kHz mono PCM frames (generation fenced)
    DSP->>DSP: Adaptive noise floor, VAD & head-silence check
    alt Local Offline Mode (no API key required)
        DSP->>Engine: PCM buffer → libfxckflow_whisper.so
        Engine-->>Policy: Raw English transcript
    else Cloud Mode (BYO Free Gemini API Key)
        DSP->>Engine: Stream PCM over Gemini Live WS (or REST fallback)
        Engine-->>Policy: Transcript / Translation / Spoken Audio
    end
    Policy->>Policy: Expand snippets, apply dictionary & per-app style
    Policy->>Acc: Verify focus identity & compute UTF-16 splice
    Acc-->>User: Inject clean text at cursor (shake to undo)
```

---

## 🔑 Getting Your Free Gemini API Key

> [!TIP]
> **Embedded In-App Guide:** You don't have to memorize these steps — FxckFlow includes this exact 4-step walkthrough and a direct **Open Google AI Studio** button right inside the app under **Settings → Gemini API Key** (and on the **Home** screen whenever no key is configured).

1. Open **[Google AI Studio — API Keys](https://aistudio.google.com/apikey)** and sign in with your Google account.
2. Click **Create API key** (choose a new or existing Google Cloud project — free tier requires no credit card).
3. Copy the generated key (starts with `AIza...`).
4. In FxckFlow, open **Settings → Gemini API Key**, paste your key, and tap **Save key**.

For PC CLI testing, copy `.env.example` to `.env` or export the environment variable:

```powershell
# PowerShell
$env:GEMINI_API_KEY = "YOUR_FREE_GEMINI_API_KEY"
```

```bash
# bash / zsh
export GEMINI_API_KEY="YOUR_FREE_GEMINI_API_KEY"
```

---

## 📁 Project Structure

| Path | Description |
|---|---|
| `crates/fxckflow-core/` | Pure Rust core: `audio.rs`, `modes.rs`, `personalization.rs`, `policy.rs`, `state.rs`, `storage.rs`, `streaming.rs`, `transport.rs` (30 unit tests). |
| `crates/fxckflow-jni/` | Rust `cdylib` (`libfxckflow_jni.so`) JNI bindings for Android. |
| `crates/fxckflow-cli/` | Desktop CLI for streaming, recorded transcription, translation, and policy verification. |
| `android-app/app/src/main/java/com/fxckflow/` | Kotlin app: `app/SettingsStore.kt`, `ui/MainActivity.kt`, `ui/GlassOptics.kt`, `service/FxckFlowService.kt`, `service/FxckFlowAccessibilityService.kt`, `local/WhisperOffline.kt`, `rust/FxckFlowNativeBridge.kt`. |
| `android-app/app/src/main/cpp/offline/` | CMake + C++ JNI bridge for on-device `whisper.cpp` (16 KiB ARM64 page alignment). |
| `fxckflow-design/` | Clean vector SVG brand and action icons. |
| `test-pc.ps1` | Runs `cargo test --workspace` + `fxckflow-cli` streaming & policy smoke tests. |
| `build-android.ps1` | Cross-compiles `libfxckflow_jni.so` (`arm64-v8a`, `armeabi-v7a`, `x86_64`) and builds the Debug APK. |
| `build-offline.ps1` | Clones pinned `whisper.cpp` and builds `libfxckflow_whisper.so` for `arm64-v8a` and `x86_64`. |
| `start-emulator.ps1` / `deploy-emulator.ps1` | Launches Android API 35 AVD and installs/starts FxckFlow. |
| `AGENTS.md` | Dedicated operational guide for AI coding agents. |

---

## 🚀 Human Setup & Development Guide

### Prerequisites

| Tool | Required Version / Target | Notes |
|---|---|---|
| **Rust** (`rustup` + `cargo`) | Stable toolchain | Add Android targets: `rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android` |
| **JDK** | JDK 17+ (e.g. Eclipse Adoptium Temurin 17) | Set `JAVA_HOME` if not installed in the default location |
| **Android SDK & NDK** | Compile/Target API 35, Min API 33, NDK `27.2.12479018` | Expected under `.tools/android-sdk` by the PowerShell scripts (or open `android-app/` directly in Android Studio) |
| **Gradle** | 8.10.2 | Expected under `.tools/gradle/gradle-8.10.2` by `build-android.ps1` |
| **`cargo-ndk`** | Latest (`cargo install cargo-ndk`) | Expected under `.tools/bin/cargo-ndk.exe` by `build-android.ps1` |
| **CMake & Ninja** *(optional)* | CMake 3.22.1 + Ninja | Only needed for `build-offline.ps1` (`whisper.cpp`) |

### 1. Run Rust Tests & PC Smoke Checks

```powershell
# Windows (PowerShell)
powershell -NoProfile -ExecutionPolicy Bypass -File .\test-pc.ps1
```

```bash
# macOS / Linux (or manual on Windows)
cargo test --workspace
cargo run -p fxckflow-cli -- test-streaming
cargo run -p fxckflow-cli -- test-policy
```

### 2. Optional: Test Live Gemini Cloud Modes from the CLI

```bash
# Recorded transcription of a 16 kHz WAV file
cargo run -p fxckflow-cli -- test-recorded path/to/sample.wav

# Text translation
cargo run -p fxckflow-cli -- test-translate "Hello from FxckFlow" --target-lang Spanish
```
*(Automatically reads `GEMINI_API_KEY` from the environment, or pass `--gemini-key <KEY>`.)*

### 3. Build the Android APK

```powershell
# Optional: compile on-device whisper.cpp native libraries first
powershell -NoProfile -ExecutionPolicy Bypass -File .\build-offline.ps1

# Compile Rust JNI (.so) for arm64-v8a, armeabi-v7a, x86_64 + assemble Debug APK
powershell -NoProfile -ExecutionPolicy Bypass -File .\build-android.ps1
```

Output APK: `android-app/app/build/outputs/apk/debug/app-debug.apk`

### 4. Deploy & Enable Permissions on Emulator or Device

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\start-emulator.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File .\deploy-emulator.ps1
```

On first launch inside FxckFlow:
1. Grant **Microphone**, **Display over other apps (Overlay)**, and **Accessibility Service** permissions.
2. Open **Settings → Gemini API Key** to paste your free Google AI Studio key (or open **Settings → Local Offline** to download the verified `ggml-base.en-q5_1.bin` model).
3. Tap the floating FxckFlow bubble in any Android text field to start dictating.

---

## 🤖 AI Agent Setup & Workflow

> [!NOTE]
> Read **[`AGENTS.md`](AGENTS.md)** before making changes. It documents the exact repository map, JNI signature contracts, mode wire names, generation-fencing invariants, and security guardrails.

Quick AI agent loop:
1. **Verify Rust core first:** `powershell -NoProfile -ExecutionPolicy Bypass -File .\test-pc.ps1` (baseline: 30/30 tests pass, 0 warnings).
2. **Preserve JNI & mode contracts:** Keep `crates/fxckflow-jni/src/lib.rs` in lockstep with `android-app/app/src/main/java/com/fxckflow/rust/FxckFlowNativeBridge.kt`.
3. **Verify Android build:** `powershell -NoProfile -ExecutionPolicy Bypass -File .\build-android.ps1`.
4. **Security invariants:** Never commit `.env` or API keys, keep `android:allowBackup="false"`, and never relax `SessionCredentialHolder`'s TLS + `generativelanguage.googleapis.com:443` host allow-list.

---

## 📄 License

Released under the [MIT License](LICENSE). Third-party `whisper.cpp` license notices are included under `android-app/app/src/main/assets/licenses/whisper.cpp.txt`.
