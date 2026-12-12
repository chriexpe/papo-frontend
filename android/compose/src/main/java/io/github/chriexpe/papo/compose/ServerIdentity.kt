package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.core.net.toUri
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiAdmittedServer
import com.papo.sdk.generated.FfiClient
import com.papo.sdk.generated.FfiMediaChange
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.generated.FfiServerMetadata
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.sdkObservation
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * What a server row shows: its name and, when it has one, its icon. `private` is discovery's answer
 * for a server nobody is signed in to: it needs its shared password before sign-in.
 */
internal data class ServerIdentity(
    val name: String,
    val icon: CachedImage?,
    val private: Boolean = false,
)

/**
 * The current session of one account, following the SDK's session map: none while it restores or is
 * signed out, the new one after it signs in again. Its generated wrapper is not closed from here:
 * observations opened on it may still be starting on another thread, and the wrapper's own cleaner
 * releases it after its last use. Subscriptions are retired by their flows.
 */
@Composable
internal fun rememberSession(client: FfiClient, shown: ShownServer?): FfiSession? {
    val account = shown?.account?.id
    val session by
        produceState<FfiSession?>(null, client, account) {
            if (account == null) {
                value = null
                return@produceState
            }
            val changes = client.observeSessionChanges()
            try {
                do {
                    val held = value
                    if (held == null || held.isClosed())
                        value = runCatching { client.session(account) }.getOrNull()
                } while (changes.nextOrEnd())
            } finally {
                changes.cancel()
            }
        }
    return session
}

/** The account's admitted server facts: initial image, then every change. */
internal fun FfiSession.serverMetadata(): Flow<FfiServerMetadata> =
    sdkObservation(
            open = { observeServerMetadata() },
            initial = { it.snapshot() },
            next = { it.next() },
            cancel = { it.cancel() },
        )
        .endQuietly()

@Composable
internal fun FfiSession.admittedServer(): FfiAdmittedServer? {
    val metadata by
        remember(this) { serverMetadata() }.collectAsStateWithLifecycle(initialValue = null)
    return metadata?.server
}

/**
 * A signed-in account names its server from the SDK's admitted (cached) facts. A server nobody is
 * signed in to is named by its public discovery answer. Until either answers, the address stands.
 */
@Composable
internal fun rememberServerIdentity(client: FfiClient, shown: ShownServer): ServerIdentity {
    val session = rememberSession(client, shown)
    val admitted = session?.admittedServer()
    val discovered =
        rememberOnce(client, shown.server.address, shown.account == null) {
            if (shown.account == null) client.discover(shown.server.address) else null
        }
    val fallback = addressLabel(shown.server.address)
    // A replaced icon of the same format keeps its words, so the session's icon identity (its
    // own number and the SDK's change notices) is part of them.
    val iconIdentity = session?.let { iconIdentityOf(it).current }
    return remember(session, admitted, discovered, shown.server.id, iconIdentity) {
        when {
            session != null && admitted != null ->
                ServerIdentity(
                    admitted.name?.takeIf { it.isNotBlank() } ?: fallback,
                    admitted.iconFormat?.let {
                        CachedImage(
                            "${shown.server.id}/server-icon/${admitted.id}/$it/$iconIdentity"
                        ) {
                            session.imageBytes(FfiMediaSource.ServerIcon)
                        }
                    },
                )
            discovered != null ->
                ServerIdentity(
                    discovered.name?.takeIf { it.isNotBlank() } ?: fallback,
                    discovered.icon
                        ?.bytes
                        ?.takeIf { it.isNotEmpty() }
                        ?.let { bytes ->
                            CachedImage(
                                "${shown.server.id}/discovered-icon/${bytes.contentHashCode()}"
                            ) {
                                bytes
                            }
                        },
                    private = !discovered.public,
                )
            else -> ServerIdentity(fallback, null)
        }
    }
}

/**
 * One session's server-icon identity in the decoded-picture cache, shared by every screen that
 * shows the icon so the cache keeps serving it: a number of its own (a later session never meets a
 * picture decoded under an earlier one's), then one more each time the SDK says the icon changed or
 * every picture is to be read again. Followed from first use until the session ends.
 */
private class ServerIconIdentity(val session: FfiSession) {
    private val incarnation = PictureIncarnations.next()
    private var changes by mutableIntStateOf(0)

    val current: String
        get() = "$incarnation.$changes"

    init {
        iconWork.launch { session.serverIconChanges().collect { changes += 1 } }
    }
}

private val iconWork = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

// By account, since every screen lifts its own wrapper of the same session; an entry is replaced
// once its session has closed (signed out, signed in again). Main thread only.
private val iconIdentities = mutableMapOf<FfiAccountId, ServerIconIdentity>()

private fun iconIdentityOf(session: FfiSession): ServerIconIdentity {
    val account = session.account()
    val held = iconIdentities[account]
    if (held != null && !held.session.isClosed()) return held
    return ServerIconIdentity(session).also { iconIdentities[account] = it }
}

/** Each time this account's server icon changed, or every picture is to be read again. */
private fun FfiSession.serverIconChanges(): Flow<Unit> =
    sdkObservation(
            open = { subscribeMediaChanges() },
            next = { it.next() },
            cancel = { it.cancel() },
        )
        .endQuietly()
        .filter { change ->
            change is FfiMediaChange.Reset ||
                change is FfiMediaChange.Source && change.source is FfiMediaSource.ServerIcon
        }
        .map {}

/** A server's host, standing in for its name until the server answers. */
internal fun addressLabel(address: String): String =
    runCatching { address.toUri().host }.getOrNull()?.takeIf { it.isNotBlank() } ?: address

/** Images larger than this are not pictures a row or avatar can show. */
private const val IMAGE_LIMIT_BYTES = 16L * 1024 * 1024

/** Reads one SDK-authorized image representation in full, releasing the SDK read on return. */
internal suspend fun FfiSession.imageBytes(source: FfiMediaSource): ByteArray =
    withContext(Dispatchers.IO) {
        val media = mediaFetch(source)
        try {
            val length = media.info().lengthBytes
            require(length <= IMAGE_LIMIT_BYTES.toULong()) { "image too large" }
            val bytes = ByteArray(length.toInt())
            var offset = 0
            while (offset < bytes.size) {
                val chunk =
                    media.read(
                        offset.toULong(),
                        minOf(READ_CHUNK_BYTES, bytes.size - offset).toUInt(),
                    )
                if (chunk.isEmpty()) break
                chunk.copyInto(bytes, offset)
                offset += chunk.size
            }
            if (offset == bytes.size) bytes else bytes.copyOf(offset)
        } finally {
            media.release()
            media.close()
        }
    }

private const val READ_CHUNK_BYTES = 256 * 1024

/**
 * Ends an observation when the SDK closes it (sign-out, removal, shutdown) instead of failing the
 * composition that shows it; the screen keeps its last value. Cancellation still propagates.
 */
internal fun <T> Flow<T>.endQuietly(): Flow<T> = catch { failure ->
    if (failure is CancellationException || failure !is Exception) throw failure
}
