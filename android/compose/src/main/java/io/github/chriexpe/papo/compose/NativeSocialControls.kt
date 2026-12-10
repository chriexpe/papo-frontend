@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.HideSource
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

internal data class NativeBlockedPerson(val id: String, val name: String, val username: String)

@Composable
internal fun NativeDirectMessageOptions(
    name: String,
    busy: Boolean,
    error: String,
    onHide: () -> Unit,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 24.dp).navigationBarsPadding(),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(name, style = MaterialTheme.typography.titleLarge)
            Text(
                ui(R.string.hide_dm_explanation),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (error.isNotBlank()) SettingsError(error)
            TextButton(
                enabled = !busy,
                modifier = Modifier.testTag("hide-direct-message"),
                onClick = {
                    onHide()
                },
            ) {
                Icon(Icons.Outlined.HideSource, null)
                Spacer(Modifier.width(8.dp))
                Text(ui(R.string.hide_conversation))
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}

@Composable
internal fun NativeBlockPersonDialog(
    name: String,
    blocked: Boolean,
    busy: Boolean,
    error: String,
    onChange: () -> Unit,
    canChange: Boolean = true,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        title = {
            Text(
                ui(
                    if (blocked) R.string.unblock_person_title else R.string.block_person_title,
                    name,
                )
            )
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(
                    ui(
                        if (blocked) R.string.unblock_person_explanation
                        else R.string.block_person_explanation
                    )
                )
                if (error.isNotBlank()) SettingsError(error)
            }
        },
        confirmButton = {
            TextButton(
                enabled = !busy && canChange,
                onClick = {
                    onChange()
                },
                modifier = Modifier.testTag("confirm-person-block"),
            ) {
                Text(ui(if (blocked) R.string.unblock_person else R.string.block_person))
            }
        },
        dismissButton = {
            TextButton(enabled = !busy, onClick = onDismiss) { Text(ui(R.string.cancel)) }
        },
    )
}

@Composable
internal fun NativeBlockedPeopleSettings(
    account: Any,
    serverName: String,
    people: List<NativeBlockedPerson>,
    loading: Boolean,
    error: String,
    pending: Set<String>,
    onRetry: () -> Unit,
    onUnblock: (String) -> Unit,
    avatar: @Composable (String, String) -> Unit,
) {
    key(account) {
        LazyColumn(
            Modifier.fillMaxSize().testTag("blocked-people"),
            contentPadding = PaddingValues(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item {
                Text(
                    ui(R.string.blocked_people_on_server, serverName),
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
            item {
                Text(
                    ui(R.string.blocked_people_summary),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (loading) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
            if (error.isNotBlank()) item { SettingsError(error) { onRetry() } }
            if (!loading && error.isBlank() && people.isEmpty())
                item { Text(ui(R.string.no_blocked_people)) }
            items(people, key = { it.id }) { person ->
                SettingsCard {
                    ListItem(
                        headlineContent = {
                            Text(person.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        },
                        supportingContent = {
                            Text(
                                "@${person.username}",
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        },
                        leadingContent = { avatar(person.id, person.name) },
                    )
                    TextButton(
                        enabled = person.id !in pending,
                        modifier = Modifier.testTag("unblock-${person.id}"),
                        onClick = {
                            onUnblock(person.id)
                        },
                    ) {
                        Text(ui(R.string.unblock_person))
                    }
                }
            }
        }
    }
}
