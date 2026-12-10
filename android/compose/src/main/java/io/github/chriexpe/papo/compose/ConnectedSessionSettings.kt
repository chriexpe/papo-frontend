@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.hazeSource
import java.time.OffsetDateTime
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

/** Original connected-session rows and confirmation; SDK/auth ownership stays with the caller. */
internal data class ConnectedSessionRow(
    val id: String?,
    val createdAt: String,
    val expiresAt: String,
)

@Composable
internal fun ConnectedSessionSettings(
    serverName: String,
    sessions: List<ConnectedSessionRow>?,
    busy: Boolean,
    error: String,
    onReload: () -> Unit,
    onEnd: (String) -> Unit,
    canEnd: (String) -> Boolean = { true },
) {
    var ending by remember { mutableStateOf<ConnectedSessionRow?>(null) }
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Text(
                ui(R.string.signed_in_to_1_s, serverName),
                Modifier.padding(8.dp),
                style = MaterialTheme.typography.titleMedium,
            )
        }
        item {
            Text(
                ui(R.string.sessions_metadata_description),
                Modifier.padding(8.dp),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (busy) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        if (error.isNotBlank()) item { SettingsError(error) { onReload() } }
        itemsIndexed(sessions.orEmpty(), key = { index, row -> row.id ?: "missing-$index" }) {
            _,
            session ->
            SettingsCard {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        ui(R.string.session_short, session.id?.takeLast(8) ?: ui(R.string.unknown)),
                        style = MaterialTheme.typography.titleMedium,
                    )
                    if (session.createdAt.isNotBlank())
                        Text(
                            ui(R.string.created_at, settingsDate(session.createdAt)),
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    if (session.expiresAt.isNotBlank())
                        Text(
                            ui(R.string.expires_at, settingsDate(session.expiresAt)),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    TextButton(
                        enabled = !busy && session.id?.let(canEnd) == true,
                        onClick = { ending = session },
                    ) {
                        Text(ui(R.string.end_session))
                    }
                }
            }
        }
        if (sessions?.isEmpty() == true && !busy)
            item {
                Text(ui(R.string.the_server_returned_no_active_sessions), Modifier.padding(16.dp))
            }
        item {
            OutlinedButton(enabled = !busy, onClick = { onReload() }) {
                Icon(Icons.Outlined.Refresh, null)
                Spacer(Modifier.width(8.dp))
                Text(ui(R.string.refresh_sessions))
            }
        }
    }
    ending?.let { session ->
        AlertDialog(
            onDismissRequest = { ending = null },
            title = { Text(ui(R.string.end_this_session)) },
            text = {
                Text(
                    ui(
                        R.string.end_session_confirmation,
                        session.id?.takeLast(8) ?: ui(R.string.unknown),
                    )
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        ending = null
                        session.id?.let(onEnd)
                    }
                ) {
                    Text(ui(R.string.end_session))
                }
            },
            dismissButton = {
                TextButton(onClick = { ending = null }) { Text(ui(R.string.cancel)) }
            },
        )
    }
}

private fun settingsDate(raw: String) = runCatching {
    OffsetDateTime.parse(raw)
        .atZoneSameInstant(java.time.ZoneId.systemDefault())
        .format(
            DateTimeFormatter.ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT)
                .withLocale(AppLanguage.locale)
        )
}
    .getOrDefault(raw)
