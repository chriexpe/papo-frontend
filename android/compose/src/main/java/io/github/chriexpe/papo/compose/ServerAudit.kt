@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiAuditChange
import com.papo.sdk.generated.FfiAuditCursor
import com.papo.sdk.generated.FfiAuditDeed
import com.papo.sdk.generated.FfiAuditEntry
import com.papo.sdk.generated.FfiAuditFamily
import com.papo.sdk.generated.FfiAuditRequest
import com.papo.sdk.generated.FfiAuditValueView
import com.papo.sdk.generated.FfiChannelKind
import com.papo.sdk.generated.FfiOperationValue
import dev.chrisbanes.haze.hazeSource
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Microseconds in a day, for Last 7 days and Last 30 days. */
private const val DAY_US = 86_400L * 1_000_000

/**
 * The server's audit log in the established layout: the person search, Deleted messages, Type,
 * Channel and Date, then each event as a sentence in desktop's words, by day, with older pages on
 * request. The backend reads deleted messages (as the action), the date and the channel; the person
 * and the type are matched on what was read, as desktop does.
 */
@Composable
internal fun ServerAudit(scope: AccountScope) {
    var person by rememberSaveable { mutableStateOf("") }
    var deleted by rememberSaveable { mutableStateOf(false) }
    var family by rememberSaveable { mutableStateOf("all") }
    var channel by rememberSaveable { mutableStateOf("") }
    var period by rememberSaveable { mutableStateOf("all") }
    var rows by remember { mutableStateOf<List<FfiAuditEntry>>(emptyList()) }
    var cursor by remember { mutableStateOf<FfiAuditCursor?>(null) }
    var loading by remember { mutableStateOf(false) }
    var failed by remember { mutableStateOf(false) }
    var generation by remember { mutableIntStateOf(0) }
    val coroutines = rememberCoroutineScope()
    fun request(): FfiAuditRequest {
        val now = System.currentTimeMillis() * 1000
        val since =
            when (period) {
                "today" ->
                    java.time.LocalDate.now()
                        .atStartOfDay(ZoneId.systemDefault())
                        .toInstant()
                        .toEpochMilli() * 1000
                "week" -> now - 7 * DAY_US
                "month" -> now - 30 * DAY_US
                else -> null
            }
        return FfiAuditRequest(
            action = if (deleted) "message.delete" else null,
            actor = null,
            entityType = null,
            since = since?.let { Instant.ofEpochMilli(it / 1000).toString() },
            until = null,
            order = null,
            channel = channel.ifEmpty { null },
            deletions = null,
        )
    }
    suspend fun fetch(reset: Boolean) {
        val asked = generation
        loading = true
        failed = false
        try {
            val result =
                scope.session.operations().auditLogs(request(), if (reset) null else cursor)
            val page = (result.value as? FfiOperationValue.Audit)?.value
            if (asked == generation && page != null) {
                rows = if (reset) page.entries else (rows + page.entries).distinctBy { it.id }
                cursor = page.next
            }
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            if (asked == generation) failed = true
        } finally {
            if (asked == generation) loading = false
        }
    }
    LaunchedEffect(deleted, channel, period) {
        generation++
        rows = emptyList()
        cursor = null
        loading = true
        delay(250)
        fetch(true)
    }
    val names =
        AuditNames(
            person = scope::memberName,
            byUsername = { username ->
                scope.members.everyone.firstOrNull { it.member.username == username }?.member?.name
            },
            channel = { id -> scope.channels.rows.items.firstOrNull { it.id == id }?.name },
            role = { id -> scope.roles.firstOrNull { it.id == id }?.name },
        )
    val catalog = remember { AuditCatalog.of() }
    val wanted = searchFold(person.trim().removePrefix("@"))
    val shown = rows.filter { entry ->
        val familyMatches = family == "all" || entry.event.family?.name?.lowercase() == family
        val personMatches =
            wanted.isEmpty() ||
                listOfNotNull(
                        entry.event.actor,
                        entry.event.actor?.let(names.byUsername),
                        entry.event.target,
                        entry.event.target?.let(names.person),
                    )
                    .any { searchFold(it).contains(wanted) }
        familyMatches && personMatches
    }
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-audit"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        item {
            OutlinedTextField(
                person,
                { person = it },
                Modifier.fillMaxWidth().testTag("audit-person-search"),
                label = { Text(ui(R.string.person)) },
                placeholder = {
                    Text(
                        ui(R.string.name_username_or_id),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                },
                singleLine = true,
                leadingIcon = { Icon(Icons.Outlined.Search, null) },
                trailingIcon = {
                    if (person.isNotEmpty())
                        IconButton(onClick = { person = "" }) {
                            Icon(Icons.Outlined.Close, ui(R.string.clear_person_filter))
                        }
                },
            )
        }
        item {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    deleted,
                    { deleted = !deleted },
                    label = { Text(ui(R.string.deleted_messages)) },
                    leadingIcon = {
                        Icon(Icons.Outlined.DeleteOutline, null, Modifier.size(18.dp))
                    },
                )
                AuditChoiceChip(
                    family,
                    ui(R.string.type),
                    listOf(
                        "all" to ui(R.string.audit_type_all),
                        FfiAuditFamily.MESSAGES.name.lowercase() to
                            ui(R.string.audit_type_messages),
                        FfiAuditFamily.CHANNELS.name.lowercase() to
                            ui(R.string.audit_type_channels),
                        FfiAuditFamily.ROLES.name.lowercase() to ui(R.string.audit_type_roles),
                        FfiAuditFamily.MEMBERS.name.lowercase() to ui(R.string.audit_type_members),
                        FfiAuditFamily.SERVER.name.lowercase() to ui(R.string.audit_type_server),
                    ),
                ) {
                    family = it
                }
                AuditChoiceChip(
                    channel,
                    ui(R.string.channel),
                    listOf("" to ui(R.string.audit_type_all)) +
                        scope.channels.rows.items
                            .filter { it.kind != FfiChannelKind.CATEGORY }
                            .map { it.id to it.name.orEmpty() },
                ) {
                    channel = it
                }
                AuditChoiceChip(
                    period,
                    ui(R.string.date),
                    listOf(
                        "all" to ui(R.string.audit_date_any),
                        "today" to ui(R.string.audit_date_today),
                        "week" to ui(R.string.audit_date_week),
                        "month" to ui(R.string.audit_date_month),
                    ),
                ) {
                    period = it
                }
            }
        }
        if (loading) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        if (failed)
            item {
                SettingsError(ui(R.string.couldn_t_load_the_audit_log)) {
                    if (!loading) coroutines.launch { fetch(cursor == null) }
                }
            }
        if (!loading && !failed && shown.isEmpty())
            item {
                AdministrationEmpty(
                    if (
                        person.isBlank() &&
                            !deleted &&
                            family == "all" &&
                            channel.isEmpty() &&
                            period == "all"
                    )
                        ui(R.string.no_server_activity_yet)
                    else ui(R.string.no_matching_activity_in_these_entries)
                )
            }
        shown.forEachIndexed { index, entry ->
            val day = auditDay(entry)
            if (index == 0 || auditDay(shown[index - 1]) != day)
                item(key = "day/${entry.id}/$index") {
                    Text(
                        day,
                        Modifier.padding(top = 20.dp, bottom = 8.dp),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            item(key = "entry/${entry.id}/$index") {
                AuditEntryRow(entry, auditSentence(entry.event, names, catalog))
            }
        }
        if (cursor != null)
            item {
                OutlinedButton(
                    enabled = !loading,
                    onClick = { coroutines.launch { fetch(false) } },
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                ) {
                    Text(if (loading) ui(R.string.loading) else ui(R.string.load_older_activity))
                }
            }
    }
}

private fun auditInstant(entry: FfiAuditEntry): Instant? =
    entry.event.atUs?.let { Instant.ofEpochMilli(it / 1000) }

private fun auditDay(entry: FfiAuditEntry): String =
    auditInstant(entry)
        ?.atZone(ZoneId.systemDefault())
        ?.format(
            DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(AppLanguage.locale)
        )
        .orEmpty()

/** The message text a deletion kept, when the server's entry carries it (as before). */
private fun deletedText(entry: FfiAuditEntry): String {
    val deed = entry.event.deed
    if (deed !is FfiAuditDeed.Message || deed.change != FfiAuditChange.DELETED) return ""
    val value = entry.metadata?.firstOrNull { it.name == "content" }?.value?.view()
    return (value as? FfiAuditValueView.Text)?.value.orEmpty()
}

@Composable
private fun AuditEntryRow(entry: FfiAuditEntry, sentence: List<AuditPiece>) {
    val primary = MaterialTheme.colorScheme.primary
    val deed = entry.event.deed
    val icon =
        when (entry.event.family) {
            FfiAuditFamily.CHANNELS -> Icons.Outlined.Tag
            FfiAuditFamily.ROLES -> Icons.Outlined.Shield
            FfiAuditFamily.MEMBERS -> Icons.Outlined.PersonOutline
            FfiAuditFamily.SERVER ->
                when (deed) {
                    is FfiAuditDeed.Emoji -> Icons.Outlined.EmojiEmotions
                    is FfiAuditDeed.Webhook -> Icons.Outlined.Webhook
                    else -> Icons.Outlined.Dns
                }
            else -> Icons.Outlined.ChatBubbleOutline
        }
    val danger = entry.event.removes
    Row(
        Modifier.fillMaxWidth().padding(vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Surface(
            shape = MaterialTheme.shapes.large,
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
        ) {
            Icon(
                icon,
                null,
                Modifier.padding(10.dp).size(20.dp),
                tint =
                    if (danger) MaterialTheme.colorScheme.error
                    else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            val text = buildAnnotatedString {
                sentence.forEach { piece ->
                    when (piece) {
                        is AuditPiece.Text -> append(piece.text)
                        is AuditPiece.Person ->
                            withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) {
                                append(piece.name)
                            }
                        is AuditPiece.Channel ->
                            withStyle(SpanStyle(color = primary, fontWeight = FontWeight.Medium)) {
                                append(piece.name)
                            }
                        is AuditPiece.Name ->
                            withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) {
                                append(piece.name)
                            }
                    }
                }
            }
            SelectionContainer { Text(text, style = MaterialTheme.typography.bodyMedium) }
            val kept = deletedText(entry)
            if (kept.isNotBlank())
                Surface(
                    shape = MaterialTheme.shapes.medium,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                ) {
                    SelectionContainer {
                        Text(
                            kept,
                            Modifier.padding(12.dp),
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
        }
        Text(
            auditInstant(entry)
                ?.atZone(ZoneId.systemDefault())
                ?.format(
                    DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT)
                        .withLocale(AppLanguage.locale)
                )
                .orEmpty(),
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun AuditChoiceChip(
    value: String,
    label: String,
    choices: List<Pair<String, String>>,
    onChange: (String) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        AssistChip(
            onClick = { expanded = true },
            label = {
                Text(
                    ui(
                        R.string.filter_label_value,
                        label,
                        choices.find { it.first == value }?.second ?: ui(R.string.unknown),
                    ),
                    maxLines = 1,
                )
            },
            trailingIcon = { Icon(Icons.Outlined.ExpandMore, null, Modifier.size(18.dp)) },
        )
        DropdownMenu(expanded, { expanded = false }) {
            choices.forEach { (id, text) ->
                DropdownMenuItem(
                    text = { Text(text) },
                    leadingIcon = { if (value == id) Icon(Icons.Outlined.Check, null) },
                    onClick = {
                        expanded = false
                        onChange(id)
                    },
                )
            }
        }
    }
}
