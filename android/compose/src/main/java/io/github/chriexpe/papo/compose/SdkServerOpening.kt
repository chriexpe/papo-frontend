package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.ServerListState
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * Native address-entry lifetime. The SDK owns validation, probing, persistence and empty removal.
 */
internal class SdkServerOpening(private val client: FfiClient, private val scope: CoroutineScope) {
    var adding by mutableStateOf(false)
        private set

    var opening by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
    var discovery by mutableStateOf<FfiAddedServer?>(null)
        private set

    var setup by mutableStateOf<Pair<String, FfiServerSetup>?>(null)
        private set

    private val writes = Mutex()
    private var intent = 0L
    private var closed = false
    private var addedWithoutAccount: String? = null

    fun show() {
        adding = true
        error = ""
    }

    fun dismiss() {
        intent++
        opening = false
        adding = false
    }

    fun clearSetup() {
        val previous = setup
        setup = null
        previous?.second?.release()
        previous?.second?.close()
    }

    fun submit(
        address: String,
        registry: ServerListState,
        onSelected: (FfiSavedServer) -> Unit,
        onAdded: (FfiSavedServer, ULong) -> Unit,
    ) {
        if (opening || closed) return
        val request = ++intent
        opening = true
        error = ""
        scope.launch {
            try {
                writes.withLock {
                    if (request != intent || closed) return@withLock
                    withContext(NonCancellable) {
                        val id = canonicalServerAddress(address).id
                        val previous = addedWithoutAccount
                        if (previous != null && previous != id) {
                            // Desktop orders abandoned-entry cleanup before the next address probe.
                            client.removeServerIfEmpty(previous)
                            if (addedWithoutAccount == previous) addedWithoutAccount = null
                        }
                        if (request != intent || closed) return@withContext
                        val saved = registry.servers.items.firstOrNull { it.id == id }
                        if (saved != null) {
                            clearSetup()
                            onSelected(saved)
                            adding = false
                            return@withContext
                        }
                        val added = client.addServer(address, unixMicrosNow())
                        if (request != intent || closed) {
                            client.removeServerIfEmpty(added.id)
                            return@withContext
                        }
                        addedWithoutAccount = added.id
                        discovery = added
                        // Use the SDK's committed row and sequence, never synthesize a registry
                        // row.
                        val observation = client.observeServers()
                        try {
                            val snapshot = observation.snapshot()
                            val row = snapshot.servers.firstOrNull { it.id == added.id }
                            if (row != null) {
                                clearSetup()
                                onAdded(row, snapshot.version)
                                adding = false
                            } else error = ui(R.string.account_changed)
                        } finally {
                            observation.cancel()
                            observation.close()
                        }
                    }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: FfiDiscoveryException.Failed) {
                if (request == intent && !closed) {
                    if (failure.classification == FfiDiscoveryFailure.NOT_SET_UP) {
                        try {
                            var original: FfiServerSetup? = null
                            try {
                                withContext(NonCancellable) {
                                    val prepared = client.prepareServerSetup(address)
                                    original = prepared
                                    if (request == intent && !closed) {
                                        clearSetup()
                                        setup = address to prepared
                                        original = null
                                        adding = false
                                    }
                                }
                            } finally {
                                original?.release()
                                original?.close()
                            }
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (setupFailure: Exception) {
                            if (request == intent) error = accountFailureMessage(setupFailure)
                        }
                    } else error = accountFailureMessage(failure)
                }
            } catch (failure: Exception) {
                if (request == intent && !closed) error = accountFailureMessage(failure)
            } finally {
                if (request == intent) opening = false
            }
        }
    }

    fun accountSaved() {
        addedWithoutAccount = null
    }

    /** Desktop uses the same SDK atomic guard when an initial entry is abandoned. */
    fun abandon() {
        dismiss()
        clearSetup()
        val id = addedWithoutAccount ?: return
        addedWithoutAccount = null
        CoroutineScope(Dispatchers.Main.immediate).launch {
            try {
                writes.withLock { withContext(NonCancellable) { client.removeServerIfEmpty(id) } }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (!closed) error = accountFailureMessage(failure)
            }
        }
    }

    fun close() {
        closed = true
        abandon()
    }
}
