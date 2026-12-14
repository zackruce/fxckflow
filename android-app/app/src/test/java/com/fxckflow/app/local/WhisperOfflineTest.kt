package com.fxckflow.app.local

import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class WhisperOfflineTest {
    @Before
    fun resetCache() {
        WhisperOffline.invalidateIntegrityCache()
    }

    @Test
    fun isValidPcmFrameRejectsShortOddAndOversizedBuffers() {
        assertFalse(WhisperOffline.isValidPcmFrame(ByteArray(WhisperOffline.MIN_BYTES - 2)))
        assertFalse(WhisperOffline.isValidPcmFrame(ByteArray(WhisperOffline.MIN_BYTES + 1)))
        assertTrue(WhisperOffline.isValidPcmFrame(ByteArray(WhisperOffline.MIN_BYTES)))
        assertFalse(WhisperOffline.isValidPcmFrame(ByteArray(WhisperOffline.MAX_BYTES + 2)))
    }

    @Test
    fun containsSignalHandlesSilenceLowNoiseAndSignedNegativeSamples() {
        val silence = ByteArray(3200)
        assertFalse(WhisperOffline.containsSignal(silence))

        // Low-level negative noise (-10) should NOT falsely trigger signal due to unsigned sign-extension.
        val quietNeg = ByteArray(3200)
        val bbQuiet = ByteBuffer.wrap(quietNeg).order(ByteOrder.LITTLE_ENDIAN)
        repeat(1600) { bbQuiet.putShort((-10).toShort()) }
        assertFalse(WhisperOffline.containsSignal(quietNeg))

        // Audible negative tone (-1200) across >=3 frames should trigger signal detection.
        val audibleNeg = ByteArray(3200)
        val bbAudible = ByteBuffer.wrap(audibleNeg).order(ByteOrder.LITTLE_ENDIAN)
        repeat(1600) { bbAudible.putShort((-1200).toShort()) }
        assertTrue(WhisperOffline.containsSignal(audibleNeg))
    }

    @Test
    fun verifyModelIntegrityCachesValidFileAndInvalidatesOnChange() {
        val tmp = File.createTempFile("whisper-integrity-", ".bin")
        try {
            val payload = "fxckflow-offline-model-fixture".toByteArray(Charsets.UTF_8)
            tmp.writeBytes(payload)
            val expectedSha = WhisperOffline.sha(tmp)

            assertTrue(
                WhisperOffline.verifyModelIntegrity(
                    file = tmp,
                    expectedSha = expectedSha,
                    expectedSize = payload.size.toLong(),
                ),
            )
            // Cache hit with matching path/size/mtime succeeds even if expectedSha were not recomputed.
            assertTrue(
                WhisperOffline.verifyModelIntegrity(
                    file = tmp,
                    expectedSha = expectedSha,
                    expectedSize = payload.size.toLong(),
                ),
            )

            // Tampering with content + mtime invalidates cache and fails verification.
            tmp.writeBytes("fxckflow-offline-model-tamperd".toByteArray(Charsets.UTF_8))
            tmp.setLastModified(tmp.lastModified() + 5_000L)
            assertFalse(
                WhisperOffline.verifyModelIntegrity(
                    file = tmp,
                    expectedSha = expectedSha,
                    expectedSize = payload.size.toLong(),
                ),
            )
        } finally {
            tmp.delete()
        }
    }
}
