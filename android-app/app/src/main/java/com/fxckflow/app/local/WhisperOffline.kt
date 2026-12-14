package com.fxckflow.app.local

import android.content.Context
import android.system.Os
import java.io.File
import java.net.URL
import java.security.MessageDigest
import javax.net.ssl.HttpsURLConnection
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

object WhisperOffline {
    private const val FILE = "ggml-base.en-q5_1.bin"
    private const val SIZE = 59_721_011L
    private const val SHA = "4baf70dd0d7c4247ba2b81fafd9c01005ac77c2f9ef064e00dcf195d0e2fdd2f"
    private const val SOURCE = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/"
    const val MIN_BYTES = 3200
    const val MAX_BYTES = 2 * 16_000 * 60

    @Volatile private var verifiedPath: String? = null
    @Volatile private var verifiedSize: Long = -1L
    @Volatile private var verifiedMtime: Long = -1L

    val available: Boolean by lazy { runCatching { System.loadLibrary("fxckflow_whisper") }.isSuccess }
    private fun model(c: Context) = File(File(c.noBackupFilesDir, "offline-models"), FILE)
    fun installed(c: Context): Boolean = available && model(c).length() == SIZE

    fun remove(c: Context): Boolean {
        invalidateIntegrityCache()
        return !model(c).exists() || model(c).delete()
    }

    fun cancel() { if (available) nativeCancel() }

    internal fun invalidateIntegrityCache() {
        verifiedPath = null
        verifiedSize = -1L
        verifiedMtime = -1L
    }

    internal fun isValidPcmFrame(pcm: ByteArray): Boolean =
        pcm.size in MIN_BYTES..MAX_BYTES && pcm.size % 2 == 0

    internal fun verifyModelIntegrity(
        file: File,
        expectedSha: String = SHA,
        expectedSize: Long = SIZE,
    ): Boolean {
        if (!file.isFile) return false
        val len = file.length()
        if (len != expectedSize) return false
        val path = file.absolutePath
        val mtime = file.lastModified()
        if (verifiedPath == path && verifiedSize == len && verifiedMtime == mtime) {
            return true
        }
        if (sha(file) != expectedSha) {
            invalidateIntegrityCache()
            return false
        }
        verifiedPath = path
        verifiedSize = len
        verifiedMtime = mtime
        return true
    }

    fun decode(c: Context, pcm: ByteArray): String? {
        if (!installed(c) || !isValidPcmFrame(pcm)) return null
        // Whisper can emit words for digital silence or a low-level noise floor.
        if (!containsSignal(pcm)) return null
        val f = model(c)
        if (!verifyModelIntegrity(f)) return null
        return nativeRecognize(f.absolutePath, pcm, Runtime.getRuntime().availableProcessors().coerceIn(1, 4))
            ?.toString(Charsets.UTF_8)?.trim()?.takeIf { it.isNotBlank() }
    }

    internal fun containsSignal(pcm: ByteArray): Boolean {
        if (pcm.size < 640 * 3) return false
        // Three 20 ms windows over roughly -54 dBFS RMS. This is a floor, not speech detection.
        var audible = 0
        for (start in 0..pcm.size - 640 step 640) {
            var sum = 0L
            for (i in start until start + 640 step 2) {
                val sample = ((pcm[i].toInt() and 0xff) or (pcm[i + 1].toInt() shl 8)).toShort().toInt()
                sum += sample.toLong() * sample
            }
            if (sum >= 320L * 64 * 64 && ++audible >= 3) return true
        }
        return false
    }

    suspend fun install(c: Context, progress: (Int) -> Unit) {
        check(available) { "Local mode is not supported on this device." }
        val f = model(c)
        f.parentFile?.mkdirs()
        val part = File.createTempFile("whisper-", ".partial", f.parentFile)
        val conn = (URL(SOURCE + FILE).openConnection() as HttpsURLConnection).apply {
            connectTimeout = 15_000
            readTimeout = 25_000
        }
        try {
            check(conn.responseCode == 200) { "Model download failed." }
            var count = 0L
            conn.inputStream.use { input ->
                part.outputStream().buffered().use { output ->
                    val buffer = ByteArray(64 * 1024)
                    var last = -1
                    while (true) {
                        currentCoroutineContext().ensureActive()
                        val n = input.read(buffer)
                        if (n < 0) break
                        count += n
                        check(count <= SIZE) { "Model download is larger than expected." }
                        output.write(buffer, 0, n)
                        val pct = (count * 100 / SIZE).toInt()
                        if (pct != last) { progress(pct); last = pct }
                    }
                }
            }
            check(count == SIZE && sha(part) == SHA) { "Model checksum did not match. Try again." }
            currentCoroutineContext().ensureActive()
            invalidateIntegrityCache()
            Os.rename(part.absolutePath, f.absolutePath)
            verifiedPath = f.absolutePath
            verifiedSize = f.length()
            verifiedMtime = f.lastModified()
        } finally {
            conn.disconnect()
            if (part.exists()) part.delete()
        }
    }

    internal fun sha(f: File): String {
        val md = MessageDigest.getInstance("SHA-256")
        f.inputStream().buffered().use { stream ->
            val b = ByteArray(96 * 1024)
            while (true) {
                val n = stream.read(b)
                if (n < 0) break
                md.update(b, 0, n)
            }
        }
        return md.digest().joinToString("") { "%02x".format(it) }
    }

    private external fun nativeRecognize(model: String, pcm: ByteArray, threads: Int): ByteArray?
    private external fun nativeCancel()
}
