package com.papo.sdk

import android.content.Context
import android.view.Surface
import com.papo.sdk.generated.FfiCall
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.FfiClientConfig
import com.papo.sdk.generated.FfiConverterTypeFfiCall
import com.papo.sdk.generated.FfiConverterTypeFfiNativeServices
import com.papo.sdk.generated.FfiConverterTypeFfiVideoDestination
import com.papo.sdk.generated.FfiNativeServices
import com.papo.sdk.generated.FfiVideoDestination
import com.papo.sdk.generated.FfiVideoKind
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

/**
 * Narrow JNI ownership bridge in the same final image as generated SDK bindings and papo-call.
 * Pixel buffers never cross UniFFI. Android surfaces, permissions, audio focus and UI remain
 * native.
 */
object NativeVideo {
    private val nativeLibrary by lazy {
        System.loadLibrary("papo_sdk_android")
    }

    /** Creates the real SDK with one shared native call/recorder factory. Local readiness only. */
    suspend fun openClient(context: Context, config: FfiClientConfig): AndroidSdkClient {
        var services: FfiNativeServices? = null
        try {
            withContext(Dispatchers.IO) {
                nativeLibrary
                nativeInitialize()
                services = FfiConverterTypeFfiNativeServices.lift(nativeServices())
            }
            currentCoroutineContext().ensureActive()
            return AndroidSdkClient.open(context, config) { settings, store ->
                FfiClient.openWithNative(settings, store, checkNotNull(services))
            }
        } finally {
            // This wrapper only holds unopened configuration ports. Closing it is synchronous;
            // suspending here could discard an already returned client on prompt cancellation.
            services?.close()
        }
    }

    /**
     * Binds a real Surface to this exact call attempt and publisher. The caller owns the Surface;
     * the returned destination owns its native window reference and must be released on detach.
     */
    suspend fun bind(
        call: FfiCall,
        surface: Surface,
        userId: String,
        kind: FfiVideoKind,
    ): FfiVideoDestination {
        var destination: FfiVideoDestination? = null
        try {
            withContext(Dispatchers.IO) {
                nativeLibrary
                // UniFFI 0.32.2's generated call guard makes the clone indivisible from close.
                // JNI consumes that owned clone before validating any other input. If JVM symbol
                // resolution fails before entering JNI, recover and free only that unused clone.
                val handle = call.callWithHandle { cloned ->
                    try {
                        nativeCreateDestination(
                            cloned,
                            surface,
                            userId,
                            kind == FfiVideoKind.SCREEN,
                        )
                    } catch (failure: UnsatisfiedLinkError) {
                        FfiConverterTypeFfiCall.lift(cloned).close()
                        throw failure
                    }
                }
                destination = FfiConverterTypeFfiVideoDestination.lift(handle)
                call.bindVideo(userId, kind, checkNotNull(destination))
            }
            currentCoroutineContext().ensureActive()
            return checkNotNull(destination)
        } catch (failure: Throwable) {
            destination?.let { release(it) }
            throw failure
        }
    }

    /**
     * Revokes only this Surface and waits for actual native window release. An old view's detach
     * cannot unbind a newer destination for the same publisher. A noncooperative native writer
     * keeps this await pending; cancellation/deadlines are never reported as successful native
     * drain.
     */
    suspend fun release(destination: FfiVideoDestination) {
        withContext(NonCancellable + Dispatchers.IO) {
            destination.release()
            try {
                destination.waitReleased()
            } finally {
                destination.close()
            }
        }
    }

    @JvmStatic private external fun nativeInitialize()

    @JvmStatic private external fun nativeServices(): Long

    @JvmStatic
    private external fun nativeCreateDestination(
        callHandle: Long,
        surface: Surface,
        userId: String,
        screen: Boolean,
    ): Long
}
