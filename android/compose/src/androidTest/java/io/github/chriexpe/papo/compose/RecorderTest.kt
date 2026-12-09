package io.github.chriexpe.papo.compose

import android.Manifest
import android.media.MediaExtractor
import android.media.MediaFormat
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.NativeVideo
import com.papo.sdk.generated.*
import java.io.DataInputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.nio.file.Files
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/** Actual production native microphone/Opus/staging boundary, without a proof SDK image. */
class RecorderTest {
    // The production microphone opens while this native activity is foregrounded.
    @get:Rule val compose = createComposeRule()

    @Test
    fun nativeRecordingProducesPlayableStagedOpusAndTerminalReleasesTheMicrophone() = runBlocking {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        instrumentation.uiAutomation.grantRuntimePermission(
            context.packageName,
            Manifest.permission.RECORD_AUDIO,
        )
        val profile =
            Files.createTempDirectory(context.filesDir.toPath(), "recorder-test-").toFile()
        RecorderAuth().use { backend ->
            val sdk =
                NativeVideo.openClient(
                    context,
                    FfiClientConfig(
                        profile.absolutePath,
                        32uL * 1024u * 1024u,
                        16uL * 1024u * 1024u,
                        1u,
                        1024uL * 1024u,
                        null,
                        5000u,
                        5000u,
                    ),
                )
            try {
                val server = sdk.client.addServer(backend.address, 0)
                sdk.client.auth(server.id).use { auth ->
                    auth.login("recorder", "fixture-password", 0).use { session ->
                        val request =
                            FfiRecordingRequest(
                                FfiLocalDateTime(2026, 12u, 9u, 12u, 34u, 56u),
                                2uL * 1024u * 1024u,
                                defaultRecorderSettings(),
                            )
                        val first = session.recordVoice(CHANNEL, request)
                        try {
                            withTimeout(20_000) { first.awaitCapturedAudio() }
                            assertEquals(session.account(), first.account())
                            assertEquals(CHANNEL, first.channelId())
                            val duplicate = runCatching { session.recordVoice(CHANNEL, request) }
                            duplicate.getOrNull()?.let { it.discardAndDrain() }
                            assertTrue(
                                duplicate.exceptionOrNull()
                                    is FfiRecordingException.AlreadyRecording
                            )
                            first.stop()
                            val result = withTimeout(20_000) { first.awaitRecordingTerminal() }
                            assertTrue(
                                "Native capture must finish valid audio",
                                result is FfiRecordingState.Completed,
                            )
                            val completed = result as FfiRecordingState.Completed
                            completed.staged.use { source ->
                                assertEquals("audio_20261209_123456.ogg", completed.name)
                                assertTrue(completed.durationMs > 0u)
                                assertTrue(source.sizeBytes() > 0u)
                                val input = SdkMediaInput.Staged(session, source)
                                sdkMediaExtractor(input).use { data ->
                                    val extractor = MediaExtractor()
                                    try {
                                        extractor.setDataSource(data)
                                        assertEquals(1, extractor.trackCount)
                                        assertEquals(
                                            "audio/opus",
                                            extractor
                                                .getTrackFormat(0)
                                                .getString(MediaFormat.KEY_MIME),
                                        )
                                    } finally {
                                        extractor.release()
                                    }
                                }
                            }
                        } finally {
                            first.discardAndDrain()
                        }
                        // This second admission must succeed after terminal, even while the first
                        // result's account and session remain open. Explicit discard retains no
                        // file.
                        val second = session.recordVoice(CHANNEL, request)
                        try {
                            second.cancel()
                            val result = withTimeout(20_000) { second.awaitRecordingTerminal() }
                            if (result is FfiRecordingState.Completed) result.staged.close()
                            assertTrue(result is FfiRecordingState.Discarded)
                        } finally {
                            second.discardAndDrain()
                        }
                    }
                }
                backend.failure.get()?.let {
                    throw AssertionError("Recorder auth fixture failed", it)
                }
            } finally {
                sdk.shutdown()
                profile.deleteRecursively()
            }
        }
    }

    private suspend fun FfiRecording.awaitCapturedAudio() {
        subscribe().use { updates ->
            try {
                while (true) {
                    when (val state = updates.next()) {
                        is FfiRecordingState.Recording -> if (state.elapsedMs >= 250u) return
                        is FfiRecordingState.Completed -> {
                            state.staged.close()
                            error("Capture ended before sufficient audio")
                        }
                        is FfiRecordingState.Failed,
                        is FfiRecordingState.Discarded,
                        null -> error("Native microphone did not capture audio")
                        else -> Unit
                    }
                }
            } finally {
                updates.cancel()
            }
        }
    }

    private suspend fun FfiRecording.discardAndDrain() =
        withContext(NonCancellable) {
            try {
                cancel()
                val terminal = awaitRecordingTerminal()
                if (terminal is FfiRecordingState.Completed) terminal.staged.close()
            } finally {
                close()
            }
        }

    companion object {
        private const val CHANNEL = "00000000-0000-4000-8000-000000000002"
    }
}

/** Only admission for the real recorder test; no timeline, gateway or fake media implementation. */
private class RecorderAuth : AutoCloseable {
    private val listener = ServerSocket(0, 8, InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1)))
    val address = "http://127.0.0.1:${listener.localPort}"
    val failure = AtomicReference<Throwable>()
    @Volatile private var current: Socket? = null
    private val worker =
        thread(name = "recorder-auth") {
            try {
                while (!listener.isClosed) {
                    val socket = listener.accept()
                    current = socket
                    socket.use { serve(it) }
                    current = null
                }
            } catch (error: Exception) {
                if (!listener.isClosed) failure.set(error)
            }
        }

    private fun serve(socket: Socket) {
        socket.soTimeout = 5000
        val input = DataInputStream(socket.getInputStream())
        fun line(): String {
            val value = StringBuilder()
            while (true) {
                val byte = input.read()
                if (byte < 0 || byte == 10) return value.toString()
                if (byte != 13) value.append(byte.toChar())
            }
        }
        val path = line().split(' ').getOrNull(1)?.substringBefore('?') ?: return
        var length = 0
        while (true) {
            val header = line()
            if (header.isEmpty()) break
            if (header.startsWith("content-length:", ignoreCase = true))
                length = header.substringAfter(':').trim().toInt()
        }
        input.readFully(ByteArray(length))
        val user = "00000000-0000-4000-8000-000000000001"
        val body =
            when (path) {
                "/server" ->
                    """{"id":"00000000-0000-4000-8000-000000000003","name":"Recorder","public":true,"owner_id":"$user"}"""
                "/auth/login" -> """{"user":{"id":"$user","username":"recorder"}}"""
                "/auth/whoami" ->
                    """{"id":"$user","username":"recorder","settings":{"version":1,"config":{}}}"""
                else -> "{}"
            }
        val status =
            if (path in listOf("/server", "/auth/login", "/auth/whoami")) "200 OK"
            else "404 Not Found"
        val cookie =
            if (path == "/auth/login")
                "Set-Cookie: Auth=recorder-fixture; Path=/; Max-Age=3600; HttpOnly\r\n"
            else ""
        val bytes = body.toByteArray()
        socket.getOutputStream().apply {
            write(
                ("HTTP/1.1 $status\r\nContent-Type: application/json\r\nContent-Length: ${bytes.size}\r\n$cookie" +
                        "Connection: close\r\n\r\n")
                    .toByteArray()
            )
            write(bytes)
            flush()
        }
    }

    override fun close() {
        listener.close()
        current?.close()
        worker.join(5000)
        check(!worker.isAlive)
    }
}
