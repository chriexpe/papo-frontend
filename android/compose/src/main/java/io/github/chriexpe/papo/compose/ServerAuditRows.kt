@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiAuditDeed
import com.papo.sdk.generated.FfiAuditEntry
import com.papo.sdk.generated.FfiAuditFamily
import com.papo.sdk.generated.FfiAuditValueView
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

internal fun auditInstant(entry: FfiAuditEntry): Instant? =
    entry.event.atUs?.let { Instant.ofEpochMilli(it / 1000) }

internal fun auditDay(entry: FfiAuditEntry): String =
    auditInstant(entry)
        ?.atZone(ZoneId.systemDefault())
        ?.format(
            DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(AppLanguage.locale)
        )
        .orEmpty()

/** The message text a deletion kept, when the server's entry carries it (legacy's rule). */
internal fun deletedText(entry: FfiAuditEntry): String {
    if (entry.action != "message.delete") return ""
    val value = entry.metadata?.firstOrNull { it.name == "content" }?.value?.view()
    return (value as? FfiAuditValueView.Text)?.value.orEmpty()
}

@Composable
internal fun AuditEntryRow(entry: FfiAuditEntry, sentence: List<AuditPiece>) {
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
        Modifier.fillMaxWidth().padding(vertical = 10.dp).testTag("audit-entry-${entry.id}"),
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
internal fun AuditChoiceChip(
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
