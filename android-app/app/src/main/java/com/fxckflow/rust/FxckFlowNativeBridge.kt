package com.fxckflow.rust

/**
 * Thin JNI facade backed by `crates/fxckflow-jni` (`libfxckflow_jni.so`).
 * All audio DSP, state fencing, Gemini Live / WebSocket streaming ASR,
 * focus-guard & insertion policies, personalization, and SQLite storage execute in Rust.
 */
object FxckFlowNativeBridge {
    init {
        System.loadLibrary("fxckflow_jni")
    }

    external fun nativeInitStorage(dbPath: String): Boolean
    external fun nativeResetAudioSession(sampleRateHz: Int)
    external fun nativeObserveAudioFrame(pcmBytes: ByteArray): String
    external fun nativeObserveAudioLevel(pcmBytes: ByteArray): Float
    external fun nativeBuildWavHeader(
        sampleRateHz: Int,
        channels: Int,
        bitsPerSample: Int,
        totalAudioLen: Long,
    ): ByteArray

    external fun nativeBeginDictation(nowMs: Long): Long
    external fun nativeTransitionDictation(
        generation: Long,
        statusKind: String,
        errorMessage: String,
        nowMs: Long,
    ): Boolean
    external fun nativeForceResetDictation(nowMs: Long)

    external fun nativeStartStreaming(streamingConfigJson: String): String
    external fun nativePushStreamingPcm(pcmBytes: ByteArray): Boolean
    external fun nativePollStreamingEvents(): String
    external fun nativeFinishStreamingAndProcess(
        asrConfigJson: String,
        modeJson: String,
        targetLanguage: String,
        packageName: String?,
        browserHost: String?,
        durationMs: Long,
        nowMs: Long,
    ): String
    external fun nativeCancelStreaming()
    external fun nativeStartLocalMockAsr(cannedText: String?): String

    external fun nativeDecideBubbleVisibility(focusJson: String, allowOwnApp: Boolean): String
    external fun nativeEvaluateCommitGuard(startFocusJson: String, currentFocusJson: String): String
    external fun nativeCanSafelyUndo(textBeforeCursor: String, lastInjected: String): Boolean
    external fun nativePlanInsertion(focusJson: String): String
    external fun nativeComposeNodeEdit(requestJson: String): String

    external fun nativeTranscribeAndProcess(
        pcmBytes: ByteArray,
        asrConfigJson: String,
        modeJson: String,
        targetLanguage: String,
        packageName: String?,
        browserHost: String?,
        durationMs: Long,
        nowMs: Long,
    ): String

    external fun nativeProcessAndRecord(
        rawText: String,
        packageName: String?,
        browserHost: String?,
        durationMs: Long,
        backend: String,
        nowMs: Long,
    ): String

    external fun nativeListHistory(limit: Int): String
    external fun nativeSearchHistory(query: String, limit: Int): String
    external fun nativeDeleteHistoryItem(id: Long): Boolean
    external fun nativeClearHistory(): Int
    external fun nativeExportHistoryMarkdown(limit: Int): String
    external fun nativeGetStats(): String
    external fun nativeListDictionaryWords(): String
    external fun nativeUpsertDictionaryWord(
        trigger: String,
        replacement: String,
        caseSensitive: Boolean,
        nowMs: Long,
    ): Boolean
    external fun nativeDeleteDictionaryWord(trigger: String): Boolean

    external fun nativeListSnippets(): String
    external fun nativeUpsertSnippet(trigger: String, expansion: String, nowMs: Long): Boolean
    external fun nativeDeleteSnippet(trigger: String): Boolean

    external fun nativeListStylePreferences(): String
    external fun nativeSetStylePreference(categoryJson: String, styleJson: String): Boolean
}
