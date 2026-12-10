package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import java.time.ZoneId
import java.time.ZonedDateTime
import kotlinx.coroutines.*

/** Native audit filters and retained SDK pages. Continuations remain original opaque handles. */
private class AuditAdministrationPages(private val owner: SdkSessionOwner) :
    ViewModel(owner.childScope()) {
    val rows = mutableStateListOf<FfiAuditEntry>()
    var revision by mutableIntStateOf(0)
        private set

    var person by mutableStateOf("")
        private set

    var family by mutableStateOf<FfiAuditFamily?>(null)
        private set

    var portuguese by mutableStateOf(false)
        private set

    var loading by mutableStateOf(false)
        private set

    var ready by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    var cursor by mutableStateOf<FfiAuditCursor?>(null)
        private set

    private var request: FfiAuditRequest? = null
    private var selection = AuditReadSelection(false, null, FfiAuditPeriod.ANY)
    private var job: Job? = null

    init {
        start(reset = true)
    }

    fun filters(
        person: String,
        kind: String,
        channel: String,
        period: String,
        portuguese: Boolean,
    ) {
        this.person = administrationSearchFold(person)
        this.family =
            when (kind) {
                "messages" -> FfiAuditFamily.MESSAGES
                "channels" -> FfiAuditFamily.CHANNELS
                "roles" -> FfiAuditFamily.ROLES
                "members" -> FfiAuditFamily.MEMBERS
                "server" -> FfiAuditFamily.SERVER
                else -> null
            }
        this.portuguese = portuguese
        val next =
            AuditReadSelection(
                kind == "deleted",
                channel.takeIf(String::isNotEmpty),
                when (period) {
                    "today" -> FfiAuditPeriod.TODAY
                    "week" -> FfiAuditPeriod.WEEK
                    "month" -> FfiAuditPeriod.MONTH
                    else -> FfiAuditPeriod.ANY
                },
            )
        if (next != selection) {
            selection = next
            start(reset = true)
        }
    }

    fun retry() {
        if (!loading) start(reset = !ready)
    }

    fun more() {
        if (!loading && cursor != null) start(reset = false)
    }

    private fun start(reset: Boolean) {
        if (owner.isRetiring) return
        val previous = job
        val selected = selection
        loading = true
        error = ""
        job = viewModelScope.launch {
            withContext(NonCancellable) { previous?.cancelAndJoin() }
            ensureActive()
            loading = true
            error = ""
            try {
                if (reset) {
                    closePage()
                    val now = ZonedDateTime.now(ZoneId.systemDefault())
                    val today = now.toLocalDate().atStartOfDay(now.zone)
                    request =
                        administrationAuditRequest(
                            selected.deleted,
                            selected.channel,
                            selected.period,
                            false,
                            now.toInstant().toEpochMilli() * 1_000,
                            today.toInstant().toEpochMilli() * 1_000,
                        )
                }
                val request = request ?: return@launch
                val continuation = if (reset) null else cursor ?: return@launch
                val result = owner.session.operations().use { it.auditLogs(request, continuation) }
                val page = (result.value as? FfiOperationValue.Audit)?.value
                var adopted = false
                try {
                    result.readAdministration {
                        if (page == null) throw FfiOperationException.InvalidData()
                    }
                    if (page == null) throw FfiOperationException.InvalidData()
                    cursor?.close()
                    cursor = page.next
                    rows.addAll(page.entries)
                    revision++
                    ready = true
                    adopted = true
                } finally {
                    if (!adopted) page?.closeAuditPage()
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                error = administrationReadFailureMessage(failure)
            } finally {
                loading = false
            }
        }
    }

    private fun closePage() {
        cursor?.close()
        cursor = null
        rows.forEach { it.metadata?.forEach { field -> field.value.close() } }
        rows.clear()
        revision++
        ready = false
    }

    override fun onCleared() {
        val running = viewModelScope.coroutineContext[Job]
        if (running == null) closePage() else running.invokeOnCompletion { closePage() }
    }
}

private data class AuditReadSelection(
    val deleted: Boolean,
    val channel: String?,
    val period: FfiAuditPeriod,
)

private fun FfiAuditPage.closeAuditPage() {
    next?.close()
    entries.forEach { it.metadata?.forEach { field -> field.value.close() } }
}

@Composable
internal fun SdkAuditAdministration(
    owner: SdkSessionOwner,
    channels: SdkAdministrationChannels,
    members: SdkPeopleRows<FfiMemberItem>,
    roles: SdkPeopleRows<FfiRoleLabel>,
) {
    val state = rememberSdkAdminPage(owner, "audit") { AuditAdministrationPages(owner) }
    val people =
        remember(members.version, members.available) { members.items.associateBy { it.id } }
    val usernames =
        remember(members.version, members.available) {
            members.items.associateBy { administrationSearchFold(it.username.orEmpty()) }
        }
    val channelNames =
        remember(channels.state.version, channels.ready) { channels.items.associateBy { it.id } }
    val roleNames = remember(roles.version, roles.available) { roles.items.associateBy { it.id } }
    val native =
        remember(
            state.revision,
            state.person,
            state.family,
            state.portuguese,
            members.version,
            members.available,
            channels.state.version,
            channels.ready,
            roles.version,
            roles.available,
        ) {
            state.rows
                .asSequence()
                .filter { state.family == null || it.event.family == state.family }
                .filter { entry ->
                    val event = entry.event
                    val actor = event.actor?.let { usernames[administrationSearchFold(it)] }
                    val target = people[event.target]
                    val targetMatches =
                        target?.let { person ->
                            administrationPersonMatches(
                                person.id,
                                administrationSearchFold(
                                    displayName(person.nickname, person.username).orEmpty()
                                ),
                                administrationSearchFold(person.username.orEmpty()),
                                state.person,
                            )
                        } ?: false
                    administrationAuditInvolves(
                        event.actor,
                        actor?.let {
                            administrationSearchFold(
                                displayName(it.nickname, it.username).orEmpty()
                            )
                        },
                        targetMatches,
                        state.person,
                    )
                }
                .map { it.auditDisplay(people, channelNames, roleNames, state.portuguese) }
                .toList()
        }
    val memberSelectionMissing = state.person.isNotEmpty() && !members.available
    val selectionError =
        if (memberSelectionMissing) members.failure?.let(::accountFailureMessage).orEmpty() else ""
    sdkAdministrationStatus(false, false, "", true, { null }, {}, state::retry)
    NativeAuditAdministration(
        channels.nativeItems,
        NativeAuditPageDisplay(
            if (memberSelectionMissing) emptyList() else native,
            state.loading || (memberSelectionMissing && selectionError.isBlank()),
            state.error.ifBlank { selectionError },
            state.cursor != null,
            state.ready && !memberSelectionMissing,
        ),
        state::filters,
        state::retry,
        state::more,
    )
}
