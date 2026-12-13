package com.fxckflow.app

import android.content.Context
import org.json.JSONObject
import java.util.Locale

/**
 * Manages the user's Bring-Your-Own (BYO) free Gemini API key and optional memory-only dev overrides.
 * The BYO key is stored locally in app-private SharedPreferences (with Android cloud backup disabled)
 * and is only ever sent over TLS to Google's generativelanguage.googleapis.com endpoint.
 */
object SessionCredentialHolder {
    private const val CRED_PREFS = "fxckflow_credentials"
    private const val KEY_USER_GEMINI = "byo_gemini_api_key"

    @Volatile var ephemeralDevApiKey: String = ""
    @Volatile private var savedUserKey: String = ""
    @Volatile private var loadedUserKey: Boolean = false
    @Volatile private var bundledTestKey: String = ""
    @Volatile private var checkedPrivateAsset: Boolean = false

    @Synchronized fun loadSavedUserKey(context: Context) {
        if (loadedUserKey) return
        loadedUserKey = true
        savedUserKey = runCatching {
            context.getSharedPreferences(CRED_PREFS, Context.MODE_PRIVATE)
                .getString(KEY_USER_GEMINI, null)?.trim().orEmpty()
        }.getOrDefault("")
    }

    @Synchronized fun saveUserKey(context: Context, key: String) {
        val cleaned = key.trim()
        savedUserKey = cleaned
        loadedUserKey = true
        context.getSharedPreferences(CRED_PREFS, Context.MODE_PRIVATE)
            .edit().putString(KEY_USER_GEMINI, cleaned).apply()
    }

    @Synchronized fun clearUserKey(context: Context) {
        savedUserKey = ""
        loadedUserKey = true
        context.getSharedPreferences(CRED_PREFS, Context.MODE_PRIVATE)
            .edit().remove(KEY_USER_GEMINI).apply()
    }

    fun currentUserKey(context: Context): String {
        loadSavedUserKey(context)
        return savedUserKey
    }

    @Synchronized fun loadBundledTestKey(context: Context) {
        loadSavedUserKey(context)
        if (checkedPrivateAsset || !BuildConfig.PRIVATE_BETA_TOOLS) return
        checkedPrivateAsset = true
        bundledTestKey = runCatching {
            context.assets.open("fxckflow_private_gemini_key.txt").bufferedReader(Charsets.UTF_8).use { it.readText().trim() }
        }.getOrDefault("")
    }

    fun keyFor(endpoint: String): String {
        if (ephemeralDevApiKey.isNotBlank()) return ephemeralDevApiKey
        val uri = runCatching { java.net.URI(endpoint) }.getOrNull() ?: return ""
        if (uri.scheme !in listOf("https", "wss") || !uri.host.equals("generativelanguage.googleapis.com", true)
            || uri.userInfo != null || uri.port !in listOf(-1, 443)) return ""
        if (savedUserKey.isNotBlank()) return savedUserKey
        return bundledTestKey
    }
}

data class FxckFlowSettings(
    val activeMode: String = "dictate",
    val targetLanguage: String = "English",
    val enableTranslateText: Boolean = true,
    val enableLiveInterpreter: Boolean = true,
    val enableAskMode: Boolean = true,
    val enableLocalDictation: Boolean = false,
    val useStreamingAsr: Boolean = true,
    val useLocalMockAsr: Boolean = false,
    val wsUrl: String = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent",
    val wsAuthScheme: String = "google_api_key_header",
    val wsProtocol: String = "gemini_live",
    val liveModel: String = "models/gemini-3.5-transcribe-live",
    val recordedUrl: String = "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-transcribe:generateContent",
    val recordedModel: String = "gemini-3.5-transcribe",
    val enableRecordedFallback: Boolean = true,
    val enableStyleRewrite: Boolean = false,
    val autoHideBubble: Boolean = true,
    val enableShakeToUndo: Boolean = true,
) {
    fun withFixedCloudRoutes(): FxckFlowSettings {
        val defaults = FxckFlowSettings()
        val normalizedMode = when (activeMode) {
            "translate_text" -> if (enableTranslateText) activeMode else "dictate"
            "live_interpreter" -> if (enableLiveInterpreter) activeMode else "dictate"
            "ask" -> if (enableAskMode) activeMode else "dictate"
            "local_dictation" -> if (enableLocalDictation) activeMode else "dictate"
            else -> "dictate"
        }
        return copy(
            activeMode = normalizedMode,
            useStreamingAsr = true,
            wsUrl = defaults.wsUrl,
            wsAuthScheme = defaults.wsAuthScheme,
            wsProtocol = defaults.wsProtocol,
            liveModel = defaults.liveModel,
            recordedUrl = defaults.recordedUrl,
            recordedModel = defaults.recordedModel,
        )
    }

    private fun interpreterLanguageCode(): String {
        val lowered = targetLanguage.trim().lowercase(Locale.ROOT)
        return when (lowered) {
            "english" -> "en"
            "hindi" -> "hi"
            "spanish" -> "es"
            "french" -> "fr"
            "german" -> "de"
            "japanese" -> "ja"
            else -> targetLanguage.trim()
                .takeIf { Regex("[a-z]{2,3}(-[A-Za-z0-9]{2,8})*").matches(it) }
                ?: "en"
        }
    }

    fun effectiveLiveModel(): String = when (activeMode) {
        "live_interpreter", "translate_text" -> "models/gemini-4-live-translate"
        "ask" -> "models/gemini-4-live"
        else -> "models/gemini-3.5-transcribe-live"
    }

    fun toRestRustJson(overrideKey: String = SessionCredentialHolder.keyFor(recordedUrl)): String =
        JSONObject().apply {
            put("provider", "gemini_recorded")
            put("transcriptions_url", recordedUrl)
            put("api_key", overrideKey)
            put("model", recordedModel)
            put("language", JSONObject.NULL)
            put("rewrite_url", JSONObject.NULL)
            put("rewrite_model", JSONObject.NULL)
            put("enable_style_rewrite", enableStyleRewrite)
        }.toString()

    fun toStreamingRustJson(
        overrideWsUrl: String? = null,
        generation: Long = 1L,
        overrideKey: String = SessionCredentialHolder.keyFor(wsUrl),
    ): String = JSONObject().apply {
        put("ws_url", overrideWsUrl ?: wsUrl)
        put("api_key", if (overrideWsUrl != null) "" else overrideKey)
        put("auth_scheme", if (overrideWsUrl != null) "none" else wsAuthScheme)
        put("protocol", wsProtocol)
        put("mode", activeMode)
        put("model", effectiveLiveModel())
        put(
            "target_language",
            if (activeMode == "live_interpreter" || activeMode == "translate_text") {
                interpreterLanguageCode()
            } else {
                targetLanguage
            },
        )
        put("generation", generation)
        put("batch_window_ms", 80)
        put("immediate_flushes", 2)
        put("sample_rate_hz", 16000)
    }.toString()
}

object SettingsStore {
    private const val PREFS = "fxckflow_settings"

    fun load(context: Context): FxckFlowSettings {
        val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        return FxckFlowSettings(
            activeMode = p.getString("active_mode", null) ?: "dictate",
            targetLanguage = p.getString("target_language", null) ?: "English",
            enableTranslateText = p.getBoolean("enable_translate_text", true),
            enableLiveInterpreter = p.getBoolean("enable_live_interpreter", true),
            enableAskMode = p.getBoolean("enable_ask_mode", true),
            enableLocalDictation = p.getBoolean("enable_local_dictation", false),
            useStreamingAsr = p.getBoolean("use_streaming_asr", true),
            useLocalMockAsr = p.getBoolean("use_local_mock_asr", false),
            wsUrl = p.getString("ws_url", null)
                ?: "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent",
            wsAuthScheme = p.getString("ws_auth_scheme", null) ?: "google_api_key_header",
            wsProtocol = p.getString("ws_protocol", null) ?: "gemini_live",
            liveModel = p.getString("live_model", null) ?: "models/gemini-3.5-transcribe-live",
            recordedUrl = p.getString("recorded_url", null)
                ?: "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-transcribe:generateContent",
            recordedModel = p.getString("recorded_model", null) ?: "gemini-3.5-transcribe",
            enableRecordedFallback = p.getBoolean("enable_recorded_fallback", true),
            enableStyleRewrite = p.getBoolean("enable_style_rewrite", false),
            autoHideBubble = p.getBoolean("auto_hide_bubble", true),
            enableShakeToUndo = p.getBoolean("enable_shake_to_undo", true),
        )
    }

    fun save(context: Context, s: FxckFlowSettings) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString("active_mode", s.activeMode)
            .putString("target_language", s.targetLanguage)
            .putBoolean("enable_translate_text", s.enableTranslateText)
            .putBoolean("enable_live_interpreter", s.enableLiveInterpreter)
            .putBoolean("enable_ask_mode", s.enableAskMode)
            .putBoolean("enable_local_dictation", s.enableLocalDictation)
            .putBoolean("use_streaming_asr", s.useStreamingAsr)
            .putBoolean("use_local_mock_asr", s.useLocalMockAsr)
            .putString("ws_url", s.wsUrl)
            .putString("ws_auth_scheme", s.wsAuthScheme)
            .putString("ws_protocol", s.wsProtocol)
            .putString("live_model", s.liveModel)
            .putString("recorded_url", s.recordedUrl)
            .putString("recorded_model", s.recordedModel)
            .putBoolean("enable_recorded_fallback", s.enableRecordedFallback)
            .putBoolean("enable_style_rewrite", s.enableStyleRewrite)
            .putBoolean("auto_hide_bubble", s.autoHideBubble)
            .putBoolean("enable_shake_to_undo", s.enableShakeToUndo)
            .apply()
    }
}
