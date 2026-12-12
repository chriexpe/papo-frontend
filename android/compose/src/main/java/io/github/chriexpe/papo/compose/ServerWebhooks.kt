@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiChannelKind
import com.papo.sdk.generated.FfiCreateWebhookRequest
import com.papo.sdk.generated.FfiCreatedWebhook
import com.papo.sdk.generated.FfiOperationValue
import com.papo.sdk.generated.FfiWebhook
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** A webhook name's longest length, in characters (the backend's). */
private const val WEBHOOK_NAME_MOST = 80

/**
 * The server's webhooks, read with `webhooks()` when the page opens and after each change. A
 * creation whose answer was lost is not repeated: the list is read again instead.
 */
@Stable
internal class ServerWebhookList(private val scope: AccountScope) {
    var hooks by mutableStateOf<List<FfiWebhook>?>(null)
        private set

    var failed by mutableStateOf(false)
        private set

    /** The token of a webhook just created, shown once; never saved. */
    var issued by mutableStateOf<FfiCreatedWebhook?>(null)

    suspend fun reload() {
        failed = false
        hooks =
            try {
                (scope.session.operations().webhooks().value as? FfiOperationValue.Webhooks)
                    ?.value
                    ?.webhooks
                    .orEmpty()
                    .filter { it.revokedAt == null && it.id != null }
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                failed = true
                hooks
            }
    }
}

/** A webhook's picture, or its letter tile, from the account's SDK media. */
@Composable
internal fun WebhookPicture(scope: AccountScope, hook: FfiWebhook, modifier: Modifier = Modifier) {
    val id = hook.id ?: return
    val name = hook.displayName?.ifBlank { null } ?: hook.name.orEmpty()
    val image = scope.webhookAvatar(id)
    val context = LocalContext.current
    var loaded by remember(image) { mutableStateOf(false) }
    Box(modifier.size(40.dp).clip(CircleShape)) {
        if (!loaded) Avatar(name, Modifier.fillMaxSize())
        if (image != null)
            ManagedAsyncImage(
                image,
                null,
                MediaImages.loader(context),
                Modifier.fillMaxSize(),
                androidx.compose.ui.layout.ContentScale.Crop,
                onSuccess = { loaded = true },
                onError = { loaded = false },
                retentionKey = "webhook/${image.identity}",
                eager = true,
            )
    }
}

/** The route of the page creating a webhook. */
internal const val NEW_WEBHOOK = "new-webhook"

@Composable
internal fun ServerWebhooks(
    scope: AccountScope,
    calls: AdminCalls,
    list: ServerWebhookList,
    open: (String) -> Unit,
) {
    var revoking by remember { mutableStateOf<FfiWebhook?>(null) }
    LaunchedEffect(list) { list.reload() }
    val hooks = list.hooks
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-webhooks"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Button(
                enabled = !calls.busy && hooks != null,
                modifier = Modifier.testTag("create-webhook"),
                onClick = { open(NEW_WEBHOOK) },
            ) {
                Icon(Icons.Outlined.Add, null)
                Spacer(Modifier.width(8.dp))
                Text(ui(R.string.create_webhook))
            }
        }
        if (list.failed) item { SettingsError(ui(R.string.webhook_request_failed)) }
        if (hooks == null && !list.failed) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        if (hooks != null && hooks.isEmpty()) item { AdministrationEmpty(ui(R.string.no_webhooks)) }
        items(hooks.orEmpty(), key = { it.id!! }) { hook ->
            SettingsCard {
                ListItem(
                    headlineContent = {
                        Text(hook.name.orEmpty(), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    },
                    supportingContent = {
                        Column {
                            val shown = hook.displayName.orEmpty()
                            if (shown.isNotBlank()) Text(ui(R.string.webhook_displays_as, shown))
                            Text(
                                scope.channels.rows.items
                                    .firstOrNull { it.id == hook.channelId }
                                    ?.name ?: hook.channelId.orEmpty()
                            )
                        }
                    },
                    leadingContent = { WebhookPicture(scope, hook) },
                    trailingContent = { Icon(Icons.Outlined.ChevronRight, null) },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier =
                        Modifier.testTag("webhook-${hook.id}").clickable(enabled = !calls.busy) {
                            open(hook.id!!)
                        },
                )
                TextButton(
                    enabled = !calls.busy,
                    modifier = Modifier.testTag("revoke-${hook.id}"),
                    onClick = { revoking = hook },
                ) {
                    Icon(Icons.Outlined.LinkOff, null)
                    Spacer(Modifier.width(8.dp))
                    Text(ui(R.string.revoke_webhook), color = MaterialTheme.colorScheme.error)
                }
            }
        }
    }
    revoking?.let { hook ->
        AlertDialog(
            onDismissRequest = { if (!calls.busy) revoking = null },
            title = { Text(ui(R.string.revoke_webhook_title, hook.name.orEmpty())) },
            text = { Text(ui(R.string.revoke_webhook_explanation)) },
            confirmButton = {
                TextButton(
                    enabled = !calls.busy,
                    modifier = Modifier.testTag("confirm-revoke-webhook"),
                    onClick = {
                        calls.run(ui(R.string.webhook_revoked), done = { revoking = null }) {
                            scope.session.operations().deleteWebhook(hook.id!!)
                            list.reload()
                        }
                    },
                ) {
                    Text(ui(R.string.revoke_webhook))
                }
            },
            dismissButton = {
                TextButton(enabled = !calls.busy, onClick = { revoking = null }) {
                    Text(ui(R.string.cancel))
                }
            },
        )
    }
}

/**
 * A new webhook's name and channel (`createWebhook`). Its token is shown once afterwards; an
 * uncertain answer reads the list again and asks to check it rather than creating a second one.
 */
@Composable
internal fun NewServerWebhook(
    scope: AccountScope,
    calls: AdminCalls,
    list: ServerWebhookList,
    onDirty: (Boolean) -> Unit,
    onSaved: () -> Unit,
) {
    var name by rememberSaveable { mutableStateOf("") }
    var selected by rememberSaveable { mutableStateOf("") }
    var expanded by remember { mutableStateOf(false) }
    var unconfirmed by remember { mutableStateOf(false) }
    val coroutines = rememberCoroutineScope()
    val channels = scope.channels.rows.items.filter { it.kind != FfiChannelKind.CATEGORY }
    SideEffect { onDirty(name.isNotEmpty() || selected.isNotEmpty()) }
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        OutlinedTextField(
            name,
            { name = it },
            Modifier.fillMaxWidth().testTag("webhook-name"),
            singleLine = true,
            enabled = !calls.busy,
            label = { Text(ui(R.string.webhook_name)) },
            isError = name.codePointCount(0, name.length) > WEBHOOK_NAME_MOST,
            supportingText = { Text(ui(R.string.webhook_name_limit)) },
        )
        Box {
            OutlinedButton(
                enabled = !calls.busy,
                modifier = Modifier.testTag("webhook-channel"),
                onClick = { expanded = true },
            ) {
                Text(
                    channels.firstOrNull { it.id == selected }?.name ?: ui(R.string.choose_channel)
                )
                Icon(Icons.Outlined.ExpandMore, null)
            }
            DropdownMenu(expanded, { expanded = false }) {
                channels.forEach { channel ->
                    DropdownMenuItem(
                        text = { Text(channel.name.orEmpty()) },
                        onClick = {
                            selected = channel.id
                            expanded = false
                        },
                        leadingIcon = {
                            Icon(
                                if (channel.kind == FfiChannelKind.VOICE) Icons.Outlined.VolumeUp
                                else Icons.Outlined.Tag,
                                null,
                            )
                        },
                    )
                }
            }
        }
        if (channels.isEmpty()) Text(ui(R.string.webhook_no_channels))
        Button(
            modifier = Modifier.testTag("save-new-webhook"),
            enabled =
                !calls.busy &&
                    !unconfirmed &&
                    name.trim().isNotEmpty() &&
                    name.codePointCount(0, name.length) <= WEBHOOK_NAME_MOST &&
                    channels.any { it.id == selected },
            onClick = {
                coroutines.launch {
                    try {
                        val result =
                            scope.session
                                .operations()
                                .createWebhook(FfiCreateWebhookRequest(selected, name.trim()))
                        list.issued = (result.value as? FfiOperationValue.CreatedWebhook)?.value
                        list.reload()
                        onSaved()
                    } catch (cancellation: CancellationException) {
                        throw cancellation
                    } catch (_: Exception) {
                        // It may exist now: read the list, never create it again from here.
                        unconfirmed = true
                        list.reload()
                    }
                }
            },
        ) {
            Text(ui(R.string.create_webhook))
        }
        if (unconfirmed) Text(ui(R.string.webhook_check_list))
    }
}
