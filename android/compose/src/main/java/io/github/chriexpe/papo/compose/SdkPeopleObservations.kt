package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.compose.runtime.snapshots.Snapshot
import com.papo.sdk.SdkList
import com.papo.sdk.SdkListEdit
import com.papo.sdk.asListEdit
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation

/** Observable drawing storage for one SDK list. The SDK supplies identities, order and stamps. */
@Stable
internal class SdkPeopleRows<Item> {
    private val rows = SdkList<Item>()
    val items: List<Item>
        get() = rows.items

    var version by mutableStateOf(0uL)
        private set

    var generation by mutableStateOf(0uL)
        private set

    var available by mutableStateOf(false)
        private set

    var failure by mutableStateOf<Exception?>(null)
        private set

    fun <Diff> apply(
        version: ULong,
        generation: ULong,
        diffs: List<Diff>,
        decode: (Diff) -> SdkListEdit<Item>,
    ) {
        Snapshot.withMutableSnapshot {
            rows.apply(diffs, decode)
            this.version = version
            this.generation = generation
            available = true
            failure = null
        }
    }

    fun failed(cause: Exception) {
        Snapshot.withMutableSnapshot {
            available = false
            failure = cause
        }
    }
}

/** Lifetime-bound incremental members; opening this observer does not fetch profiles. */
@Composable
internal fun rememberSdkMembers(owner: SdkSessionOwner): SdkPeopleRows<FfiMemberItem> {
    val rows = remember(owner) { SdkPeopleRows<FfiMemberItem>() }
    val source =
        remember(owner) {
            sdkObservation(
                open = { owner.session.observeMembers() },
                initial = {
                    val initial = it.snapshot()
                    FfiMemberUpdate(
                        initial.version,
                        initial.generation,
                        listOf(FfiMemberDiff.Reset(initial.items)),
                    )
                },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        }
    SdkSessionObservation(owner, source, onFailure = rows::failed) { update ->
        rows.apply(update.version, update.generation, update.diffs) { it.asListEdit() }
    }
    return rows
}

/** Lifetime-bound incremental profiles; opening this observer does not fetch profiles. */
@Composable
internal fun rememberSdkProfiles(owner: SdkSessionOwner): SdkPeopleRows<FfiProfileItem> {
    val rows = remember(owner) { SdkPeopleRows<FfiProfileItem>() }
    val source =
        remember(owner) {
            sdkObservation(
                open = { owner.session.observeProfiles() },
                initial = {
                    val initial = it.snapshot()
                    FfiProfileUpdate(
                        initial.version,
                        initial.generation,
                        listOf(FfiProfileDiff.Reset(initial.items)),
                    )
                },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        }
    SdkSessionObservation(owner, source, onFailure = rows::failed) { update ->
        rows.apply(update.version, update.generation, update.diffs) { it.asListEdit() }
    }
    return rows
}

/** Lifetime-bound incremental blocks; opening this observer does not fetch profiles. */
@Composable
internal fun rememberSdkBlocks(owner: SdkSessionOwner): SdkPeopleRows<FfiMemberItem> {
    val rows = remember(owner) { SdkPeopleRows<FfiMemberItem>() }
    val source =
        remember(owner) {
            sdkObservation(
                open = { owner.session.observeBlocks() },
                initial = {
                    val initial = it.snapshot()
                    FfiMemberUpdate(
                        initial.version,
                        initial.generation,
                        listOf(FfiMemberDiff.Reset(initial.items)),
                    )
                },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        }
    SdkSessionObservation(owner, source, onFailure = rows::failed) { update ->
        rows.apply(update.version, update.generation, update.diffs) { it.asListEdit() }
    }
    return rows
}

/** Lifetime-bound incremental roles; opening this observer does not fetch profiles. */
@Composable
internal fun rememberSdkRoles(owner: SdkSessionOwner): SdkPeopleRows<FfiRoleLabel> {
    val rows = remember(owner) { SdkPeopleRows<FfiRoleLabel>() }
    val source =
        remember(owner) {
            sdkObservation(
                open = { owner.session.observeRoles() },
                initial = {
                    val initial = it.snapshot()
                    FfiRoleUpdate(
                        initial.version,
                        initial.generation,
                        listOf(FfiRoleDiff.Reset(initial.items)),
                    )
                },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        }
    SdkSessionObservation(owner, source, onFailure = rows::failed) { update ->
        rows.apply(update.version, update.generation, update.diffs) { it.asListEdit() }
    }
    return rows
}

/** A mounted list holds one immutable SDK activity image and projects only its visible IDs. */
@Composable
internal fun rememberSdkPeopleActivity(
    owner: SdkSessionOwner,
    ids: List<String>,
    onFailure: (Exception) -> Unit = {},
): List<FfiPersonActivity> {
    var current by remember(owner) { mutableStateOf<FfiActivitySnapshot?>(null) }
    val source =
        remember(owner) {
            sdkObservation(
                open = { owner.session.observeActivity() },
                initial = { it.snapshot() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        }
    SdkSessionObservation(
        owner,
        source,
        onFailure = {
            current?.close()
            current = null
            onFailure(it)
        },
    ) { next ->
        val previous = current
        current = next
        if (previous !== next) previous?.close()
    }
    DisposableEffect(owner) {
        onDispose {
            current?.close()
            current = null
        }
    }
    return remember(current, ids) { current?.view(ids)?.people.orEmpty() }
}

/** Presence is projected only for this displayed person, with unknown retained as absence. */
@Composable
internal fun rememberSdkPersonActivity(
    owner: SdkSessionOwner,
    id: String,
    onFailure: (Exception) -> Unit = {},
): FfiPersonActivity? {
    var value by remember(owner, id) { mutableStateOf<FfiPersonActivity?>(null) }
    val source =
        remember(owner, id) {
            sdkObservation(
                open = { owner.session.observeActivity() },
                initial = { it.snapshot() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        }
    SdkSessionObservation(
        owner,
        source,
        onFailure = {
            value = null
            onFailure(it)
        },
    ) { snapshot ->
        snapshot.use { value = it.view(listOf(id)).people.firstOrNull() }
    }
    return value
}

/** Capabilities are shared SDK evidence; Android does not derive a permission mask. */
@Composable
internal fun rememberSdkAccountCapabilities(
    owner: SdkSessionOwner,
    onFailure: (Exception) -> Unit = {},
): FfiAccountCapabilityView? {
    var value by remember(owner) { mutableStateOf<FfiAccountCapabilityView?>(null) }
    val source =
        remember(owner) {
            sdkObservation(
                open = { owner.session.observeAccountCapabilities() },
                initial = { it.snapshot() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        }
    SdkSessionObservation(
        owner,
        source,
        onFailure = {
            value = null
            onFailure(it)
        },
    ) {
        value = it
    }
    return value
}
