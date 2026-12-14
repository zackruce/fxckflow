<div align="center">

<img src="docs/banner.svg" alt="FxckFlow — Free, Open-Source Wispr Flow Alternative for Android" width="100%" />

<br />

[![Download APK (GitHub Releases)](https://img.shields.io/badge/Download-Android%20APK%20(v1.1.0)-3DDC84?style=for-the-badge&logo=android&logoColor=white)](https://github.com/zackruce/fxckflow/releases/latest)
[![Free & Open Source](https://img.shields.io/badge/Price-%240%2Fmo%20%C2%B7%20No%20Subscription-10B981?style=for-the-badge)](https://github.com/zackruce/fxckflow)
[![BYO Free Gemini Key](https://img.shields.io/badge/Gemini%20API-BYO%20Free%20Key-4285F4?style=for-the-badge&logo=google&logoColor=white)](https://aistudio.google.com/apikey)
[![Offline whisper.cpp](https://img.shields.io/badge/Offline-whisper.cpp-FF6F00?style=for-the-badge)](android-app/app/src/main/cpp/offline/)

[![Rust](https://img.shields.io/badge/Rust-Core%20%2B%20JNI-000000?style=flat-square&logo=rust&logoColor=white)](Cargo.toml)
[![Kotlin](https://img.shields.io/badge/Kotlin-Jetpack%20Compose-7F52FF?style=flat-square&logo=kotlin&logoColor=white)](android-app/)
[![Android](https://img.shields.io/badge/Android-API%2033%2B-3DDC84?style=flat-square&logo=android&logoColor=white)](android-app/app/build.gradle.kts)
[![Tests](https://img.shields.io/badge/Tests-39%20Rust%20%2B%2015%20Android-22C55E?style=flat-square)](crates/fxckflow-core/)
[![AI Ready](https://img.shields.io/badge/AI%20Ready-AGENTS.md%20%7C%20llms.txt-a855f7?style=flat-square)](AGENTS.md)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue?style=flat-square)](LICENSE)

<h3>
  Tired of paying monthly subscriptions just to dictate text with your voice?<br />
  <strong>FxckFlow</strong> is a free, open-source <strong>Wispr Flow alternative for Android</strong> —<br />
  bring your own <strong>free Google AI Studio Gemini API key</strong> or run <strong>100% offline with <code>whisper.cpp</code></strong>.
</h3>

[Download APK](#download--releases) · [Why FxckFlow?](#-why-fxckflow-vs-paid-voice-to-text-subscriptions) · [Voice Modes](#-voice-modes) · [Architecture](#-architecture--voice-to-text-pipeline) · [Free Gemini Key](#-get-your-free-gemini-api-key-2-minutes) · [Build & Install](#-human-setup--development-guide) · [AI Agents](#-ai-agent-setup--workflow) · [FAQ](#-faq)

</div>

---

> [!IMPORTANT]
> **Zero Subscriptions. Zero Paywalls. Zero Hardcoded Keys.**
> FxckFlow never charges a monthly fee and never ships with a personal or bundled API key. Cloud voice modes (**Dictate**, **Translate**, **Interpret**, **Ask**) connect directly from your phone to Google's Gemini API using **your own free API key** from Google AI Studio (`android:allowBackup="false"`). Want 100% offline dictation with **no API key and no internet at all**? Switch to **Local Offline (`whisper.cpp`)** inside the app.

---

## Download & Releases

> **[⬇️ Download FxckFlow Android APK (GitHub Releases)](https://github.com/zackruce/fxckflow/releases/latest)**  
> Pre-built `arm64-v8a` APK (`FxckFlow-v1.1.0-arm64.apk`, ~10.3 MB) for Android 13+ (API 33+) with both the Rust JNI core (`libfxckflow_jni.so`) and on-device `whisper.cpp` offline engine (`libfxckflow_whisper.so`) bundled.

Choose whichever setup style you prefer:

- **Option 1 — Install Manually (Fastest):** Download `FxckFlow-v1.1.0-arm64.apk` from **[GitHub Releases](https://github.com/zackruce/fxckflow/releases/latest)**, install it on your Android device, grant **Microphone**, **Overlay**, and **Accessibility** permissions, and paste your free Google AI Studio Gemini API key (or switch to **Local Offline `whisper.cpp`** inside Settings).
- **Option 2 — Let Your Local AI Clone & Build It For You:** Give `https://github.com/zackruce/fxckflow` to your local AI coding assistant (Claude Code, Codex, Cursor, Windsurf, Aider, etc.) and ask:
  > *"Clone https://github.com/zackruce/fxckflow, read AGENTS.md, run the tests, and build & install the FxckFlow Android APK for me."*

---

## 💸 Why FxckFlow? (vs. Paid Voice-to-Text Subscriptions)

Most modern AI dictation apps (like Wispr Flow and similar subscription keyboards) lock system-wide voice typing, style rewrites, and personal dictionaries behind **$12–$15/month paywalls** and route your audio through proprietary middleman servers.

**FxckFlow** gives you the same fast, system-wide floating-bubble workflow on Android — **for $0/month, completely open source**:

<div align="center">

<img src="docs/charts/cost.svg" alt="FxckFlow zero dollars over three years versus 432 to 540 dollars for paid dictation apps" width="100%" />

</div>

<details open>
<summary><strong>📊 Full Feature & Privacy Comparison</strong></summary>

<br />

| Feature | **FxckFlow (Open Source)** | Paid Subscription Dictation Apps |
|---|---|---|
| **Monthly Price** | **$0 / month forever** (MIT License) | $12 – $15 / month recurring |
| **Cloud AI Engine** | **Your own free Gemini API key** (direct to Google AI Studio) | Vendor-hosted subscription proxy |
| **100% Offline Mode** | **Built-in `whisper.cpp`** (`ggml-base.en-q5_1.bin`, SHA-256 verified) | Usually unavailable or paywalled |
| **Works in Any Android App** | **Yes** — Floating Liquid Glass bubble + Accessibility Service injection | Varies / custom keyboard lock-in |
| **Core Engine** | **Rust** (`fxckflow-core` via JNI) — adaptive VAD, focus guard, UTF-16 splice | Closed-source proprietary |
| **Personalization** | Local SQLite dictionary, voice snippets & per-app style rules | Cloud-synced account required |
| **Privacy & Backups** | `allowBackup="false"`, auto-hides on password & banking fields | Account + telemetry required |
| **Auditable & Hackable** | **100% open source** (`README.md`, `AGENTS.md`, `llms.txt`) | Closed source |

</details>

---

## ✨ Voice Modes

<div align="center">

<img src="docs/charts/voice-modes.svg" alt="Five voice modes: Dictate, Translate, Interpret, Ask, Local Offline" width="100%" />

</div>

<details>
<summary><strong>🎛️ Mode Wire Contracts & Engine Highlights</strong></summary>

<br />

| Mode | Wire Name | Engine | What It Does |
|---|---|---|---|
| **Dictate** | `dictate` | Gemini Live WebSocket (+ REST fallback) | Clean punctuation, grammar & style-matched text injected straight at your cursor |
| **Translate** | `translate_text` | Gemini Live / REST | Speak naturally in one language and inject translated text into any app |
| **Interpret** | `live_interpreter` | Gemini Live Audio (`BidiGenerateContent`) | Real-time spoken translation played back via Android `AudioTrack` |
| **Ask** | `ask` | Gemini Live / REST | Hands-free voice Q&A with an instant answer card or inline text insertion |
| **Local Offline** | `local_dictation` | On-device `whisper.cpp` | 100% private offline English dictation — **no API key, no internet required** |

### Highlights Built Into the Rust + Android Engine
- **Floating Liquid Glass Bubble** — Drag-and-snap overlay (`FxckFlowService`) that stays out of your way and automatically hides on password fields and banking apps.
- **Focus-Identity Commit Guard & Safe Undo** — Rust policy engine (`policy.rs`) verifies the target text field hasn't changed mid-dictation before splicing UTF-16 text, with **shake-to-undo** recovery.
- **Spoken Voice Commands & Smart Cleanup** — Say `new line`, `new paragraph`, `bullet point`, `question mark`, `exclamation mark`, `scratch that`, or `delete last word`; automatic filler (`um`/`uh`) cleanup and smart sentence capitalization (bypassed in `Raw` style).
- **Searchable History & Markdown Export** — Live search, `Cloud` / `On device` filters, per-item delete, two-tap clear, one-tap Markdown export, and WPM usage tracking.
- **Local SQLite Personalization** — Custom vocabulary/dictionary replacements (word-boundary aware), voice snippets, per-app tone/style rules, and full local dictation history (`storage.rs`, `personalization.rs`).
- **Strict Credential Isolation** — `SessionCredentialHolder` stores your BYO Gemini key in `MODE_PRIVATE` storage and enforces TLS (`https`/`wss`) + strict `generativelanguage.googleapis.com:443` host allow-listing.

</details>

---

## 🏗️ Architecture & Voice-to-Text Pipeline

<div align="center">

<img src="docs/charts/waveform.svg" alt="Voice waveform becomes clean text injected at your cursor in any Android app" width="100%" />

</div>

<details>
<summary><strong>🗺️ Expand Full Mermaid System Architecture & Sequence Diagram</strong></summary>

<br />

### System Architecture

```mermaid
flowchart TB
    subgraph Android["Android App (Kotlin + Jetpack Compose)"]
        UI["MainActivity<br/>Home / History / Library / Settings<br/>+ Embedded Free Gemini Key Guide"]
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

    subgraph Cloud["Cloud (Your Own Free Key)"]
        GEMINI["Google Gemini API<br/>generativelanguage.googleapis.com<br/>(Live WebSocket + REST)"]
    end

    UI <--> STORE
    SVC <--> STORE
    SVC <--> ACC
    SVC --> JNI_KT --> RUST_JNI --> RUST_CORE
    SVC --> OFFLINE_KT --> WHISPER
    RUST_CORE <-- "WSS / HTTPS (TLS + Host Allow-List)" --> GEMINI
```

### Voice-to-Text Sequence

```mermaid
sequenceDiagram
    actor User
    participant Bubble as FxckFlowService (Bubble)
    participant DSP as Rust DSP & State Machine
    participant Engine as Whisper (Offline) / Gemini (Free BYO Key)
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

</details>

---

## 🔑 Get Your Free Gemini API Key (2 Minutes)

> [!TIP]
> **Built Right Into the App:** You don't have to memorize these steps — FxckFlow embeds this exact 4-step walkthrough and a one-tap **Open Google AI Studio** button directly inside **Settings → Gemini API Key** (and on the **Home** screen whenever no key is configured).

1. Open **[Google AI Studio — API Keys](https://aistudio.google.com/apikey)** and sign in with your Google account.
2. Click **Create API key** (choose a new or existing Google Cloud project — Google AI Studio's free tier requires **no credit card**).
3. Copy the generated key (starts with `AIza...`).
4. In FxckFlow, open **Settings → Gemini API Key**, paste your key, and tap **Save key**.

For PC CLI testing, copy `.env.example` to `.env` or export `GEMINI_API_KEY`:

```powershell
# PowerShell
$env:GEMINI_API_KEY = "YOUR_FREE_GEMINI_API_KEY"
```

```bash
# bash / zsh
export GEMINI_API_KEY="YOUR_FREE_GEMINI_API_KEY"
```

---

## 🚀 Human Setup & Development Guide

<div align="center">

<img src="docs/terminal.svg" alt="FxckFlow CLI Test and Android Build Terminal Showcase" width="100%" />

</div>

<details open>
<summary><strong>🛠️ Prerequisites, Rust Tests, Android APK Build & Emulator Deploy</strong></summary>

<br />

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
*(Reads `GEMINI_API_KEY` from the environment automatically, or pass `--gemini-key <KEY>`.)*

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
2. Open **Settings → Gemini API Key** to paste your free Google AI Studio key (or open **Settings → Local Offline** to download the SHA-256 verified `ggml-base.en-q5_1.bin` model).
3. Tap the floating FxckFlow bubble in any Android text field to start dictating.

</details>

<details>
<summary><strong>📁 Project Structure</strong></summary>

<br />

| Path | Description |
|---|---|
| `crates/fxckflow-core/` | Pure Rust core: `audio.rs`, `modes.rs`, `personalization.rs`, `policy.rs`, `state.rs`, `storage.rs`, `streaming.rs`, `transport.rs` (39 unit tests). |
| `crates/fxckflow-jni/` | Rust `cdylib` (`libfxckflow_jni.so`) JNI bindings for Android. |
| `crates/fxckflow-cli/` | Desktop CLI for streaming, recorded transcription, translation, and policy verification. |
| `android-app/app/src/main/java/com/fxckflow/` | Kotlin app: `app/SettingsStore.kt`, `ui/MainActivity.kt`, `ui/GlassOptics.kt`, `service/FxckFlowService.kt`, `service/FxckFlowAccessibilityService.kt`, `local/WhisperOffline.kt`, `rust/FxckFlowNativeBridge.kt`. |
| `android-app/app/src/main/cpp/offline/` | CMake + C++ JNI bridge for on-device `whisper.cpp` (16 KiB ARM64 page alignment). |
| `docs/` & `fxckflow-design/` | Animated vector SVG banner, pipeline/mode/cost charts, terminal showcase, and brand icons. |
| `test-pc.ps1` | Runs `cargo test --workspace` + `fxckflow-cli` streaming & policy smoke tests. |
| `build-android.ps1` | Cross-compiles `libfxckflow_jni.so` (`arm64-v8a`, `armeabi-v7a`, `x86_64`) and builds the Debug APK. |
| `build-offline.ps1` | Clones pinned `whisper.cpp` and builds `libfxckflow_whisper.so` for `arm64-v8a` and `x86_64`. |
| `start-emulator.ps1` / `deploy-emulator.ps1` | Launches Android API 35 AVD and installs/starts FxckFlow. |
| `AGENTS.md` / `llms.txt` | Operational guide for AI coding agents & structured summary for AI search engines. |

</details>

---

## 🤖 AI Agent Setup & Workflow

> [!NOTE]
> Read **[`AGENTS.md`](AGENTS.md)** before making changes (and [`llms.txt`](llms.txt) for a concise architecture summary). `AGENTS.md` documents the exact repository map, JNI signature contracts, mode wire names, generation-fencing invariants, and security guardrails.

Quick AI agent verification loop:
1. **Verify Rust core first:** `powershell -NoProfile -ExecutionPolicy Bypass -File .\test-pc.ps1` (baseline: 39/39 Rust tests + 15/15 Android JVM tests pass, 0 warnings).
2. **Preserve JNI & mode contracts:** Keep `crates/fxckflow-jni/src/lib.rs` in lockstep with `android-app/app/src/main/java/com/fxckflow/rust/FxckFlowNativeBridge.kt`.
3. **Verify Android build:** `powershell -NoProfile -ExecutionPolicy Bypass -File .\build-android.ps1`.
4. **Security invariants:** Never commit `.env` or API keys, keep `android:allowBackup="false"`, and never relax `SessionCredentialHolder`'s TLS + `generativelanguage.googleapis.com:443` host allow-list.

---

## ❓ FAQ

<details>
<summary><strong>Is FxckFlow a free Wispr Flow alternative for Android?</strong></summary>

Yes. FxckFlow was built specifically for people who want Wispr Flow-style system-wide voice dictation, smart formatting, custom dictionaries, snippets, live translation, and voice Q&A on Android without paying $12–$15/month subscriptions. It is 100% free and open source under the MIT License.
</details>

<details>
<summary><strong>Do I need a credit card to get a free Gemini API key?</strong></summary>

No. Google AI Studio (`https://aistudio.google.com/apikey`) provides a free-tier Gemini API key using a standard Google account with no credit card required. FxckFlow includes a 4-step walkthrough right inside the app to help you create and paste your key in under 2 minutes.
</details>

<details>
<summary><strong>Can I use FxckFlow 100% offline without any API key?</strong></summary>

Yes. Switch to **Local Offline (`local_dictation`)** mode inside Settings and download the SHA-256 verified `ggml-base.en-q5_1.bin` model. All speech recognition runs locally on your Android device via `whisper.cpp` with zero network requests and zero API keys.
</details>

<details>
<summary><strong>How does FxckFlow type into any Android app without replacing my keyboard?</strong></summary>

FxckFlow runs a lightweight floating bubble overlay (`FxckFlowService`) paired with an Android Accessibility Service (`FxckFlowAccessibilityService`). When you finish speaking, the Rust policy engine verifies the focused text field hasn't changed and splices the formatted text directly at your cursor — so you keep your favorite Android keyboard.
</details>

<details>
<summary><strong>Is it safe around password fields and banking apps?</strong></summary>

Yes. FxckFlow's Rust policy engine (`policy.rs`) automatically hides the floating bubble on password inputs and banking packages, disables Android cloud backups (`android:allowBackup="false"`), stores your BYO key in `MODE_PRIVATE` storage, and restricts API key transmission strictly to `generativelanguage.googleapis.com:443` over TLS.
</details>

---

## 📄 License

Released under the [MIT License](LICENSE). Third-party `whisper.cpp` license notices are included under `android-app/app/src/main/assets/licenses/whisper.cpp.txt`.
