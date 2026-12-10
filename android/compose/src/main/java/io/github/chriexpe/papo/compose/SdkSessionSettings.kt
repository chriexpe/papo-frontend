package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.FfiException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Native session-list form lifetime; the exact SDK auth service owns requests and revocation. */
internal class SdkSessionSettingsState(owner: SdkSessionOwner) : ViewModel(owner.childScope()) {
    val session = owner.session
    private val auth = session.auth()
    var rows by mutableStateOf<List<ConnectedSessionRow>?>(null)
        private set

    var busy by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    var notice by mutableStateOf<String?>(null)
        private set

    var unsettledId by mutableStateOf<String?>(null)
        private set

    init {
        reload()
    }

    fun consumeNotice() {
        notice = null
    }

    fun reload() {
        if (busy) return
        busy = true
        viewModelScope.launch {
            try {
                read()
                error = if (unsettledId == null) "" else ui(R.string.sdk_session_end_unconfirmed)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = ui(R.string.couldn_t_load_sessions)
            } finally {
                busy = false
            }
        }
    }

    private suspend fun read() {
        val result = auth.connectedDevices()
        if (session.isClosed()) throw FfiException.Closed()
        if (result.generation != session.generation()) throw FfiException.Superseded()
        val devices = result.devices ?: throw FfiException.Unavailable()
        rows = devices.map {
            ConnectedSessionRow(it.id, it.createdAt.orEmpty(), it.expiresAt.orEmpty())
        }
        // An explicit fresh list can establish absence, but cannot manufacture a mutation ACK.
        if (unsettledId != null && devices.none { it.id == unsettledId }) unsettledId = null
    }

    fun end(id: String) {
        if (busy || unsettledId == id) return
        busy = true
        error = ""
        unsettledId = id
        viewModelScope.launch {
            try {
                val dropped = auth.dropConnection(id)
                if (dropped == null) {
                    error = ui(R.string.sdk_session_end_unconfirmed)
                    return@launch
                }
                unsettledId = null
                rows = rows?.filterNot { it.id == id }
                notice = ui(R.string.session_ended)
                try {
                    read()
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    error = ui(R.string.sdk_session_ended_refresh_failed)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = ui(R.string.sdk_session_end_unconfirmed)
            } finally {
                busy = false
            }
        }
    }

    override fun onCleared() {
        auth.close()
    }
}

/**
 * The account route supplies its native ViewModel owner; a replacement session gets a new owner.
 */
@Composable
internal fun SdkSessionSettings(
    owner: SdkSessionOwner,
    serverName: String,
    feedback: (String) -> Unit,
) {
    val factory =
        remember(owner) {
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T =
                    SdkSessionSettingsState(owner) as T
            }
        }
    val state =
        viewModel<SdkSessionSettingsState>(
            viewModelStoreOwner = owner,
            key = "sdk-connected-sessions",
            factory = factory,
        )
    require(state.session === owner.session)
    val showFeedback by rememberUpdatedState(feedback)
    LaunchedEffect(state, state.notice) {
        state.notice?.let {
            state.consumeNotice()
            showFeedback(it)
        }
    }
    ConnectedSessionSettings(
        serverName,
        state.rows,
        state.busy,
        state.error,
        state::reload,
        state::end,
        canEnd = { it != state.unsettledId },
    )
}
