package com.fxckflow.app

import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class SettingsStoreTest {

    @Before
    fun setUp() {
        SessionCredentialHolder.ephemeralDevApiKey = ""
        setPrivateField("savedUserKey", "user-byo-test-key")
        setPrivateField("loadedUserKey", true)
        setPrivateField("bundledTestKey", "")
    }

    @After
    fun tearDown() {
        SessionCredentialHolder.ephemeralDevApiKey = ""
        setPrivateField("savedUserKey", "")
        setPrivateField("loadedUserKey", false)
        setPrivateField("bundledTestKey", "")
    }

    private fun setPrivateField(name: String, value: Any) {
        val field = SessionCredentialHolder::class.java.getDeclaredField(name)
        field.isAccessible = true
        field.set(SessionCredentialHolder, value)
    }

    @Test
    fun keyFor_allowsCanonicalGoogleTlsEndpoints() {
        assertEquals(
            "user-byo-test-key",
            SessionCredentialHolder.keyFor("https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-transcribe:generateContent"),
        )
        assertEquals(
            "user-byo-test-key",
            SessionCredentialHolder.keyFor("wss://generativelanguage.googleapis.com:443/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent"),
        )
    }

    @Test
    fun keyFor_rejectsCleartextForeignHostsPortsAndUserInfo() {
        assertEquals("", SessionCredentialHolder.keyFor("http://generativelanguage.googleapis.com/v1beta/models"))
        assertEquals("", SessionCredentialHolder.keyFor("ws://generativelanguage.googleapis.com/ws/test"))
        assertEquals("", SessionCredentialHolder.keyFor("https://evil.example.com/v1beta/models"))
        assertEquals("", SessionCredentialHolder.keyFor("https://generativelanguage.googleapis.com.evil.example/v1beta"))
        assertEquals("", SessionCredentialHolder.keyFor("https://generativelanguage.googleapis.com:8443/v1beta"))
        assertEquals("", SessionCredentialHolder.keyFor("https://user@generativelanguage.googleapis.com/v1beta"))
        assertEquals("", SessionCredentialHolder.keyFor("not a valid uri"))
    }

    @Test
    fun keyFor_prefersEphemeralDevKeyWhenSet() {
        SessionCredentialHolder.ephemeralDevApiKey = "ephemeral-override"
        assertEquals("ephemeral-override", SessionCredentialHolder.keyFor("https://any.example.com"))
    }

    @Test
    fun withFixedCloudRoutes_restoresCanonicalEndpointsAndResetsDisabledModes() {
        val tampered = FxckFlowSettings(
            activeMode = "translate_text",
            enableTranslateText = false,
            useStreamingAsr = false,
            wsUrl = "ws://127.0.0.1:9999/spoof",
            wsAuthScheme = "none",
            wsProtocol = "custom",
            liveModel = "models/fake",
            recordedUrl = "http://evil.example/steal",
            recordedModel = "fake-recorded",
        )
        val fixed = tampered.withFixedCloudRoutes()
        val defaults = FxckFlowSettings()
        assertEquals("dictate", fixed.activeMode)
        assertTrue(fixed.useStreamingAsr)
        assertEquals(defaults.wsUrl, fixed.wsUrl)
        assertEquals(defaults.wsAuthScheme, fixed.wsAuthScheme)
        assertEquals(defaults.wsProtocol, fixed.wsProtocol)
        assertEquals(defaults.liveModel, fixed.liveModel)
        assertEquals(defaults.recordedUrl, fixed.recordedUrl)
        assertEquals(defaults.recordedModel, fixed.recordedModel)
    }

    @Test
    fun withFixedCloudRoutes_preservesEnabledModes() {
        assertEquals("live_interpreter", FxckFlowSettings(activeMode = "live_interpreter", enableLiveInterpreter = true).withFixedCloudRoutes().activeMode)
        assertEquals("ask", FxckFlowSettings(activeMode = "ask", enableAskMode = true).withFixedCloudRoutes().activeMode)
        assertEquals("local_dictation", FxckFlowSettings(activeMode = "local_dictation", enableLocalDictation = true).withFixedCloudRoutes().activeMode)
        assertEquals("dictate", FxckFlowSettings(activeMode = "local_dictation", enableLocalDictation = false).withFixedCloudRoutes().activeMode)
    }

    @Test
    fun effectiveLiveModel_matchesExpectedModeRouting() {
        assertEquals("models/gemini-3.5-transcribe-live", FxckFlowSettings(activeMode = "dictate").effectiveLiveModel())
        assertEquals("models/gemini-4-live-translate", FxckFlowSettings(activeMode = "translate_text").effectiveLiveModel())
        assertEquals("models/gemini-4-live-translate", FxckFlowSettings(activeMode = "live_interpreter").effectiveLiveModel())
        assertEquals("models/gemini-4-live", FxckFlowSettings(activeMode = "ask").effectiveLiveModel())
    }

    @Test
    fun toStreamingRustJson_normalizesLanguageCodesAndStripsKeyOnOverrideUrl() {
        val translateJson = JSONObject(FxckFlowSettings(activeMode = "translate_text", targetLanguage = "Japanese").toStreamingRustJson(generation = 7L))
        assertEquals("ja", translateJson.getString("target_language"))
        assertEquals("models/gemini-4-live-translate", translateJson.getString("model"))
        assertEquals("user-byo-test-key", translateJson.getString("api_key"))
        assertEquals("google_api_key_header", translateJson.getString("auth_scheme"))
        assertEquals(7L, translateJson.getLong("generation"))

        val bcp47Json = JSONObject(FxckFlowSettings(activeMode = "live_interpreter", targetLanguage = "pt-BR").toStreamingRustJson())
        assertEquals("pt-BR", bcp47Json.getString("target_language"))

        val invalidLangJson = JSONObject(FxckFlowSettings(activeMode = "live_interpreter", targetLanguage = "invalid language!!").toStreamingRustJson())
        assertEquals("en", invalidLangJson.getString("target_language"))

        val overrideJson = JSONObject(FxckFlowSettings(activeMode = "dictate").toStreamingRustJson(overrideWsUrl = "ws://127.0.0.1:8765/mock"))
        assertEquals("ws://127.0.0.1:8765/mock", overrideJson.getString("ws_url"))
        assertEquals("", overrideJson.getString("api_key"))
        assertEquals("none", overrideJson.getString("auth_scheme"))
    }

    @Test
    fun toRestRustJson_serializesGeminiRecordedContract() {
        val restJson = JSONObject(FxckFlowSettings(enableStyleRewrite = true).toRestRustJson())
        assertEquals("gemini_recorded", restJson.getString("provider"))
        assertEquals("user-byo-test-key", restJson.getString("api_key"))
        assertEquals("gemini-3.5-transcribe", restJson.getString("model"))
        assertTrue(restJson.getBoolean("enable_style_rewrite"))
    }
}
