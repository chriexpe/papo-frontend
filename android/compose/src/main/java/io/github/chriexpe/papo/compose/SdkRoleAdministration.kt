package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Full role definitions are a focused administration read; no permission bit is invented. */
internal class SdkRoleAdministrationState(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    var roles by mutableStateOf<List<NativeAdministrationRoleDisplay>?>(null)
        private set

    var busy by mutableStateOf(false)
        private set

    var loading by mutableStateOf(false)
        private set

    var unknown by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    var notice by mutableStateOf<String?>(null)
        private set

    init {
        refresh()
    }

    fun consumeNotice() {
        notice = null
    }

    fun refresh() {
        if (loading || busy || owner.isRetiring) return
        loading = true
        error = ""
        viewModelScope.launch {
            try {
                roles =
                    owner.session.operations().use { operations ->
                        operations.roles().readAdministration { value ->
                            val definitions =
                                (value as? FfiOperationValue.Roles)?.value?.roles
                                    ?: throw FfiOperationException.InvalidData()
                            definitions.map { role ->
                                NativeAdministrationRoleDisplay(
                                    role.id ?: throw FfiOperationException.InvalidData(),
                                    role.name ?: throw FfiOperationException.InvalidData(),
                                    role.color.orEmpty(),
                                    role.permissions?.nativeRolePermissions(),
                                )
                            }
                        }
                    }
                if (unknown) error = ui(R.string.sdk_settings_outcome_unknown)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                roles = null
                error = administrationReadFailureMessage(failure)
            } finally {
                loading = false
            }
        }
    }

    fun save(
        id: String?,
        name: String,
        color: String,
        permissions: NativeRolePermissionsDisplay,
        acknowledged: () -> Unit,
    ) {
        val admittedName = administrationTextValue(FfiAdministrationText.ROLE_NAME, name) ?: return
        val admittedColor =
            administrationTextValue(FfiAdministrationText.ROLE_COLOUR, color) ?: return
        mutate(ui(if (id == null) R.string.role_created else R.string.role_saved), acknowledged) {
            operations ->
            if (id == null)
                operations.createRole(
                    FfiCreateRoleRequest(
                        admittedName,
                        admittedColor.takeIf(String::isNotEmpty),
                        permissions.ffiRolePermissions(),
                        null,
                    )
                )
            else
                operations.updateRole(
                    id,
                    FfiRoleReplacement(
                        admittedName,
                        admittedColor.takeIf(String::isNotEmpty),
                        permissions.ffiRolePermissions(),
                    ),
                )
        }
    }

    fun delete(id: String, acknowledged: () -> Unit) =
        mutate(ui(R.string.role_deleted), acknowledged) { it.deleteRole(id) }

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
                        refresh()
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
internal fun SdkRoleAdministration(
    state: SdkRoleAdministrationState,
    people: List<NativeAdministrationPersonDisplay>?,
    open: (String, String) -> Unit,
) {
    val display =
        sdkAdministrationStatus(
            state.busy,
            state.loading,
            state.error,
            !state.unknown && !state.loading && state.roles != null,
            { state.notice },
            state::consumeNotice,
            state::refresh,
        )
    NativeRoleAdministrationList(state.roles.orEmpty(), people, display, open)
}

@Composable
internal fun SdkRoleEditor(
    state: SdkRoleAdministrationState,
    people: List<NativeAdministrationPersonDisplay>?,
    id: String?,
    dirty: (Boolean) -> Unit,
    saved: () -> Unit,
    open: (String, String) -> Unit,
) {
    val display =
        sdkAdministrationStatus(
            state.busy,
            state.loading,
            state.error,
            !state.unknown && !state.loading && state.roles != null,
            { state.notice },
            state::consumeNotice,
            state::refresh,
        )
    NativeRoleAdministrationEditor(
        state.roles?.find { it.id == id },
        people,
        state.roles != null,
        display,
        id,
        dirty,
        saved,
        { name, color, permissions, done -> state.save(id, name, color, permissions, done) },
        { done -> id?.let { state.delete(it, done) } },
        open,
    )
}

private fun FfiRolePermissions.nativeRolePermissions(): NativeRolePermissionsDisplay? {
    return NativeRolePermissionsDisplay(
        manageServer ?: return null,
        manageChannels ?: return null,
        manageRoles ?: return null,
        banMembers ?: return null,
        pinMessage ?: return null,
        everyoneMessage ?: return null,
        sendAttachment ?: return null,
        manageWebhooks ?: return null,
    )
}

private fun NativeRolePermissionsDisplay.ffiRolePermissions() =
    FfiRolePermissions(
        manageServer = manageServer,
        manageChannels = manageChannels,
        manageRoles = manageRoles,
        manageWebhooks = manageWebhooks,
        banMembers = banMembers,
        pinMessage = pinMessage,
        everyoneMessage = everyoneMessage,
        sendAttachment = sendAttachment,
    )
