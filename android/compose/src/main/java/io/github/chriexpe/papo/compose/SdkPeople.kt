@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.MemberGroupState
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.memberGroupDeliveries
import java.time.OffsetDateTime
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.CancellationException

@Composable
internal fun SdkPeople(session: FfiSession, onProfile: (String) -> Unit) {
    val groups = remember(session) { MemberGroupState() }
    val owner = LocalLifecycleOwner.current
    var error by remember(session) { mutableStateOf<Exception?>(null) }
    DisposableEffect(session, owner) {
        val job =
            session.memberGroupDeliveries().collectWhileActive(owner, onFailure = { error = it }) {
                groups.apply(it)
            }
        onDispose { job.cancel() }
    }
    DisposableEffect(groups) { onDispose { groups.close() } }
    LazyColumn(
        Modifier.fillMaxSize().testTag("community-members"),
        contentPadding = PaddingValues(12.dp),
    ) {
        item { Text(ui(R.string.community_members), style = MaterialTheme.typography.titleLarge) }
        error?.let { item { SettingsError(operationFailureMessage(it)) } }
        if (groups.kind == FfiMemberGroupKind.LOADING)
            item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        if (groups.kind == FfiMemberGroupKind.UNSORTED) {
            item { Text(ui(R.string.sdk_presence_unknown)) }
            items(groups.unsorted.items, key = { it.member.id }) {
                SdkMemberRow(session, it, onProfile)
            }
        } else {
            if (groups.online.items.isNotEmpty()) item { SettingsLabel(ui(R.string.online)) }
            items(groups.online.items, key = { it.member.id }) {
                SdkMemberRow(session, it, onProfile)
            }
            if (groups.offline.items.isNotEmpty()) item { SettingsLabel(ui(R.string.offline)) }
            items(groups.offline.items, key = { it.member.id }) {
                SdkMemberRow(session, it, onProfile)
            }
        }
    }
}

@Composable
private fun SdkMemberRow(session: FfiSession, row: FfiListedMember, onProfile: (String) -> Unit) {
    val name = displayName(row.member.nickname, row.member.username) ?: ui(R.string.unknown)
    ListItem(
        headlineContent = { Text(name) },
        supportingContent = { Text(row.statusMessage ?: sdkPresenceLabel(row.presence)) },
        leadingContent = { SdkUserAvatar(session, row.member.id, name) },
        modifier = Modifier.clip(RoundedCornerShape(12.dp)).clickable { onProfile(row.member.id) },
    )
}

internal fun sdkPresenceLabel(presence: FfiPresenceMark?): String =
    ui(
        when (presence) {
            FfiPresenceMark.AVAILABLE -> R.string.online
            FfiPresenceMark.AWAY -> R.string.away
            FfiPresenceMark.BUSY -> R.string.busy
            FfiPresenceMark.OFFLINE -> R.string.offline
            else -> R.string.sdk_presence_unknown
        }
    )

@Composable
internal fun SdkProfileSheet(
    session: FfiSession,
    id: String,
    onMessage: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val profile = rememberSdkProfiles(session).firstOrNull { it.member.id == id }
    val activity = rememberSdkPersonActivity(session, id)
    val blocked = rememberSdkBlocks(session).any { it.id == id }
    val capabilities = rememberSdkAccountCapabilities(session)
    val serverCapabilities = (capabilities?.server as? FfiServerCapabilitiesState.Available)?.value
    val form = rememberSdkForm(session, "profile-direct/$id") { SdkOperationForm(session) }
    var loading by remember(session, id) { mutableStateOf(true) }
    var error by remember(session, id) { mutableStateOf<Exception?>(null) }
    var retry by remember(session, id) { mutableIntStateOf(0) }
    var blockDialog by remember(session, id) { mutableStateOf(false) }
    var resetDialog by remember(session, id) { mutableStateOf(false) }
    var copied by remember(session, id) { mutableStateOf(false) }
    val clipboard = LocalClipboardManager.current
    val own = id == session.account().userId
    val name =
        displayName(profile?.member?.nickname, profile?.member?.username) ?: ui(R.string.unknown)
    LaunchedEffect(session, id, retry) {
        loading = true
        error = null
        try {
            session.loadProfiles(listOf(id))
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            error = failure
        } finally {
            loading = false
        }
    }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        dragHandle = null,
    ) {
        LazyColumn(
            Modifier.fillMaxWidth().testTag("user-profile"),
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            item {
                Box(
                    Modifier.fillMaxWidth()
                        .height(128.dp)
                        .background(MaterialTheme.colorScheme.primary.copy(alpha = .16f))
                ) {
                    profile?.bannerSource?.let { source ->
                        MediaImage(
                            SdkMediaInput.Source(session, source),
                            ui(R.string.profile_banner),
                        )
                    }
                    IconButton(onClick = onDismiss, modifier = Modifier.align(Alignment.TopEnd)) {
                        Icon(Icons.Outlined.Close, ui(R.string.close_profile))
                    }
                }
                Column(
                    Modifier.padding(horizontal = 24.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    SdkUserAvatar(session, id, name, Modifier.offset(y = (-28).dp).size(88.dp))
                    Text(
                        sdkPresenceLabel(activity?.presence),
                        style = MaterialTheme.typography.labelMedium,
                    )
                    SelectionContainer {
                        Text(name, style = MaterialTheme.typography.headlineSmall)
                    }
                    profile?.member?.username?.let {
                        Text("@$it", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    profile?.statusMessage?.takeIf { it.isNotBlank() }?.let { Text(it) }
                }
            }
            if (loading) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
            error?.let { item { SettingsError(operationFailureMessage(it)) { retry++ } } }
            if (!profile?.member?.roles.isNullOrEmpty())
                item {
                    SdkProfileSection(ui(R.string.roles)) {
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            profile!!.member.roles.forEach { role ->
                                Surface(
                                    shape = RoundedCornerShape(12.dp),
                                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                ) {
                                    Row(
                                        Modifier.padding(8.dp),
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        val color =
                                            role.rgb?.let {
                                                Color(
                                                    it.red.toInt(),
                                                    it.green.toInt(),
                                                    it.blue.toInt(),
                                                )
                                            } ?: MaterialTheme.colorScheme.primary
                                        Box(Modifier.size(8.dp).background(color, CircleShape))
                                        Text(
                                            role.name ?: ui(R.string.unknown),
                                            style = MaterialTheme.typography.labelMedium,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            profile?.let {
                item {
                    SdkProfileSection(ui(R.string.about_2)) {
                        it.description?.takeIf(String::isNotBlank)?.let { text ->
                            SelectionContainer { Text(text) }
                        }
                        it.memberSince?.let { raw ->
                            val date =
                                remember(raw, AppLanguage.locale) {
                                    runCatching {
                                        OffsetDateTime.parse(raw)
                                            .format(
                                                DateTimeFormatter.ofLocalizedDate(
                                                        FormatStyle.MEDIUM
                                                    )
                                                    .withLocale(AppLanguage.locale)
                                            )
                                    }
                                        .getOrNull()
                                }
                            date?.let {
                                Text(
                                    ui(R.string.member_since_1_s, it),
                                    style = MaterialTheme.typography.bodySmall,
                                )
                            }
                        }
                    }
                }
            }
            item {
                SdkOperationStatus(form, FfiMetadataScope.Social)
                Column(Modifier.padding(horizontal = 12.dp).navigationBarsPadding()) {
                    if (!own && !blocked)
                        SdkProfileMessageAction(
                            form,
                            name,
                            id,
                            onMessage = onMessage,
                        )
                    if (!own)
                        ListItem(
                            headlineContent = {
                                Text(
                                    ui(
                                        if (blocked) R.string.unblock_person
                                        else R.string.block_person
                                    )
                                )
                            },
                            leadingContent = {
                                Icon(
                                    if (blocked) Icons.Outlined.PersonAdd
                                    else Icons.Outlined.PersonOff,
                                    null,
                                )
                            },
                            modifier =
                                Modifier.testTag("profile-block-person").clickable {
                                    blockDialog = true
                                },
                        )
                    if (!own && serverCapabilities?.resetOtherPassword == true)
                        ListItem(
                            headlineContent = { Text(ui(R.string.generate_recovery_link_2)) },
                            leadingContent = { Icon(Icons.Outlined.Key, null) },
                            modifier = Modifier.clickable { resetDialog = true },
                        )
                    profile?.member?.username?.let { username ->
                        ListItem(
                            headlineContent = {
                                Text(
                                    ui(
                                        if (copied) R.string.copied_username
                                        else R.string.copy_username
                                    )
                                )
                            },
                            leadingContent = { Icon(Icons.Outlined.ContentCopy, null) },
                            modifier =
                                Modifier.clickable {
                                    clipboard.setText(AnnotatedString(username))
                                    copied = true
                                },
                        )
                    }
                }
            }
        }
    }
    if (blockDialog) SdkBlockPersonDialog(session, id, name, blocked) { blockDialog = false }
    if (resetDialog) SdkGenerateRecoveryLink(session, id, name) { resetDialog = false }
}

@Composable
private fun SdkProfileSection(label: String, content: @Composable ColumnScope.() -> Unit) {
    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = .5f))
    Column(
        Modifier.padding(horizontal = 24.dp, vertical = 16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Text(
            label,
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        content()
    }
}

/** A later explicit message action may start fresh after ACK; Unknown still needs review. */
@Composable
internal fun SdkProfileMessageAction(
    form: SdkOperationForm,
    name: String,
    id: String,
    onMessage: (String) -> Unit,
) {
    ListItem(
        headlineContent = { Text(ui(R.string.message_person, name)) },
        leadingContent = { Icon(Icons.Outlined.ChatBubbleOutline, null) },
        trailingContent = { Icon(Icons.Outlined.ChevronRight, null) },
        modifier =
            Modifier.testTag("profile-message").clickable(enabled = !form.busy && !form.unknown) {
                if (form.acknowledged) form.edited()
                form.submit(
                    accept = { value ->
                        (value as? FfiOperationValue.Direct)?.let { onMessage(it.value.id) }
                        false
                    }
                ) {
                    it.openDirectConversation(id)
                }
            },
    )
}
