package com.fxckflow.app

import org.json.JSONArray

enum class HistorySourceFilter {
    ALL,
    ON_DEVICE,
    CLOUD,
}

data class HistoryEntry(
    val id: Long,
    val key: String,
    val text: String,
    val words: Long,
    val source: String,
    val isOnDevice: Boolean,
)

object HistoryHelpers {
    fun parseHistoryJson(rawJson: String): List<HistoryEntry> = runCatching {
        val raw = JSONArray(rawJson)
        List(raw.length()) { i ->
            val row = raw.getJSONObject(i)
            val id = row.optLong("id", -1L)
            val backend = row.optString("backend")
            val isOnDevice = backend == "whisper_cpp"
            HistoryEntry(
                id = id,
                key = if (id >= 0L) id.toString() else "row-$i",
                text = row.optString("final_text"),
                words = row.optLong("word_count"),
                source = if (isOnDevice) "On device" else "Cloud",
                isOnDevice = isOnDevice,
            )
        }
    }.getOrDefault(emptyList())

    fun filterEntries(
        entries: List<HistoryEntry>,
        query: String,
        sourceFilter: HistorySourceFilter = HistorySourceFilter.ALL,
    ): List<HistoryEntry> {
        val needle = query.trim()
        return entries.filter { entry ->
            val matchesSource = when (sourceFilter) {
                HistorySourceFilter.ALL -> true
                HistorySourceFilter.ON_DEVICE -> entry.isOnDevice
                HistorySourceFilter.CLOUD -> !entry.isOnDevice
            }
            matchesSource && (needle.isEmpty() || entry.text.contains(needle, ignoreCase = true))
        }
    }

    fun formatMarkdownExport(entries: List<HistoryEntry>): String {
        if (entries.isEmpty()) return ""
        return buildString {
            appendLine("# FxckFlow Dictation History")
            appendLine()
            entries.forEach { entry ->
                appendLine("- **${entry.source}** (${entry.words} words): ${entry.text}")
            }
        }.trimEnd()
    }
}
