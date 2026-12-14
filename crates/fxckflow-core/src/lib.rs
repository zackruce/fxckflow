//! Core pure-Rust domain logic for FxckFlow.
//!
//! All audio DSP, product modes, dictation state transitions, Gemini Live &
//! WebSocket streaming ASR, personalization, text insertion planning, and SQLite
//! storage live in Rust and compile cleanly for both host PC tests and Android
//! JNI targets.

pub mod audio;
pub mod commands;
pub mod modes;
pub mod personalization;
pub mod policy;
pub mod state;
pub mod storage;
pub mod streaming;
pub mod transport;
