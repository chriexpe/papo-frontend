@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiChangeChannelPositionRequest
import com.papo.sdk.generated.FfiChannelItem
import com.papo.sdk.generated.FfiChannelKind
import com.papo.sdk.generated.FfiChannelPermissionEntry
import com.papo.sdk.generated.FfiChannelPermissions
import com.papo.sdk.generated.FfiCreateChannelRequest
import com.papo.sdk.generated.FfiOperationValue
import com.papo.sdk.generated.FfiUpdateChannelPermissionsRequest
import com.papo.sdk.generated.FfiUpdateChannelRequest
import dev.chrisbanes.haze.hazeSource
import kotlinx.coroutines.CancellationException

/** A channel name's longest length, in characters (the backend's). */
private const val CHANNEL_NAME_MOST = 32

/** A channel description's longest length, in characters (the backend's). */
private const val CHANNEL_TOPIC_MOST = 512

private fun String.characters() = codePointCount(0, length)

/**
 * The server's channels in the SDK's list order, in the established layout: Create channel and
 * Create category, and each channel with Move up and Move down among its siblings (`moveChannel`,
 * the backend's positions).
 */
@Composable
internal fun ServerChannelList(scope: AccountScope, calls: AdminCalls, open: (String) -> Unit) {
    val channels = scope.channels.rows.items
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-channels"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(enabled = !calls.busy, onClick = { open(NEW_CHANNEL) }) {
                    Icon(Icons.Outlined.Add, null)
                    Text(ui(R.string.create_channel))
                }
                OutlinedButton(enabled = !calls.busy, onClick = { open(NEW_CATEGORY) }) {
                    Text(ui(R.string.create_category))
                }
            }
        }
        if (channels.isEmpty())
            item {
                AdministrationEmpty(
                    ui(R.string.no_channels_yet_create_a_text_channel_to_get_started)
                )
            }
        items(channels, key = { it.id }) { channel ->
            val siblings = channels.filter { it.parentId == channel.parentId }
            val index = siblings.indexOfFirst { it.id == channel.id }
            fun move(to: FfiChannelItem) {
                val from = channel.position ?: return
                val target = to.position ?: return
                calls.run(ui(R.string.channel_moved)) {
                    scope.session
                        .operations()
                        .moveChannel(
                            channel.id,
                            FfiChangeChannelPositionRequest(from, target, channel.parentId),
                        )
                }
            }
            SettingsCard {
                SettingsLink(
                    channel.name.orEmpty(),
                    if (channel.kind == FfiChannelKind.CATEGORY) uiLabel("Category")
                    else
                        listOfNotNull(
                                channels.find { it.id == channel.parentId }?.name,
                                if (channel.kind == FfiChannelKind.VOICE) ui(R.string.voice_channel)
                                else ui(R.string.text_channel),
                            )
                            .joinToString(" · "),
                    when (channel.kind) {
                        FfiChannelKind.CATEGORY -> Icons.Outlined.Folder
                        FfiChannelKind.VOICE -> Icons.Outlined.VolumeUp
                        else -> Icons.Outlined.Tag
                    },
                    { open(channel.id) },
                )
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 8.dp),
                    horizontalArrangement = Arrangement.End,
                ) {
                    IconButton(
                        enabled = !calls.busy && index > 0,
                        onClick = { move(siblings[index - 1]) },
                    ) {
                        Icon(
                            Icons.Outlined.ArrowUpward,
                            ui(R.string.move_1_s_up, channel.name.orEmpty()),
                        )
                    }
                    IconButton(
                        enabled = !calls.busy && index >= 0 && index < siblings.lastIndex,
                        onClick = { move(siblings[index + 1]) },
                    ) {
                        Icon(
                            Icons.Outlined.ArrowDownward,
                            ui(R.string.move_1_s_down, channel.name.orEmpty()),
                        )
                    }
                }
            }
        }
    }
}

/** The editor's route for a new text or voice channel. */
internal const val NEW_CHANNEL = "new-channel"

/** The editor's route for a new category. */
internal const val NEW_CATEGORY = "new-category"

/**
 * One channel's name, kind and description (`createChannel` / `updateChannel`), its access, and
 * Delete; [id] is [NEW_CHANNEL] or [NEW_CATEGORY] for a new one. Emoji can be inserted into the
 * name or description, as before.
 */
@Composable
internal fun ServerChannelEditor(
    scope: AccountScope,
    calls: AdminCalls,
    id: String,
    onDirty: (Boolean) -> Unit,
    onSaved: () -> Unit,
    openAccess: (String) -> Unit,
) {
    val creating = id == NEW_CHANNEL || id == NEW_CATEGORY
    val existing = scope.channels.rows.items.firstOrNull { it.id == id }
    if (!creating && existing == null) {
        AdministrationEmpty(ui(R.string.this_channel_no_longer_exists))
        return
    }
    var nameField by
        rememberSaveable(id, stateSaver = TextFieldValue.Saver) {
            mutableStateOf(TextFieldValue(existing?.name.orEmpty()))
        }
    var topicField by
        rememberSaveable(id, stateSaver = TextFieldValue.Saver) {
            mutableStateOf(TextFieldValue(existing?.topic.orEmpty()))
        }
    val name = nameField.text
    val topic = topicField.text
    var insertInto by remember(id) { mutableStateOf("name") }
    var kind by
        rememberSaveable(id) {
            mutableStateOf(
                existing?.kind
                    ?: if (id == NEW_CATEGORY) FfiChannelKind.CATEGORY else FfiChannelKind.TEXT
            )
        }
    val category = kind == FfiChannelKind.CATEGORY
    var delete by remember { mutableStateOf(false) }
    val changed =
        if (creating) name.isNotEmpty() || topic.isNotEmpty()
        else name != existing?.name.orEmpty() || topic != existing?.topic.orEmpty()
    SideEffect { onDirty(changed) }
    val valid =
        name.trim().isNotEmpty() &&
            name.characters() <= CHANNEL_NAME_MOST &&
            topic.characters() <= CHANNEL_TOPIC_MOST
    Box(Modifier.fillMaxSize()) {
        LazyColumn(
            Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-channel-editor"),
            contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            item {
                OutlinedTextField(
                    nameField,
                    { nameField = it },
                    Modifier.fillMaxWidth()
                        .onFocusChanged { if (it.isFocused) insertInto = "name" }
                        .testTag("admin-channel-name"),
                    label = {
                        Text(
                            if (category) ui(R.string.category_name) else ui(R.string.channel_name)
                        )
                    },
                    singleLine = true,
                    enabled = !calls.busy,
                    isError = name.characters() > CHANNEL_NAME_MOST,
                    supportingText = { Text(ui(R.string.up_to_32_characters)) },
                )
            }
            item {
                SettingsLabel(ui(R.string.type))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    (if (category) listOf(FfiChannelKind.CATEGORY to "Category")
                        else listOf(FfiChannelKind.TEXT to "Text", FfiChannelKind.VOICE to "Voice"))
                        .forEach { (value, label) ->
                            FilterChip(
                                kind == value,
                                { kind = value },
                                label = { Text(uiLabel(label)) },
                                enabled = creating && !calls.busy && !category,
                            )
                        }
                }
                if (!creating)
                    Text(
                        ui(R.string.the_channel_type_is_fixed_after_creation),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
            }
            if (!category) {
                item {
                    OutlinedTextField(
                        topicField,
                        { topicField = it },
                        Modifier.fillMaxWidth().onFocusChanged {
                            if (it.isFocused) insertInto = "topic"
                        },
                        label = { Text(ui(R.string.description)) },
                        minLines = 3,
                        maxLines = 8,
                        enabled = !calls.busy,
                        isError = topic.characters() > CHANNEL_TOPIC_MOST,
                        supportingText = { Text("${topic.characters()} / $CHANNEL_TOPIC_MOST") },
                    )
                }
                if (!creating)
                    item {
                        SettingsCard {
                            SettingsLink(
                                ui(R.string.channel_access),
                                ui(R.string.read_send_moderate_and_connect_by_role),
                                Icons.Outlined.Lock,
                                { openAccess(id) },
                            )
                        }
                    }
            }
            item {
                Button(
                    enabled = valid && !calls.busy && (creating || changed),
                    onClick = {
                        val operations = scope.session.operations()
                        if (creating)
                            calls.run(
                                ui(
                                    if (category) R.string.category_created
                                    else R.string.channel_created
                                ),
                                done = onSaved,
                            ) {
                                operations.createChannel(
                                    FfiCreateChannelRequest(
                                        name.trim(),
                                        when (kind) {
                                            FfiChannelKind.CATEGORY -> "category"
                                            FfiChannelKind.VOICE -> "voice"
                                            else -> "text"
                                        },
                                        topic.trim().takeIf { !category && it.isNotEmpty() },
                                        null,
                                        null,
                                    )
                                )
                            }
                        else
                            calls.run(ui(R.string.channel_saved), done = onSaved) {
                                operations.updateChannel(
                                    id,
                                    FfiUpdateChannelRequest(
                                        name.trim(),
                                        topic.takeIf { !category },
                                    ),
                                )
                            }
                    },
                    modifier =
                        Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag("save-channel"),
                ) {
                    Text(
                        if (creating)
                            ui(if (category) R.string.create_category else R.string.create_channel)
                        else ui(R.string.save_channel)
                    )
                }
            }
            if (!creating)
                item {
                    OutlinedButton(
                        enabled = !calls.busy,
                        onClick = { delete = true },
                        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                    ) {
                        Icon(Icons.Outlined.DeleteOutline, null)
                        Spacer(Modifier.width(8.dp))
                        Text(
                            ui(if (category) R.string.delete_category else R.string.delete_channel),
                            color = MaterialTheme.colorScheme.error,
                        )
                    }
                }
        }
        AdministrationEmojiPicker(
            scope,
            enabled = !calls.busy,
            onPick = { choice ->
                if (insertInto == "topic" && !category)
                    topicField = insertAdministrationEmoji(topicField, choice)
                else nameField = insertAdministrationEmoji(nameField, choice)
            },
            modifier = Modifier.fillMaxSize(),
        )
    }
    if (delete)
        AdministrationDelete(
            ui(R.string.delete_named, name.ifBlank { ui(R.string.channel) }),
            if (category) ui(R.string.this_removes_the_category_other_channels_remain_available)
            else ui(R.string.this_permanently_deletes_the_channel_and_its_messages),
            calls.busy,
            { delete = false },
        ) {
            calls.run(
                ui(R.string.channel_deleted),
                done = {
                    delete = false
                    onSaved()
                },
            ) {
                scope.session.operations().deleteChannel(id)
            }
        }
}

/**
 * Who may read, send, moderate and connect in one channel, by role (the backend's per-role
 * overrides, read with `channelPermissions` and changed one role at a time).
 */
@Composable
internal fun ServerChannelAccess(scope: AccountScope, calls: AdminCalls, id: String) {
    var rules by remember(id) { mutableStateOf<List<FfiChannelPermissionEntry>?>(null) }
    var reload by remember(id) { mutableIntStateOf(0) }
    var editing by remember(id) { mutableStateOf<String?>(null) }
    LaunchedEffect(id, reload) {
        rules =
            try {
                val result = scope.session.operations().channelPermissions(id)
                (result.value as? FfiOperationValue.ChannelPermissions)
                    ?.value
                    ?.permissions
                    .orEmpty()
            } catch (cancellation: CancellationException) {
                throw cancellation
            } catch (_: Exception) {
                calls.error = ui(R.string.couldn_t_load_channel_access)
                emptyList()
            }
    }
    val roles = scope.roles
    val known = rules
    LazyColumn(
        Modifier.fillMaxSize().hazeSource(LocalHaze.current).testTag("admin-channel-access"),
        contentPadding = PaddingValues(20.dp, 8.dp, 20.dp, 32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Text(
                ui(R.string.channel_access_description),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (known == null) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        else if (known.isEmpty())
            item { AdministrationEmpty(ui(R.string.everyone_can_access_this_channel)) }
        known.orEmpty().forEach { rule ->
            val roleId = rule.roleId ?: return@forEach
            item(key = roleId) {
                ChannelRoleRule(
                    rule.roleName ?: roles.firstOrNull { it.id == roleId }?.name.orEmpty(),
                    rule.permissions,
                    expanded = editing == roleId,
                    busy = calls.busy,
                    onExpand = { editing = if (editing == roleId) null else roleId },
                    onSave = { permissions ->
                        calls.run(
                            ui(R.string.channel_access_saved),
                            done = {
                                editing = null
                                reload++
                            },
                        ) {
                            scope.session
                                .operations()
                                .updateChannelPermissions(
                                    id,
                                    roleId,
                                    FfiUpdateChannelPermissionsRequest(permissions),
                                )
                        }
                    },
                    onRemove = {
                        calls.run(
                            ui(R.string.role_rule_removed),
                            done = {
                                editing = null
                                reload++
                            },
                        ) {
                            scope.session.operations().removeChannelRole(id, roleId)
                        }
                    },
                )
            }
        }
        val unused = roles.filter { role -> known.orEmpty().none { it.roleId == role.id } }
        if (known != null && unused.isNotEmpty()) {
            item { SettingsLabel(ui(R.string.add_a_role)) }
            items(unused, key = { "add/${it.id}" }) { role ->
                ChannelRoleRule(
                    role.name.orEmpty(),
                    null,
                    expanded = editing == role.id,
                    busy = calls.busy,
                    onExpand = { editing = if (editing == role.id) null else role.id },
                    onSave = { permissions ->
                        calls.run(
                            ui(R.string.channel_access_saved),
                            done = {
                                editing = null
                                reload++
                            },
                        ) {
                            scope.session
                                .operations()
                                .updateChannelPermissions(
                                    id,
                                    role.id,
                                    FfiUpdateChannelPermissionsRequest(permissions),
                                )
                        }
                    },
                    onRemove = null,
                )
            }
        }
    }
}

/** One role's rule in a channel: its summary, and when expanded its four switches. */
@Composable
private fun ChannelRoleRule(
    name: String,
    permissions: FfiChannelPermissions?,
    expanded: Boolean,
    busy: Boolean,
    onExpand: () -> Unit,
    onSave: (FfiChannelPermissions) -> Unit,
    onRemove: (() -> Unit)?,
) {
    var read by remember(permissions) { mutableStateOf(permissions?.readChannel ?: true) }
    var send by remember(permissions) { mutableStateOf(permissions?.sendMessages ?: true) }
    var moderate by remember(permissions) { mutableStateOf(permissions?.deleteMessages ?: false) }
    var voice by remember(permissions) { mutableStateOf(permissions?.connectVoice ?: true) }
    SettingsCard {
        SettingsLink(
            name,
            if (permissions == null) ui(R.string.add_a_role)
            else
                listOfNotNull(
                        if (permissions.readChannel == true) ui(R.string.read_channel) else null,
                        if (permissions.sendMessages == true) ui(R.string.send_messages) else null,
                        if (permissions.deleteMessages == true) ui(R.string.moderate) else null,
                        if (permissions.connectVoice == true) ui(R.string.connect_to_voice)
                        else null,
                    )
                    .joinToString(" · ")
                    .ifEmpty { ui(R.string.no_permissions) },
            Icons.Outlined.Badge,
            onExpand,
        )
        if (expanded)
            Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                AdministrationToggle(ui(R.string.read_channel), read, !busy) { read = it }
                AdministrationToggle(ui(R.string.send_messages), send, !busy) { send = it }
                AdministrationToggle(ui(R.string.delete_messages), moderate, !busy) {
                    moderate = it
                }
                AdministrationToggle(ui(R.string.connect_to_voice), voice, !busy) { voice = it }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        enabled = !busy,
                        onClick = { onSave(FfiChannelPermissions(read, send, moderate, voice)) },
                    ) {
                        Text(ui(R.string.save))
                    }
                    if (onRemove != null)
                        TextButton(enabled = !busy, onClick = onRemove) {
                            Text(
                                ui(R.string.remove_role_rule),
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                }
            }
    }
}
