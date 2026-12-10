@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.MemberGroupState
import com.papo.sdk.generated.*
import com.papo.sdk.memberGroupDeliveries

/** The original information sheet, bound to its captured server and exact SDK account. */
@Composable
internal fun SdkServerInfoSheet(
    owner: SdkSessionOwner,
    savedServer: FfiSavedServer,
    metadata: FfiAdmittedServer?,
    canAdmin: Boolean,
    onSettings: () -> Unit,
    onDismiss: () -> Unit,
) {
    val channels = rememberSdkAdministrationChannels(owner)
    val groups = remember(owner) { MemberGroupState() }
    var memberError by remember(owner) { mutableStateOf("") }
    val memberSource = remember(owner) { owner.session.memberGroupDeliveries() }
    SdkSessionObservation(
        owner,
        memberSource,
        onFailure = { memberError = accountFailureMessage(it) },
    ) {
        groups.apply(it)
        memberError = ""
    }
    DisposableEffect(groups) { onDispose { groups.close() } }
    val notification = rememberSdkNotificationPolicy(owner)
    LaunchedEffect(notification) { notification.refresh() }
    val clipboard = LocalClipboardManager.current
    var copied by remember { mutableStateOf(false) }
    val name = metadata?.name ?: savedServer.address
    val people =
        when (groups.kind) {
            FfiMemberGroupKind.GROUPED ->
                ui(
                    R.string.online_people,
                    groups.online.items.count { it.presence == FfiPresenceMark.AVAILABLE },
                    administrationPeople(groups.online.items.size + groups.offline.items.size),
                )
            FfiMemberGroupKind.UNSORTED -> administrationPeople(groups.unsorted.items.size)
            FfiMemberGroupKind.LOADING ->
                metadata
                    ?.memberCount
                    ?.takeIf { it in 0..Int.MAX_VALUE.toLong() }
                    ?.let { administrationPeople(it.toInt()) }
                    .orEmpty()
        }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        LazyColumn(
            Modifier.fillMaxWidth()
                .heightIn(max = 640.dp)
                .navigationBarsPadding()
                .testTag("server-info"),
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            item {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    SdkServerIcon(owner, metadata, name)
                    Column(Modifier.weight(1f)) {
                        Text(
                            name,
                            style = MaterialTheme.typography.titleLarge,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Text(
                            people,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (canAdmin)
                        IconButton(onClick = onSettings) {
                            Icon(Icons.Outlined.Settings, ui(R.string.server_settings))
                        }
                    IconButton(onClick = onDismiss) {
                        Icon(Icons.Outlined.Close, ui(R.string.close_server_information))
                    }
                }
            }
            item {
                HorizontalDivider(Modifier.padding(top = 16.dp, bottom = 12.dp))
                Text(
                    ui(R.string.address),
                    Modifier.padding(horizontal = 20.dp, vertical = 6.dp),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            item {
                ListItem(
                    headlineContent = {
                        Text(
                            savedServer.address.removePrefix("https://").removePrefix("http://"),
                            style = MaterialTheme.typography.bodyMedium,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    },
                    supportingContent =
                        if (copied) ({ Text(ui(R.string.copied_address)) }) else null,
                    trailingContent = {
                        Icon(Icons.Outlined.ContentCopy, ui(R.string.copy_server_address))
                    },
                    colors =
                        ListItemDefaults.colors(
                            containerColor = MaterialTheme.colorScheme.surfaceContainerLow
                        ),
                    modifier =
                        Modifier.clickable {
                            clipboard.setText(AnnotatedString(savedServer.address))
                            copied = true
                        },
                )
            }
            sdkChannelNotificationPreferences(channels.items, notification)
            item {
                HorizontalDivider(Modifier.padding(vertical = 12.dp))
                TextButton(
                    onClick = notification::markServerRead,
                    enabled = !notification.busy,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Outlined.DoneAll, null)
                    Spacer(Modifier.width(8.dp))
                    Text(ui(R.string.mark_server_as_read))
                }
            }
            val error =
                notification.error.ifBlank {
                    memberError.ifBlank { channels.failure?.let(::accountFailureMessage).orEmpty() }
                }
            if (error.isNotBlank())
                item {
                    Text(
                        error,
                        Modifier.padding(20.dp),
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
        }
    }
}
