package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.compose.ui.graphics.Color
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.SdkList
import com.papo.sdk.asListEdit
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation

/** Applies the shared member publication directly; this is observable drawing storage. */
@Composable
internal fun rememberSdkMembers(session: FfiSession): List<FfiMemberItem> {
    val rows = remember(session) { SdkList<FfiMemberItem>() }
    val lifecycle = LocalLifecycleOwner.current
    DisposableEffect(session, lifecycle) {
        val job =
            sdkObservation(
                    open = { session.observeMembers() },
                    initial = { listOf<FfiMemberDiff>(FfiMemberDiff.Reset(it.snapshot().items)) },
                    next = { it.next()?.diffs },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(lifecycle, onFailure = { rows.reset(emptyList()) }) {
                    rows.apply(it, FfiMemberDiff::asListEdit)
                }
        onDispose { job.cancel() }
    }
    return rows.items
}

internal fun FfiMemberItem.displayName(): String =
    nickname?.takeIf { it.isNotBlank() }
        ?: username?.takeIf { it.isNotBlank() }
        ?: ui(R.string.unknown)

internal fun FfiRgb.color(): Color = Color(red.toInt(), green.toInt(), blue.toInt())
