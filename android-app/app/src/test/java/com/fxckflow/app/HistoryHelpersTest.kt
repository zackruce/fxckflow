package com.fxckflow.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HistoryHelpersTest {
    private val sampleJson = """
        [
          {"id": 12, "final_text": "Ship the release notes", "word_count": 4, "backend": "gemini-live"},
          {"id": 11, "final_text": "Offline whisper check", "word_count": 3, "backend": "whisper_cpp"}
        ]
    """.trimIndent()

    @Test
    fun parseHistoryJsonMapsIdsAndSources() {
        val items = HistoryHelpers.parseHistoryJson(sampleJson)
        assertEquals(2, items.size)
        assertEquals(12L, items[0].id)
        assertEquals("Cloud", items[0].source)
        assertFalse(items[0].isOnDevice)
        assertEquals(11L, items[1].id)
        assertEquals("On device", items[1].source)
        assertTrue(items[1].isOnDevice)
    }

    @Test
    fun parseHistoryJsonHandlesMalformedInputSafely() {
        assertTrue(HistoryHelpers.parseHistoryJson("not-json").isEmpty())
    }

    @Test
    fun filterEntriesFiltersByQueryAndSource() {
        val items = HistoryHelpers.parseHistoryJson(sampleJson)
        assertEquals(1, HistoryHelpers.filterEntries(items, "RELEASE").size)
        assertEquals(1, HistoryHelpers.filterEntries(items, "", HistorySourceFilter.ON_DEVICE).size)
        assertEquals(1, HistoryHelpers.filterEntries(items, "", HistorySourceFilter.CLOUD).size)
        assertEquals(0, HistoryHelpers.filterEntries(items, "release", HistorySourceFilter.ON_DEVICE).size)
    }

    @Test
    fun formatMarkdownExportProducesCleanList() {
        val items = HistoryHelpers.parseHistoryJson(sampleJson)
        val md = HistoryHelpers.formatMarkdownExport(items)
        assertTrue(md.startsWith("# FxckFlow Dictation History"))
        assertTrue(md.contains("- **Cloud** (4 words): Ship the release notes"))
        assertTrue(md.contains("- **On device** (3 words): Offline whisper check"))
        assertEquals("", HistoryHelpers.formatMarkdownExport(emptyList()))
    }
}
