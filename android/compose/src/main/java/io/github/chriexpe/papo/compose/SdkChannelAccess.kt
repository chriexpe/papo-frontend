package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** One authoritative access read and this page's native submission state. */
private class ChannelAccessRequests(
    private val owner: SdkSessionOwner,
    private val channel: String,
) : ViewModel(owner.childScope()) {
    var rules by mutableStateOf<List<FfiChannelPermissionEntry>?>(null)
        private set

    var loading by mutableStateOf(false)
        private set

    var busy by mutableStateOf(false)
        private set

    var unknown by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    var notice by mutableStateOf<String?>(null)
        private set

    init {
        load()
    }

    fun consumeNotice() {
        notice = null
    }

    fun load() {
        if (loading || busy || owner.isRetiring) return
        loading = true
        error = ""
        viewModelScope.launch {
            try {
                rules =
                    owner.session.operations().use { operations ->
                        operations.channelPermissions(channel).readAdministration {
                            (it as? FfiOperationValue.ChannelPermissions)?.value?.permissions
                                ?: throw FfiOperationException.InvalidData()
                        }
                    }
                if (unknown) error = ui(R.string.sdk_settings_outcome_unknown)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                rules = null
                error = administrationReadFailureMessage(failure)
            } finally {
                loading = false
            }
        }
    }

    fun save(role: String, access: NativeChannelAccessDisplay, acknowledged: () -> Unit) =
        mutate(ui(R.string.channel_access_saved), acknowledged) {
            it.updateChannelPermissions(
                channel,
                role,
                FfiUpdateChannelPermissionsRequest(
                    FfiChannelPermissions(
                        access.read,
                        access.send,
                        access.deleteMessages,
                        access.connectVoice,
                    )
                ),
            )
        }

    fun remove(role: String, acknowledged: () -> Unit) =
        mutate(ui(R.string.role_rule_removed), acknowledged) { it.removeChannelRole(channel, role) }

    private fun mutate(
        message: String,
        acknowledged: () -> Unit,
        request: suspend (FfiOperations) -> FfiOperationResult,
    ) {
        if (busy || loading || unknown || owner.isRetiring) return
        busy = true
        error = ""
        viewModelScope.launch {
            var accepted = false
            try {
                val result = owner.session.operations().use { request(it) }
                val warning =
                    result.acceptAdministration({
                        accepted = true
                        acknowledged()
                    }) {
                        busy = false
                        load()
                    }
                notice = if (warning) administrationSavedWarning() else message
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (accepted) notice = administrationSavedWarning()
                else {
                    unknown = failure is FfiOperationException.Unknown
                    error = operationFailureMessage(failure)
                }
            } finally {
                busy = false
            }
        }
    }
}

@Composable
internal fun SdkChannelAccess(
    owner: SdkSessionOwner,
    roles: SdkPeopleRows<FfiRoleLabel>,
    channelId: String,
) {
    val state =
        rememberSdkAdminPage(owner, "channel-access/$channelId") {
            ChannelAccessRequests(owner, channelId)
        }
    val rules =
        remember(state.rules) {
            state.rules
                ?.map { rule ->
                    val access = rule.permissions
                    val id = rule.roleId
                    if (
                        id == null ||
                            access?.readChannel == null ||
                            access.sendMessages == null ||
                            access.deleteMessages == null ||
                            access.connectVoice == null
                    )
                        null
                    else
                        NativeChannelRuleDisplay(
                            id,
                            rule.roleName.orEmpty(),
                            NativeChannelAccessDisplay(
                                access.readChannel!!,
                                access.sendMessages!!,
                                access.deleteMessages!!,
                                access.connectVoice!!,
                            ),
                        )
                }
                ?.let { values -> if (values.any { it == null }) null else values.filterNotNull() }
        }
    val error =
        state.error.ifBlank {
            if (state.rules != null && rules == null) ui(R.string.couldn_t_load_server_settings)
            else roles.failure?.let(::operationFailureMessage).orEmpty()
        }
    val display =
        sdkAdministrationStatus(
            state.busy,
            state.loading,
            error,
            !state.unknown && !state.loading && roles.available && rules != null,
            { state.notice },
            state::consumeNotice,
            state::load,
        )
    NativeChannelAccessAdministration(
        roles =
            remember(roles.version, roles.available) {
                roles.items.map { NativeAdministrationRoleDisplay(it.id, it.name.orEmpty()) }
            },
        ui = display,
        rules = rules,
        loading = state.loading,
        error = error,
        onRefresh = state::load,
        onRemove = state::remove,
        onSave = state::save,
    )
}
