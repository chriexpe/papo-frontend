package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Native list loading and per-button submission status; shared resources remain the block list. */
private class BlockedPeopleRequests(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    var loading by mutableStateOf(false)
        private set

    var loaded by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    var pending by mutableStateOf<Set<String>>(emptySet())
        private set

    var uncertain by mutableStateOf<Set<String>>(emptySet())
        private set

    init {
        reload()
    }

    fun reload() {
        if (loading || owner.isRetiring) return
        loading = true
        error = ""
        viewModelScope.launch {
            try {
                val result =
                    owner.session.operations().use { it.refreshMetadata(FfiMetadataScope.Social) }
                result.context.use { it.validate() }
                if (
                    result.status is FfiRefreshStatus.Warning ||
                        result.status == FfiRefreshStatus.Unsupported
                )
                    throw FfiException.Unavailable()
                loaded = true
                if (uncertain.isNotEmpty()) error = ui(R.string.sdk_settings_outcome_unknown)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                error = operationFailureMessage(failure)
            } finally {
                loading = false
            }
        }
    }

    fun unblock(id: String) {
        if (id in pending || id in uncertain || owner.isRetiring) return
        pending = pending + id
        error = ""
        viewModelScope.launch {
            var saved = false
            try {
                val result = owner.session.operations().use { it.unblockUser(id) }
                result.context.use {
                    if (result.kind != FfiOperationResultKind.ACKNOWLEDGED)
                        throw FfiOperationException.InvalidData()
                    saved = true
                    it.validate()
                    if (
                        result.refresh is FfiRefreshStatus.Warning ||
                            result.refresh == FfiRefreshStatus.Unsupported
                    )
                        error = ui(R.string.sdk_social_saved_refresh_failed)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (saved) error = ui(R.string.sdk_social_saved_refresh_failed)
                else {
                    if (failure is FfiOperationException.Unknown) uncertain = uncertain + id
                    error = operationFailureMessage(failure)
                }
            } finally {
                pending = pending - id
            }
        }
    }
}

@Composable
internal fun SdkBlockedPeopleSettings(owner: SdkSessionOwner, serverName: String) {
    val people = rememberSdkBlocks(owner)
    val factory =
        remember(owner) {
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T =
                    BlockedPeopleRequests(owner) as T
            }
        }
    val state = viewModel<BlockedPeopleRequests>(owner, "sdk-blocked-people", factory)
    val displayed =
        remember(owner, people.version) {
            people.items.map {
                NativeBlockedPerson(
                    it.id,
                    displayName(it.nickname, it.username) ?: ui(R.string.unknown),
                    it.username.orEmpty(),
                )
            }
        }
    NativeBlockedPeopleSettings(
        account = owner,
        serverName = serverName,
        people = displayed,
        loading = state.loading || (!state.loaded && state.error.isBlank()),
        error = state.error.ifBlank { people.failure?.let(::operationFailureMessage).orEmpty() },
        pending =
            state.pending +
                state.uncertain +
                if (people.available) emptySet() else displayed.map { it.id }.toSet(),
        onRetry = state::reload,
        onUnblock = state::unblock,
        avatar = { id, name -> SdkUserAvatar(owner, id, name) },
    )
}
