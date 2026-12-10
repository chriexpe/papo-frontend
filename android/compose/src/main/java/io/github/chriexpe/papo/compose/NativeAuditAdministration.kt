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
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.delay

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
@Composable
private fun AuditFilterChip(
    value: String,
    label: String,
    choices: List<Pair<String, String>>,
    enabled: Boolean = true,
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
            enabled = enabled,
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

@Composable
internal fun NativeAuditAdministration(
    channels: List<NativeAdministrationChannelDisplay>,
    result: NativeAuditPageDisplay,
    onFilter: (String, String, String, String, Boolean) -> Unit,
    onRetry: () -> Unit,
    onMore: () -> Unit,
) {
    val portuguese =
        androidx.compose.ui.platform.LocalConfiguration.current.locales[0].language == "pt"
    var person by rememberSaveable { mutableStateOf("") }
    var kind by rememberSaveable { mutableStateOf("all") }
    var channel by rememberSaveable { mutableStateOf("") }
    var period by rememberSaveable { mutableStateOf("all") }
    val rows = result.rows
    val loading = result.loading
    val error = result.error
    val more = result.more
    LaunchedEffect(person, kind, channel, period, portuguese) {
        delay(250)
        onFilter(person, kind, channel, period, portuguese)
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
                    kind == "deleted",
                    { kind = if (kind == "deleted") "all" else "deleted" },
                    label = { Text(ui(R.string.deleted_messages)) },
                    leadingIcon = {
                        Icon(Icons.Outlined.DeleteOutline, null, Modifier.size(18.dp))
                    },
                )
                AuditFilterChip(
                    kind,
                    ui(R.string.type),
                    listOf(
                        "all" to uiLabel("All"),
                        "deleted" to ui(R.string.deleted_messages),
                        "messages" to ui(R.string.messages),
                        "channels" to uiLabel("Channels"),
                        "roles" to uiLabel("Roles"),
                        "members" to uiLabel("People"),
                        "server" to ui(R.string.server),
                    ),
                ) {
                    kind = it
                }
                AuditFilterChip(
                    channel,
                    ui(R.string.channel),
                    listOf("" to uiLabel("All")) +
                        channels
                            .filter { it.kind != "category" && it.kind != "direct" }
                            .map { it.id to it.name },
                ) {
                    channel = it
                }
                AuditFilterChip(
                    period,
                    ui(R.string.date),
                    listOf(
                        "all" to ui(R.string.any_date),
                        "today" to uiLabel("Today"),
                        "week" to ui(R.string.last_7_days),
                        "month" to ui(R.string.last_30_days),
                    ),
                ) {
                    period = it
                }
            }
        }
        if (loading) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        if (error.isNotBlank()) item { SettingsError(error) { if (!loading) onRetry() } }
        if (result.ready && !loading && error.isBlank() && rows.isEmpty())
            item {
                AdministrationEmpty(
                    if (person.isBlank() && kind == "all" && channel.isEmpty() && period == "all")
                        ui(R.string.no_server_activity_yet)
                    else ui(R.string.no_matching_activity_in_these_entries)
                )
            }
        rows.forEachIndexed { index, entry ->
            if (index == 0 || rows[index - 1].day != entry.day)
                item(key = "day/${entry.key}") {
                    Text(
                        entry.day,
                        Modifier.padding(top = 20.dp, bottom = 8.dp),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            item(key = entry.key) { AuditTimelineEntry(entry) }
        }
        if (more)
            item {
                OutlinedButton(
                    enabled = !loading,
                    onClick = onMore,
                    modifier =
                        Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag("audit-load-more"),
                ) {
                    Text(if (loading) ui(R.string.loading) else ui(R.string.load_older_activity))
                }
            }
    }
}

@Composable
private fun AuditTimelineEntry(entry: NativeAuditEntryDisplay) {
    val primary = MaterialTheme.colorScheme.primary
    val icon =
        when (entry.icon) {
            NativeAuditIcon.CHANNEL -> Icons.Outlined.Tag
            NativeAuditIcon.ROLE -> Icons.Outlined.Shield
            NativeAuditIcon.PERSON -> Icons.Outlined.PersonOutline
            NativeAuditIcon.STICKER -> Icons.Outlined.EmojiEmotions
            NativeAuditIcon.WEBHOOK -> Icons.Outlined.Webhook
            NativeAuditIcon.SERVER -> Icons.Outlined.Dns
            NativeAuditIcon.MESSAGE -> Icons.Outlined.ChatBubbleOutline
        }
    Row(
        Modifier.fillMaxWidth()
            .padding(vertical = 10.dp)
            .testTag("audit-entry-${entry.id.orEmpty()}"),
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
                    if (entry.danger) MaterialTheme.colorScheme.error
                    else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            val sentence = buildAnnotatedString {
                entry.parts.forEach { part ->
                    withStyle(
                        when (part.kind) {
                            "person" -> SpanStyle(fontWeight = FontWeight.SemiBold)
                            "channel" -> SpanStyle(color = primary, fontWeight = FontWeight.Medium)
                            else -> SpanStyle()
                        }
                    ) {
                        append(part.text)
                    }
                }
            }
            SelectionContainer { Text(sentence, style = MaterialTheme.typography.bodyMedium) }
            if (entry.deletedText.isNotBlank())
                Surface(
                    shape = MaterialTheme.shapes.medium,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                ) {
                    SelectionContainer {
                        Text(
                            entry.deletedText,
                            Modifier.padding(12.dp),
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
        }
        Text(
            entry.time,
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
