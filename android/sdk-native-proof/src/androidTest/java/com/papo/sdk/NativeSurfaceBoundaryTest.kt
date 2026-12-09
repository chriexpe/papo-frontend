package com.papo.sdk

import android.graphics.PixelFormat
import android.media.ImageReader
import android.os.Build
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.FfiCall
import com.papo.sdk.generated.FfiCallException
import com.papo.sdk.generated.FfiCallPhase
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiVideoDestination
import com.papo.sdk.generated.FfiVideoKind
import com.papo.sdk.generated.FfiVoiceCapability
import com.papo.sdk.generated.defaultCallSettings
import com.papo.sdk.generated.ffiClientConfig
import java.io.File
import java.util.UUID
import java.util.zip.ZipFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Actual JNI, generated handles, native mailbox, ANativeWindow and OS ImageReader readback. */
@RunWith(AndroidJUnit4::class)
class NativeSurfaceBoundaryTest {
    @Test(timeout = 120000)
    fun oneNativeImagePreservesSurfaceAndCallAttemptOwnership() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val checks = mutableListOf<String>()
        var complete = false
        try {
            ZipFile(context.applicationInfo.sourceDir).use { archive ->
                val names = archive.entries().asSequence().map { it.name }.toList()
                assertTrue(names.any { it.endsWith("/libpapo_sdk_android.so") })
                assertFalse(names.any { it.endsWith("/libpapo_ffi.so") })
            }
            checks += "single_image_package"

            val bootstrapRoot = File(context.cacheDir, "native-bootstrap-${UUID.randomUUID()}")
            try {
                // Real production JNI initializes GStreamer and transfers native service ports
                // to the generated client constructor. No device is requested by local startup.
                val nativeClient =
                    NativeVideo.openClient(context, ffiClientConfig(bootstrapRoot.absolutePath))
                nativeClient.shutdown()
            } finally {
                withContext(NonCancellable + Dispatchers.IO) { bootstrapRoot.deleteRecursively() }
            }
            checks += "native_services_bootstrap"

            withProductionProof {
                val session = own(proof.login(FfiProofServer.PRIMARY))
                proof.waitOnline(session)
                val channel = proof.voiceChannel(FfiProofServer.PRIMARY)
                // Online does not yet mean this channel's voice permission is admitted; a join
                // that races it ends at once.
                withTimeout(10000) { awaitVoiceReadiness(session, channel) }
                val first = own(session.joinCall(channel, defaultCallSettings())) { it.leave() }
                awaitJoined(first)
                val surfaces = SurfaceOwners()
                try {
                    val firstReader = surfaces.reader()
                    val firstDestination =
                        surfaces.own(
                            NativeVideo.bind(
                                first,
                                firstReader.surface,
                                PUBLISHER,
                                FfiVideoKind.CAMERA,
                            )
                        )
                    assertTrue(NativeSurfaceProof.offer(firstDestination, bright = false))
                    assertGray(firstReader, bright = false)
                    checks += "native_surface_frame"

                    val secondReader = surfaces.reader()
                    val secondDestination =
                        surfaces.own(
                            NativeVideo.bind(
                                first,
                                secondReader.surface,
                                PUBLISHER,
                                FfiVideoKind.CAMERA,
                            )
                        )
                    assertNotEquals(firstDestination.id(), secondDestination.id())
                    assertTrue(NativeSurfaceProof.offer(secondDestination, bright = true))
                    assertGray(secondReader, bright = true)
                    firstDestination.release()
                    withTimeout(10000) { firstDestination.waitReleased() }
                    assertFalse(NativeSurfaceProof.offer(firstDestination, bright = true))
                    val closedBind = runCatching {
                        first.bindVideo(PUBLISHER, FfiVideoKind.CAMERA, firstDestination)
                    }
                    assertTrue(closedBind.exceptionOrNull() is FfiCallException.Closed)
                    // Detaching the old view must not unbind the replacement for the same target.
                    assertTrue(NativeSurfaceProof.offer(secondDestination, bright = false))
                    assertGray(secondReader, bright = false)
                    checks += "surface_replacement"

                    val next = own(session.joinCall(channel, defaultCallSettings())) { it.leave() }
                    awaitJoined(next)
                    assertNotEquals(first.attempt(), next.attempt())
                    assertTrue(first.snapshot().phase is FfiCallPhase.Ended)
                    // Check attempt fencing before explicit release changes this capability to
                    // Closed.
                    val staleBind = runCatching {
                        next.bindVideo(PUBLISHER, FfiVideoKind.CAMERA, secondDestination)
                    }
                    assertTrue(staleBind.exceptionOrNull() is FfiCallException.Ended)
                    assertTrue(
                        runCatching { first.setMuted(false) }.exceptionOrNull()
                            is FfiCallException.Ended
                    )
                    checks += "attempt_fencing"

                    val thirdReader = surfaces.reader()
                    val thirdDestination =
                        surfaces.own(
                            NativeVideo.bind(
                                next,
                                thirdReader.surface,
                                PUBLISHER,
                                FfiVideoKind.CAMERA,
                            )
                        )
                    assertTrue(NativeSurfaceProof.offer(thirdDestination, bright = true))
                    assertGray(thirdReader, bright = true)
                    secondDestination.release()
                    withTimeout(10000) { secondDestination.waitReleased() }
                    assertFalse(NativeSurfaceProof.offer(secondDestination, bright = false))
                    assertTrue(NativeSurfaceProof.offer(thirdDestination, bright = false))
                    assertGray(thirdReader, bright = false)
                    checks += "replacement_attempt_frame"
                } finally {
                    surfaces.retire()
                }
                checks += "actual_native_retirement"
            }
            complete = true
        } finally {
            val result =
                JSONObject()
                    .put("status", if (complete) "verified" else "incomplete")
                    .put("checks", JSONArray(checks))
                    .put("android_api", Build.VERSION.SDK_INT)
                    .put("supported_abis", JSONArray(Build.SUPPORTED_ABIS.toList()))
                    .put("native_image", "papo_sdk_android")
                    .put(
                        "scope",
                        "real JNI and Surface writer; generated SDK handles; fixed Rust NV12 sample; loopback signaling with fixture media port",
                    )
                    .put(
                        "not_proven",
                        JSONArray(
                            listOf(
                                "encoded SFU media transport",
                                "physical microphone and camera",
                                "Camera2 and MediaProjection",
                                "audio focus and foreground service",
                            )
                        ),
                    )
            withContext(NonCancellable + Dispatchers.IO) {
                File(context.filesDir, "sdk-native-proof.json").writeText(result.toString(2))
            }
        }
    }

    /** Waits for the session's own call view to admit voice in `channel`; never joins. */
    private suspend fun awaitVoiceReadiness(session: FfiSession, channel: String) {
        val observer = session.subscribeCalls()
        try {
            while (true) {
                val view = checkNotNull(observer.next()) { "call view closed before readiness" }
                try {
                    if (view.generation != session.generation()) continue
                    when (view.voiceAccess.firstOrNull { it.channelId == channel }?.capability) {
                        FfiVoiceCapability.ALLOWED -> return
                        FfiVoiceCapability.DENIED,
                        FfiVoiceCapability.NOT_VOICE_CHANNEL ->
                            error("fixture voice channel is not joinable")
                        FfiVoiceCapability.UNKNOWN,
                        null -> Unit
                    }
                } finally {
                    view.active?.close()
                    view.rooms.forEach { it.close() }
                }
            }
        } finally {
            observer.cancel()
            observer.close()
        }
    }

    private suspend fun awaitJoined(call: FfiCall) {
        val observation = call.subscribe()
        try {
            withTimeout(10000) {
                while (true) {
                    val state = checkNotNull(observation.next())
                    val phase = state.phase
                    check(phase !is FfiCallPhase.Ended) {
                        "fixture call ended before joining: ${(phase as FfiCallPhase.Ended).reason}"
                    }
                    if (state.phase == FfiCallPhase.Joined || state.phase == FfiCallPhase.Connected)
                        break
                }
            }
        } finally {
            observation.cancel()
            observation.close()
        }
    }

    /** Reads pixels from Android's own output image, never from an FFI byte/frame API. */
    private suspend fun assertGray(reader: ImageReader, bright: Boolean) {
        withTimeout(10000) {
            while (true) {
                val frame = reader.acquireLatestImage()
                if (frame == null) {
                    delay(5)
                    continue
                }
                try {
                    assertEquals(16, frame.width)
                    assertEquals(16, frame.height)
                    val plane = frame.planes.single()
                    assertTrue(plane.pixelStride >= 4)
                    val position = 8 * plane.rowStride + 8 * plane.pixelStride
                    val channels = (0..3).map { plane.buffer.get(position + it).toInt() and 255 }
                    assertEquals(255, channels[3])
                    assertTrue(channels.take(3).all { if (bright) it > 160 else it < 96 })
                    return@withTimeout
                } finally {
                    frame.close()
                }
            }
        }
    }

    private class SurfaceOwners {
        private val readers = mutableListOf<ImageReader>()
        private val destinations = mutableListOf<FfiVideoDestination>()

        fun reader(): ImageReader =
            ImageReader.newInstance(16, 16, PixelFormat.RGBA_8888, 2).also(readers::add)

        fun own(destination: FfiVideoDestination): FfiVideoDestination =
            destination.also(destinations::add)

        suspend fun retire() =
            withContext(NonCancellable + Dispatchers.IO) {
                var failure: Throwable? = null
                fun remember(caught: Throwable) {
                    if (failure == null) failure = caught else failure?.addSuppressed(caught)
                }
                for (destination in destinations) {
                    try {
                        destination.release()
                    } catch (caught: Throwable) {
                        remember(caught)
                    }
                }
                for (destination in destinations) {
                    try {
                        withTimeout(10000) { destination.waitReleased() }
                    } catch (caught: Throwable) {
                        remember(caught)
                    } finally {
                        try {
                            destination.close()
                        } catch (caught: Throwable) {
                            remember(caught)
                        }
                    }
                }
                for (reader in readers) {
                    try {
                        reader.close()
                    } catch (caught: Throwable) {
                        remember(caught)
                    }
                }
                failure?.let { throw it }
            }
    }

    private companion object {
        // Deterministic foreign member already seeded in the loopback profile.
        const val PUBLISHER = "40000000-0000-4000-8000-000000000000"
    }
}
