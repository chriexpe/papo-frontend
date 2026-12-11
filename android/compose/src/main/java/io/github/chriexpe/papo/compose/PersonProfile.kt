@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Key
import androidx.compose.material.icons.outlined.PersonAdd
import androidx.compose.material.icons.outlined.PersonOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.generated.FfiPresenceMark
import java.time.OffsetDateTime
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.launch

/** A profile's banner from the SDK's media, cropped to its box; the plain surface without one. */
@Composable
internal fun PersonBanner(scope: AccountScope, media: String?, modifier: Modifier) {
    val context = LocalContext.current
    Box(modifier.background(MaterialTheme.colorScheme.surfaceContainerHigh)) {
        if (media != null)
            AsyncImage(
                remember(media) {
                    ImageRequest.Builder(context)
                        .data(scope.media(FfiMediaSource.Blob(media)))
                        .build()
                },
                null,
                imageLoader = MediaImages.loader(context),
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
    }
}

/**
 * Someone's profile card, in the established layout: banner, avatar with presence, status, name and
 * username, roles, about and member since, then Message, Block or Unblock and Copy username.
 * Everything comes from the SDK's people projections.
 */
@Composable
internal fun UserProfileSheet(
    scope: AccountScope,
    id: String,
    onDismiss: () -> Unit,
    onMessage: (String) -> Unit,
) {
    val person = scope.member(id)
    val profile = scope.profile(id)
    val name = scope.memberName(id) ?: ui(R.string.someone)
    val username = person?.username.orEmpty()
    val clipboard = LocalClipboardManager.current
    val mine = id == scope.account.userId
    val blocked = scope.blocked(id)
    LaunchedEffect(scope, id) { scope.showProfile(id) }
    var blockDialog by remember(id) { mutableStateOf(false) }
    var recoveryLink by remember(id) { mutableStateOf(false) }
    var copied by remember(id) { mutableStateOf(false) }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        dragHandle = null,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        LazyColumn(
            Modifier.fillMaxWidth()
                .heightIn(max = LocalConfiguration.current.screenHeightDp.dp * .88f)
                .testTag("user-profile"),
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            item {
                BoxWithConstraints(Modifier.fillMaxWidth()) {
                    val bannerHeight = maxWidth / 3
                    PersonBanner(
                        scope,
                        profile?.bannerMedia,
                        Modifier.fillMaxWidth().height(bannerHeight),
                    )
                    Box(
                        Modifier.align(Alignment.TopCenter)
                            .padding(top = 8.dp)
                            .size(32.dp, 4.dp)
                            .background(
                                MaterialTheme.colorScheme.onSurface.copy(alpha = .3f),
                                CircleShape,
                            )
                    )
                    GlassPill(Modifier.align(Alignment.TopEnd).padding(8.dp)) {
                        IconButton(onClick = onDismiss) {
                            Icon(Icons.Outlined.Close, ui(R.string.close_profile))
                        }
                    }
                    Row(
                        Modifier.padding(top = bannerHeight - 36.dp, start = 20.dp, end = 20.dp),
                        verticalAlignment = Alignment.Bottom,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Box(Modifier.size(88.dp)) {
                            UserAvatar(
                                id,
                                name,
                                Modifier.size(88.dp)
                                    .border(
                                        4.dp,
                                        MaterialTheme.colorScheme.surfaceContainerLow,
                                        CircleShape,
                                    )
                                    .padding(4.dp),
                            )
                            PresenceDot(scope.presence(id), Modifier.align(Alignment.BottomEnd))
                        }
                        val status = profile?.statusMessage
                        if (!status.isNullOrBlank())
                            Surface(
                                shape = RoundedCornerShape(16.dp),
                                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                modifier = Modifier.padding(bottom = 6.dp).weight(1f, fill = false),
                            ) {
                                Text(
                                    status,
                                    Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                                    style = MaterialTheme.typography.bodySmall,
                                    maxLines = 3,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                    }
                }
                Column(
                    Modifier.padding(horizontal = 24.dp, vertical = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    SelectionContainer {
                        Text(
                            name,
                            color = userNameColor(id),
                            style = MaterialTheme.typography.headlineSmall,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                    if (username.isNotBlank())
                        Text(
                            "@$username",
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                }
            }
            val roles = person?.roles.orEmpty()
            if (roles.isNotEmpty())
                item {
                    ProfileSection(ui(R.string.roles)) {
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            roles.forEach { role ->
                                Surface(
                                    shape = RoundedCornerShape(12.dp),
                                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                ) {
                                    Row(
                                        Modifier.padding(horizontal = 10.dp, vertical = 7.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        val colour = role.rgb
                                        Box(
                                            Modifier.size(8.dp)
                                                .background(
                                                    if (colour != null)
                                                        Color(
                                                            colour.red.toInt(),
                                                            colour.green.toInt(),
                                                            colour.blue.toInt(),
                                                        )
                                                    else MaterialTheme.colorScheme.primary,
                                                    CircleShape,
                                                )
                                        )
                                        Text(
                                            role.name.orEmpty(),
                                            style = MaterialTheme.typography.labelMedium,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            val description = profile?.description
            val since =
                profile?.memberSince?.let { raw ->
                    runCatching {
                        OffsetDateTime.parse(raw)
                            .format(
                                DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM)
                                    .withLocale(AppLanguage.locale)
                            )
                    }
                        .getOrNull()
                }
            if (!description.isNullOrBlank() || since != null)
                item {
                    ProfileSection(ui(R.string.about_2)) {
                        if (!description.isNullOrBlank())
                            SelectionContainer {
                                Text(description, style = MaterialTheme.typography.bodyMedium)
                            }
                        since?.let {
                            Text(
                                ui(R.string.member_since_1_s, it),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            item {
                HorizontalDivider(
                    color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = .5f)
                )
                Column(Modifier.padding(horizontal = 12.dp).navigationBarsPadding()) {
                    if (!mine && !blocked)
                        ProfileAction(
                            ui(
                                R.string.message_person,
                                if (username.isBlank()) name else "@$username",
                            ),
                            Icons.Outlined.ChatBubbleOutline,
                            trailing = true,
                        ) {
                            onMessage(id)
                        }
                    if (!mine)
                        ProfileAction(
                            ui(if (blocked) R.string.unblock_person else R.string.block_person),
                            if (blocked) Icons.Outlined.PersonAdd else Icons.Outlined.PersonOff,
                            tag = "profile-block-person",
                        ) {
                            blockDialog = true
                        }
                    if (!mine && scope.serverCapabilities?.resetOtherPassword == true)
                        ProfileAction(ui(R.string.generate_recovery_link_2), Icons.Outlined.Key) {
                            recoveryLink = true
                        }
                    if (username.isNotBlank())
                        ProfileAction(
                            if (copied) ui(R.string.copied_username)
                            else ui(R.string.copy_username),
                            Icons.Outlined.ContentCopy,
                        ) {
                            clipboard.setText(AnnotatedString(username))
                            copied = true
                        }
                }
            }
        }
    }
    if (blockDialog) PersonBlockDialog(scope, id, name, blocked) { blockDialog = false }
    if (recoveryLink) RecoveryLinkDialog(scope, id, name) { recoveryLink = false }
}

@Composable
private fun PresenceDot(presence: FfiPresenceMark?, modifier: Modifier) {
    val (color, label) =
        when (presence) {
            FfiPresenceMark.AVAILABLE -> Color(0xFF50B77B) to "Online"
            FfiPresenceMark.AWAY -> Color(0xFFF0B63F) to "Away"
            FfiPresenceMark.BUSY -> Color(0xFFDC6666) to "Busy"
            else -> MaterialTheme.colorScheme.outline to "Offline"
        }
    Box(
        modifier
            .padding(4.dp)
            .size(18.dp)
            .background(color, CircleShape)
            .border(3.dp, MaterialTheme.colorScheme.surfaceContainerLow, CircleShape)
            .semantics { contentDescription = uiLabel(label) }
    )
}

@Composable
private fun ProfileAction(
    label: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    trailing: Boolean = false,
    tag: String = "",
    onClick: () -> Unit,
) {
    ListItem(
        headlineContent = { Text(label) },
        leadingContent = { Icon(icon, null) },
        trailingContent =
            if (trailing) {
                { Icon(Icons.Outlined.ChevronRight, null) }
            } else null,
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier =
            Modifier.clip(RoundedCornerShape(18.dp))
                .then(if (tag.isNotEmpty()) Modifier.testTag(tag) else Modifier)
                .clickable(onClick = onClick),
    )
}

@Composable
private fun ProfileSection(label: String, content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            label,
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        content()
    }
}

/** Blocking or unblocking asks first; the SDK applies it and its block list follows. */
@Composable
internal fun PersonBlockDialog(
    scope: AccountScope,
    id: String,
    name: String,
    blocked: Boolean,
    onDismiss: () -> Unit,
) {
    val coroutines = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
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
                if (error.isNotBlank()) Text(error, color = MaterialTheme.colorScheme.error)
            }
        },
        confirmButton = {
            TextButton(
                enabled = !busy,
                onClick = {
                    busy = true
                    error = ""
                    coroutines.launch {
                        try {
                            if (blocked) scope.session.operations().unblockUser(id)
                            else scope.session.operations().blockUser(id)
                            onDismiss()
                        } catch (cancellation: CancellationException) {
                            throw cancellation
                        } catch (_: Exception) {
                            error = ui(R.string.sign_in_error_failed)
                        } finally {
                            busy = false
                        }
                    }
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

/** A bridged or app author's card: who they are, where from, their page and Copy name. */
@Composable
internal fun ExternalProfileSheet(message: MessageItem, onDismiss: () -> Unit) {
    val author = message.external ?: return
    val name = author.name ?: ui(R.string.someone)
    val uriHandler = LocalUriHandler.current
    val clipboard = LocalClipboardManager.current
    var copied by remember(author) { mutableStateOf(false) }
    val page = author.profileUrl?.let { markdownHref("", it) }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        dragHandle = null,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        LazyColumn(
            Modifier.fillMaxWidth()
                .heightIn(max = LocalConfiguration.current.screenHeightDp.dp * .88f)
                .testTag("external-profile"),
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            item {
                Box(
                    Modifier.fillMaxWidth()
                        .height(112.dp)
                        .background(MaterialTheme.colorScheme.primary.copy(alpha = .16f))
                ) {
                    GlassPill(Modifier.align(Alignment.TopEnd).padding(8.dp)) {
                        IconButton(onClick = onDismiss) {
                            Icon(Icons.Outlined.Close, ui(R.string.close_profile))
                        }
                    }
                }
                WebhookAvatar(
                    message,
                    Modifier.padding(start = 20.dp)
                        .offset(y = (-36).dp)
                        .size(88.dp)
                        .border(4.dp, MaterialTheme.colorScheme.surfaceContainerLow, CircleShape)
                        .padding(4.dp),
                )
                Column(
                    Modifier.offset(y = (-24).dp).padding(horizontal = 24.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        SelectionContainer(Modifier.weight(1f, fill = false)) {
                            Text(
                                name,
                                style = MaterialTheme.typography.headlineSmall,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                        AppBadge()
                    }
                    author.source?.let {
                        Text(
                            ui(R.string.via_provider, it),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                HorizontalDivider(
                    color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = .5f)
                )
                Text(
                    ui(R.string.this_identity_is_provided_by_an_app_integration),
                    Modifier.padding(horizontal = 24.dp, vertical = 20.dp),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            item {
                Column(Modifier.padding(horizontal = 12.dp).navigationBarsPadding()) {
                    if (page != null)
                        ProfileAction(
                            ui(R.string.open_external_profile),
                            Icons.AutoMirrored.Outlined.OpenInNew,
                        ) {
                            runCatching { uriHandler.openUri(page) }
                        }
                    ProfileAction(
                        if (copied) ui(R.string.copied_name) else ui(R.string.copy_name),
                        Icons.Outlined.ContentCopy,
                    ) {
                        clipboard.setText(AnnotatedString(name))
                        copied = true
                    }
                }
            }
        }
    }
}
