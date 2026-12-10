package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.SdkList
import com.papo.sdk.asListEdit
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation

@Composable
internal fun rememberSdkPersonActivity(session: FfiSession, id: String): FfiPersonActivity? {
    var value by remember(session, id) { mutableStateOf<FfiPersonActivity?>(null) }
    val owner = LocalLifecycleOwner.current
    DisposableEffect(session, id, owner) {
        val job =
            sdkObservation(
                    open = { session.observeActivity() },
                    initial = { it.snapshot() },
                    next = { it.next() },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(owner, onFailure = { value = null }) { snapshot ->
                    snapshot.use { value = it.view(listOf(id)).people.firstOrNull() }
                }
        onDispose { job.cancel() }
    }
    return value
}

@Composable
internal fun rememberSdkProfiles(session: FfiSession): List<FfiProfileItem> {
    val rows = remember(session) { SdkList<FfiProfileItem>() }
    val owner = LocalLifecycleOwner.current
    DisposableEffect(session, owner) {
        val job =
            sdkObservation(
                    open = { session.observeProfiles() },
                    next = { it.next() },
                    cancel = { it.cancel() },
                    initial = {
                        val first = it.snapshot()
                        FfiProfileUpdate(
                            first.version,
                            first.generation,
                            listOf(FfiProfileDiff.Reset(first.items)),
                        )
                    },
                )
                .collectWhileActive(owner, onFailure = { rows.reset(emptyList()) }) {
                    rows.apply(it.diffs) { diff -> diff.asListEdit() }
                }
        onDispose { job.cancel() }
    }
    return rows.items
}

@Composable
internal fun rememberSdkBlocks(session: FfiSession): List<FfiMemberItem> {
    val rows = remember(session) { SdkList<FfiMemberItem>() }
    val owner = LocalLifecycleOwner.current
    DisposableEffect(session, owner) {
        val job =
            sdkObservation(
                    open = { session.observeBlocks() },
                    next = { it.next() },
                    cancel = { it.cancel() },
                    initial = {
                        val first = it.snapshot()
                        FfiMemberUpdate(
                            first.version,
                            first.generation,
                            listOf(FfiMemberDiff.Reset(first.items)),
                        )
                    },
                )
                .collectWhileActive(owner, onFailure = { rows.reset(emptyList()) }) {
                    rows.apply(it.diffs) { diff -> diff.asListEdit() }
                }
        onDispose { job.cancel() }
    }
    return rows.items
}

@Composable
internal fun rememberSdkAccountCapabilities(session: FfiSession): FfiAccountCapabilityView? {
    var value by remember(session) { mutableStateOf<FfiAccountCapabilityView?>(null) }
    val owner = LocalLifecycleOwner.current
    DisposableEffect(session, owner) {
        val job =
            sdkObservation(
                    open = { session.observeAccountCapabilities() },
                    initial = { it.snapshot() },
                    next = { it.next() },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(owner, onFailure = { value = null }) { value = it }
        onDispose { job.cancel() }
    }
    return value
}

@Composable
internal fun rememberSdkServerMetadata(session: FfiSession): FfiAdmittedServer? {
    var value by remember(session) { mutableStateOf<FfiAdmittedServer?>(null) }
    val owner = LocalLifecycleOwner.current
    DisposableEffect(session, owner) {
        val job =
            sdkObservation(
                    open = { session.observeServerMetadata() },
                    initial = { it.snapshot() },
                    next = { it.next() },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(owner, onFailure = { value = null }) { value = it.server }
        onDispose { job.cancel() }
    }
    return value
}
