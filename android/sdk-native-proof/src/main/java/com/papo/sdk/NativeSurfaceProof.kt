package com.papo.sdk

import com.papo.sdk.generated.FfiConverterTypeFfiVideoDestination
import com.papo.sdk.generated.FfiVideoDestination
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Explicit fixture-only input. The fixed decoded sample and real Surface writer stay in Rust. */
internal object NativeSurfaceProof {
    suspend fun offer(destination: FfiVideoDestination, bright: Boolean): Boolean =
        withContext(Dispatchers.IO) {
            destination.callWithHandle { cloned ->
                try {
                    nativeOffer(cloned, bright)
                } catch (failure: UnsatisfiedLinkError) {
                    // JVM linking failed before JNI could consume this owned generated clone.
                    FfiConverterTypeFfiVideoDestination.lift(cloned).close()
                    throw failure
                }
            }
        }

    @JvmStatic private external fun nativeOffer(destinationHandle: Long, bright: Boolean): Boolean
}
