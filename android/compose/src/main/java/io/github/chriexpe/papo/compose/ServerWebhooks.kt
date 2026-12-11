@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
)

package io.github.chriexpe.papo.compose

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.PersistableBundle
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.SecureFlagPolicy
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.generated.FfiChannelKind
import com.papo.sdk.generated.FfiCreateWebhookRequest
import com.papo.sdk.generated.FfiCreatedWebhook
import com.papo.sdk.generated.FfiCropRect
import com.papo.sdk.generated.FfiOperationValue
import com.papo.sdk.generated.FfiUpdateWebhookIdentityRequest
import com.papo.sdk.generated.FfiWebhook
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** A webhook name's longest length, in characters (the backend's). */
private const val WEBHOOK_NAME_MOST = 80

/** A webhook display name's longest length, in characters (the backend's). */
private const val WEBHOOK_DISPLAY_MOST = 100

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
private fun WebhookPicture(scope: AccountScope, hook: FfiWebhook, modifier: Modifier = Modifier) {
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
            Button(enabled = !calls.busy && hooks != null, onClick = { open(NEW_WEBHOOK) }) {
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
                    modifier = Modifier.clickable(enabled = !calls.busy) { open(hook.id!!) },
                )
                TextButton(enabled = !calls.busy, onClick = { revoking = hook }) {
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
            OutlinedButton(enabled = !calls.busy, onClick = { expanded = true }) {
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

/**
 * A webhook's display name (`updateWebhook`) and picture, framed in the image editor and cut by the
 * SDK (`updateWebhookImage`) when saved, or removed.
 */
@Composable
internal fun ServerWebhookIdentity(
    scope: AccountScope,
    calls: AdminCalls,
    list: ServerWebhookList,
    id: String,
    onDirty: (Boolean) -> Unit,
    onSaved: () -> Unit,
) {
    LaunchedEffect(list) { if (list.hooks == null) list.reload() }
    val hook = list.hooks?.firstOrNull { it.id == id }
    if (hook == null) {
        if (list.hooks == null && !list.failed) LinearProgressIndicator(Modifier.fillMaxWidth())
        else SettingsError(ui(R.string.webhook_missing))
        return
    }
    val saved = hook.displayName.orEmpty()
    var nickname by rememberSaveable(id) { mutableStateOf(saved) }
    // The picked picture and its framing wait for Save; the staged copy is released after.
    var picture by remember { mutableStateOf<EditorPicture?>(null) }
    var framed by remember { mutableStateOf<Pair<EditorPicture, FfiCropRect?>?>(null) }
    var removed by rememberSaveable(id) { mutableStateOf(false) }
    val context = LocalContext.current
    val coroutines = rememberCoroutineScope()
    DisposableEffect(id) { onDispose { framed?.first?.staged?.release() } }
    val picker =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri == null) return@rememberLauncherForActivityResult
            coroutines.launch {
                try {
                    picture = scope.stagePicture(context, uri)
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (_: AnimatedPictureException) {
                    calls.error = ui(R.string.picture_animated_unsupported)
                } catch (_: Exception) {
                    calls.error = ui(R.string.couldn_t_open_this_image)
                }
            }
        }
    val changed = nickname.trim() != saved || framed != null || removed
    SideEffect { onDirty(changed) }
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text(hook.name.orEmpty(), style = MaterialTheme.typography.titleLarge)
        OutlinedTextField(
            nickname,
            { nickname = it },
            Modifier.fillMaxWidth().testTag("webhook-nickname"),
            enabled = !calls.busy,
            label = { Text(ui(R.string.display_name)) },
            placeholder = { Text(hook.name.orEmpty()) },
            singleLine = true,
            isError = nickname.codePointCount(0, nickname.length) > WEBHOOK_DISPLAY_MOST,
            supportingText = { Text(ui(R.string.webhook_nickname_hint)) },
        )
        val chosen = framed
        if (chosen != null)
            CroppedPicture(
                chosen.first.preview,
                CropFrame.of(chosen.second, chosen.first.width, chosen.first.height),
                Modifier.size(112.dp).clip(CircleShape),
                pictureAspect = chosen.first.width.toFloat() / chosen.first.height,
            )
        else if (!removed) WebhookPicture(scope, hook, Modifier.size(80.dp))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(
                enabled = !calls.busy,
                onClick = {
                    picker.launch(arrayOf("image/png", "image/jpeg", "image/gif", "image/webp"))
                },
            ) {
                Text(ui(R.string.change_photo))
            }
            TextButton(
                enabled = !calls.busy,
                onClick = {
                    framed?.first?.staged?.release()
                    framed = null
                    removed = true
                },
            ) {
                Text(ui(R.string.remove_photo))
            }
            if (framed != null || removed)
                TextButton(
                    enabled = !calls.busy,
                    onClick = {
                        framed?.first?.staged?.release()
                        framed = null
                        removed = false
                    },
                ) {
                    Text(ui(R.string.webhook_keep_avatar))
                }
        }
        Text(ui(R.string.webhook_avatar_hint), color = MaterialTheme.colorScheme.onSurfaceVariant)
        Button(
            enabled =
                changed &&
                    !calls.busy &&
                    nickname.codePointCount(0, nickname.length) <= WEBHOOK_DISPLAY_MOST,
            onClick = {
                val name = nickname.trim()
                val image = framed
                calls.run(ui(R.string.webhook_identity_saved), done = onSaved) {
                    val operations = scope.session.operations()
                    if (name != saved || removed)
                        operations.updateWebhook(
                            id,
                            FfiUpdateWebhookIdentityRequest(
                                name,
                                if (removed) "" else null,
                                if (removed) "" else null,
                            ),
                        )
                    if (image != null)
                        operations.updateWebhookImage(id, image.first.staged, 0u, image.second)
                    list.reload()
                }
            },
        ) {
            Text(ui(R.string.save_changes))
        }
    }
    picture?.let { picked ->
        ImageEditor(
            picked,
            ImageUse.WebhookImage,
            onDismiss = {
                // Kept for Save when framed; released when the editor is cancelled.
                if (framed?.first !== picked) picked.staged.release()
                picture = null
            },
        ) { crop ->
            framed?.first?.staged?.release()
            framed = picked to crop
            removed = false
        }
    }
}

/**
 * A new webhook's token, shown once: never saved, closed when the app leaves the screen, kept out
 * of screenshots, and copied as sensitive.
 */
@Composable
internal fun WebhookTokenDialog(
    address: String,
    created: FfiCreatedWebhook,
    onDismiss: () -> Unit,
) {
    val token = remember(created) { String(created.token.copyBytes()) }
    var copied by remember { mutableStateOf(false) }
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val dismiss by rememberUpdatedState(onDismiss)
    DisposableEffect(lifecycle, created) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) dismiss()
        }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer) }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(securePolicy = SecureFlagPolicy.SecureOn),
        modifier = Modifier.testTag("webhook-token-dialog"),
        title = { Text(ui(R.string.webhook_token_title, created.webhook.name.orEmpty())) },
        text = {
            Column(
                Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(ui(R.string.webhook_token_warning))
                Text(token, fontFamily = FontFamily.Monospace)
                FilledTonalButton(
                    enabled = token.isNotBlank(),
                    onClick = {
                        val clip = ClipData.newPlainText(ui(R.string.webhook_token), token)
                        clip.description.extras =
                            PersistableBundle().apply {
                                putBoolean("android.content.extra.IS_SENSITIVE", true)
                            }
                        (context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager)
                            .setPrimaryClip(clip)
                        copied = true
                    },
                ) {
                    Text(ui(if (copied) R.string.copied else R.string.copy_token))
                }
                Text(
                    ui(R.string.webhook_execution_endpoint),
                    style = MaterialTheme.typography.labelLarge,
                )
                Text(
                    runCatching {
                            java.net
                                .URI(address)
                                .resolve("/webhooks/${created.webhook.id}/messages")
                                .toString()
                        }
                        .getOrDefault(""),
                    fontFamily = FontFamily.Monospace,
                )
                Text(
                    ui(R.string.webhook_token_header_hint),
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(ui(R.string.done)) } },
    )
}
