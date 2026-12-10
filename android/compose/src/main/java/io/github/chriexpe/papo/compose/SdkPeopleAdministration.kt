package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** A single visible member projection supplies native moderation and role-assignment rows. */
@Composable
internal fun sdkAdministrationPeople(
    members: SdkPeopleRows<FfiMemberItem>,
    server: FfiAdmittedServer?,
    capability: FfiServerCapabilities?,
): List<NativeAdministrationPersonDisplay>? =
    if (!members.available) null
    else
        remember(members.version, server?.ownerId, capability) {
            object : AbstractList<NativeAdministrationPersonDisplay>() {
                override val size: Int
                    get() = members.items.size

                override fun get(index: Int): NativeAdministrationPersonDisplay {
                    val person = members.items[index]
                    val targetOwner = server?.ownerId?.let { it == person.id }
                    return NativeAdministrationPersonDisplay(
                        person.id,
                        displayName(person.nickname, person.username) ?: person.id,
                        person.username.orEmpty(),
                        person.roles.map { it.id },
                        person.banned,
                        targetOwner,
                        capability?.let { serverCanBan(it, targetOwner) } == true,
                    )
                }
            }
        }

/**
 * Only the native moderation page's current submission; the SDK owns permission and member facts.
 */
private class PeopleAdministrationRequests(
    private val owner: SdkSessionOwner,
    private val initialRefresh: FfiMetadataScope = FfiMetadataScope.Server,
) : ViewModel(owner.childScope()) {
    var busy by mutableStateOf(false)
        private set

    var unknown by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    var notice by mutableStateOf<String?>(null)
        private set

    private var refreshTarget: String? = null

    fun consumeNotice() {
        notice = null
    }

    fun assign(role: String, user: String, assigned: Boolean) =
        mutate(
            ui(if (assigned) R.string.role_assigned else R.string.role_removed),
            user,
            {},
        ) {
            if (assigned) it.assignRole(user, role) else it.removeRole(user, role)
        }

    fun ban(user: String, banned: Boolean, acknowledged: () -> Unit) =
        mutate(
            ui(if (banned) R.string.person_banned else R.string.person_unbanned),
            user,
            acknowledged,
        ) {
            it.setBanned(user, banned)
        }

    fun refresh() {
        if (busy || owner.isRetiring) return
        busy = true
        viewModelScope.launch {
            try {
                owner.session.operations().use { operations ->
                    val result =
                        operations.refreshMetadata(
                            refreshTarget?.let { FfiMetadataScope.Member(it) } ?: initialRefresh
                        )
                    result.context.use { it.validate() }
                    if (
                        result.status is FfiRefreshStatus.Warning ||
                            result.status == FfiRefreshStatus.Unsupported
                    )
                        throw FfiException.Unavailable()
                }
                error = if (unknown) ui(R.string.sdk_settings_outcome_unknown) else ""
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                error = administrationReadFailureMessage(failure)
            } finally {
                busy = false
            }
        }
    }

    private fun mutate(
        message: String,
        user: String,
        acknowledged: () -> Unit,
        request: suspend (FfiOperations) -> FfiOperationResult,
    ) {
        if (busy || unknown || owner.isRetiring) return
        busy = true
        refreshTarget = user
        error = ""
        viewModelScope.launch {
            var accepted = false
            try {
                val result = owner.session.operations().use { request(it) }
                val warning =
                    result.acceptAdministration({
                        accepted = true
                        acknowledged()
                    })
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
internal fun SdkPeopleAdministration(
    owner: SdkSessionOwner,
    people: List<NativeAdministrationPersonDisplay>?,
    sourceFailure: Exception?,
) {
    val state = rememberSdkAdminPage(owner, "people") { PeopleAdministrationRequests(owner) }
    val error =
        state.error.ifBlank {
            sourceFailure?.let(::accountFailureMessage)
                ?: if (people?.any { it.owner == null || it.banned == null } == true)
                    ui(R.string.couldn_t_load_server_settings)
                else ""
        }
    val display =
        sdkAdministrationStatus(
            state.busy,
            people == null && error.isBlank(),
            error,
            !state.unknown && people != null,
            { state.notice },
            state::consumeNotice,
            state::refresh,
        )
    NativePeopleAdministration(
        owner.account.userId,
        people,
        display,
        avatar = { id, name -> SdkUserAvatar(owner, id, name) },
        onBan = state::ban,
    )
}

@Composable
internal fun SdkRoleMembership(
    owner: SdkSessionOwner,
    roles: SdkPeopleRows<FfiRoleLabel>,
    people: List<NativeAdministrationPersonDisplay>?,
    sourceFailure: Exception?,
    id: String,
) {
    val state =
        rememberSdkAdminPage(owner, "role-members/$id") {
            PeopleAdministrationRequests(owner, FfiMetadataScope.Roles)
        }
    val error =
        state.error.ifBlank {
            (sourceFailure ?: roles.failure)?.let(::accountFailureMessage).orEmpty()
        }
    val display =
        sdkAdministrationStatus(
            state.busy,
            (people == null || !roles.available) && error.isBlank(),
            error,
            !state.unknown && people != null && roles.available,
            { state.notice },
            state::consumeNotice,
            state::refresh,
        )
    val role = if (roles.available) roles.items.find { it.id == id } else null
    NativeRoleMembershipAdministration(
        role?.let { NativeAdministrationRoleDisplay(it.id, it.name.orEmpty(), it.color.orEmpty()) },
        people,
        display,
        { user, name -> SdkUserAvatar(owner, user, name) },
        id,
    ) { user, assigned ->
        state.assign(id, user, assigned)
    }
}
