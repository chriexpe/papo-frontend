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
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.SdkList
import com.papo.sdk.asListEdit
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation

@Composable
internal fun SdkDirectMessageOptions(
    session: FfiSession,
    channelId: String,
    name: String,
    onDismiss: () -> Unit,
) {
    val form = rememberSdkForm(session, "hide-direct/$channelId") { SdkOperationForm(session) }
    val dismiss = {
        if (form.acknowledged) form.edited()
        onDismiss()
    }
    ModalBottomSheet(onDismissRequest = dismiss) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 24.dp).navigationBarsPadding(),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(name, style = MaterialTheme.typography.titleLarge)
            Text(
                ui(R.string.hide_dm_explanation),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            SdkOperationStatus(form, FfiMetadataScope.Social)
            TextButton(
                enabled = form.canSubmit,
                modifier = Modifier.testTag("hide-direct-message"),
                onClick = { form.submit { it.closeDirectConversation(channelId) } },
            ) {
                Icon(Icons.Outlined.HideSource, null)
                Spacer(Modifier.width(8.dp))
                Text(ui(R.string.hide_conversation))
            }
            if (form.acknowledged) TextButton(onClick = dismiss) { Text(ui(R.string.done)) }
            Spacer(Modifier.height(16.dp))
        }
    }
}

private class SdkBlockFields(session: FfiSession, blocked: Boolean) : SdkOperationForm(session) {
    var blocked by mutableStateOf(blocked)
}

@Composable
internal fun SdkBlockPersonDialog(
    session: FfiSession,
    id: String,
    name: String,
    blocked: Boolean,
    onDismiss: () -> Unit,
) {
    // The confirmed SDK block projection selects the next action; it is never optimistically
    // toggled by this form. Unknown keeps this original action until explicit review.
    val form = rememberSdkForm(session, "block/$id") { SdkBlockFields(session, blocked) }
    LaunchedEffect(form) { if (form.canSubmit) form.blocked = blocked }
    val originalBlocked = form.blocked
    val dismiss = {
        if (form.acknowledged) form.edited()
        onDismiss()
    }
    AlertDialog(
        onDismissRequest = dismiss,
        title = {
            Text(
                ui(
                    if (originalBlocked) R.string.unblock_person_title
                    else R.string.block_person_title,
                    name,
                )
            )
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(
                    ui(
                        if (originalBlocked) R.string.unblock_person_explanation
                        else R.string.block_person_explanation
                    )
                )
                SdkOperationStatus(form, FfiMetadataScope.Social)
            }
        },
        confirmButton = {
            if (form.acknowledged) TextButton(onClick = dismiss) { Text(ui(R.string.done)) }
            else
                TextButton(
                    enabled = form.canSubmit,
                    modifier = Modifier.testTag("confirm-person-block"),
                    onClick = {
                        form.submit {
                            if (originalBlocked) it.unblockUser(id) else it.blockUser(id)
                        }
                    },
                ) {
                    Text(
                        ui(if (originalBlocked) R.string.unblock_person else R.string.block_person)
                    )
                }
        },
        dismissButton = { TextButton(onClick = dismiss) { Text(ui(R.string.cancel)) } },
    )
}

@Composable
internal fun SdkBlockedPeopleSettings(session: FfiSession, serverName: String) {
    val people = remember(session) { SdkList<FfiMemberItem>() }
    val form = rememberSdkForm(session, "blocked-people") { SdkOperationForm(session) }
    val lifecycle = LocalLifecycleOwner.current
    var observationFailure by remember(session) { mutableStateOf<Exception?>(null) }
    var retry by remember(session) { mutableIntStateOf(0) }
    var selected by remember(session) { mutableStateOf<FfiMemberItem?>(null) }
    DisposableEffect(session, lifecycle, retry) {
        observationFailure = null
        val job =
            sdkObservation(
                    open = { session.observeBlocks() },
                    next = { it.next() },
                    cancel = { it.cancel() },
                    initial = {
                        val initial = it.snapshot()
                        FfiMemberUpdate(
                            initial.version,
                            initial.generation,
                            listOf(FfiMemberDiff.Reset(initial.items)),
                        )
                    },
                )
                .collectWhileActive(lifecycle, onFailure = { observationFailure = it }) {
                    people.apply(it.diffs) { diff -> diff.asListEdit() }
                }
        onDispose { job.cancel() }
    }
    LaunchedEffect(form) {
        if (form.receipt == null && form.failure == null) form.submit { it.blockedUsers() }
    }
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
        item { SdkOperationStatus(form, FfiMetadataScope.Social) }
        observationFailure?.let { error ->
            item { SettingsError(operationFailureMessage(error)) { retry++ } }
        }
        if (!form.busy && form.failure == null && people.items.isEmpty())
            item { Text(ui(R.string.no_blocked_people)) }
        items(people.items, key = { it.id }) { person ->
            val name = displayName(person.nickname, person.username) ?: ui(R.string.unknown)
            SettingsCard {
                ListItem(
                    headlineContent = {
                        Text(name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    },
                    supportingContent = {
                        person.username?.let {
                            Text("@$it", maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    },
                    leadingContent = { SdkUserAvatar(session, person.id, name) },
                )
                TextButton(
                    modifier = Modifier.testTag("unblock-${person.id}"),
                    onClick = { selected = person },
                ) {
                    Text(ui(R.string.unblock_person))
                }
            }
        }
        item {
            TextButton(enabled = !form.busy, onClick = { form.refresh(FfiMetadataScope.Social) }) {
                Text(ui(R.string.sdk_operation_refresh))
            }
        }
    }
    selected?.let { person ->
        SdkBlockPersonDialog(
            session,
            person.id,
            displayName(person.nickname, person.username) ?: ui(R.string.unknown),
            blocked = true,
        ) {
            selected = null
        }
    }
}
