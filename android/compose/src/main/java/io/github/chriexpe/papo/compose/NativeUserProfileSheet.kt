@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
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
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import java.time.OffsetDateTime
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

/** Original profile sheet rendering; the caller supplies admitted SDK facts and actions. */
@Composable
internal fun NativeUserProfileSheet(
    server: NativeProfileDisplay,
    id: String,
    onDismiss: () -> Unit,
    onMessage: (String) -> Unit,
    onLoad: () -> Unit,
    nameColor: Color,
    avatar: @Composable (Modifier) -> Unit,
    banner: @Composable (Modifier) -> Unit,
    blockPerson: @Composable (() -> Unit) -> Unit,
    recoveryLink: @Composable (() -> Unit) -> Unit,
    canMessage: Boolean = true,
) {
    val person = server.person
    val profile = server.profile
    val name = person?.name ?: id
    val username = person?.username.orEmpty()
    val clipboard = LocalClipboardManager.current
    val blocked = server.blocked
    var blockDialog by remember(server.account, id) { mutableStateOf(false) }
    var resetLink by remember(id) { mutableStateOf(false) }
    var copied by remember(id) { mutableStateOf(false) }
    LaunchedEffect(server.account, id) { onLoad() }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        dragHandle = null,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        LazyColumn(
            Modifier.fillMaxWidth()
                .heightIn(
                    max =
                        androidx.compose.ui.platform.LocalConfiguration.current.screenHeightDp.dp *
                            .88f
                )
                .testTag("user-profile"),
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            item {
                BoxWithConstraints(Modifier.fillMaxWidth()) {
                    val bannerHeight = maxWidth / 3
                    banner(Modifier.fillMaxWidth().height(bannerHeight))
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
                            avatar(
                                Modifier.size(88.dp)
                                    .border(
                                        4.dp,
                                        MaterialTheme.colorScheme.surfaceContainerLow,
                                        CircleShape,
                                    )
                                    .padding(4.dp)
                            )
                            val presence = person?.presence ?: "unknown"
                            val color =
                                when (presence) {
                                    "online" -> Color(0xFF50B77B)
                                    "away" -> Color(0xFFF0B63F)
                                    "busy" -> Color(0xFFDC6666)
                                    else -> MaterialTheme.colorScheme.outline
                                }
                            Box(
                                Modifier.align(Alignment.BottomEnd)
                                    .padding(4.dp)
                                    .size(18.dp)
                                    .background(color, CircleShape)
                                    .border(
                                        3.dp,
                                        MaterialTheme.colorScheme.surfaceContainerLow,
                                        CircleShape,
                                    )
                                    .semantics {
                                        contentDescription =
                                            uiLabel(presence.replaceFirstChar(Char::uppercase))
                                    }
                            )
                        }
                        if (!profile?.statusMessage.isNullOrBlank())
                            Surface(
                                shape = RoundedCornerShape(16.dp),
                                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                modifier = Modifier.padding(bottom = 6.dp).weight(1f, fill = false),
                            ) {
                                Text(
                                    profile!!.statusMessage,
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
                            color = nameColor,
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
            if (profile?.loaded == false && server.connection == "online")
                item {
                    LinearProgressIndicator(
                        Modifier.fillMaxWidth().padding(horizontal = 24.dp).semantics {
                            contentDescription = ui(R.string.loading_profile)
                        }
                    )
                }
            if (!profile?.roles.isNullOrEmpty())
                item {
                    ProfileSection(ui(R.string.roles)) {
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            profile!!.roles.forEach { role ->
                                Surface(
                                    shape = RoundedCornerShape(12.dp),
                                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                ) {
                                    Row(
                                        Modifier.padding(horizontal = 10.dp, vertical = 7.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        Box(
                                            Modifier.size(8.dp)
                                                .background(
                                                    roleColor(
                                                        role.color,
                                                        MaterialTheme.colorScheme.primary,
                                                    ),
                                                    CircleShape,
                                                )
                                        )
                                        Text(
                                            role.name,
                                            style = MaterialTheme.typography.labelMedium,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            if (!profile?.description.isNullOrBlank() || !profile?.createdAt.isNullOrBlank())
                item {
                    ProfileSection(ui(R.string.about_2)) {
                        if (!profile?.description.isNullOrBlank())
                            SelectionContainer {
                                Text(
                                    profile!!.description,
                                    style = MaterialTheme.typography.bodyMedium,
                                )
                            }
                        val date =
                            remember(profile?.createdAt, AppLanguage.locale) {
                                runCatching {
                                    OffsetDateTime.parse(profile?.createdAt)
                                        .format(
                                            DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM)
                                                .withLocale(AppLanguage.locale)
                                        )
                                }
                                    .getOrNull()
                            }
                        date?.let {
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
                    if (id != server.me && blocked != true)
                        ListItem(
                            headlineContent = {
                                Text(
                                    ui(
                                        R.string.message_person,
                                        if (username.isBlank()) name else "@$username",
                                    )
                                )
                            },
                            leadingContent = { Icon(Icons.Outlined.ChatBubbleOutline, null) },
                            trailingContent = { Icon(Icons.Outlined.ChevronRight, null) },
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            modifier =
                                Modifier.clip(RoundedCornerShape(18.dp)).clickable(
                                    enabled = blocked == false && canMessage
                                ) {
                                    onMessage(id)
                                },
                        )
                    if (id != server.me)
                        ListItem(
                            headlineContent = {
                                Text(
                                    ui(
                                        if (blocked == true) R.string.unblock_person
                                        else R.string.block_person
                                    )
                                )
                            },
                            leadingContent = {
                                Icon(
                                    if (blocked == true) Icons.Outlined.PersonAdd
                                    else Icons.Outlined.PersonOff,
                                    null,
                                )
                            },
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            modifier =
                                Modifier.clip(RoundedCornerShape(18.dp))
                                    .testTag("profile-block-person")
                                    .clickable(enabled = blocked != null) { blockDialog = true },
                        )
                    if (server.canResetPasswords && !server.isDemo && id != server.me)
                        ListItem(
                            headlineContent = { Text(ui(R.string.generate_recovery_link_2)) },
                            leadingContent = { Icon(Icons.Outlined.Key, null) },
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            modifier =
                                Modifier.clip(RoundedCornerShape(18.dp)).clickable {
                                    resetLink = true
                                },
                        )
                    if (username.isNotBlank())
                        ListItem(
                            headlineContent = {
                                Text(
                                    if (copied) ui(R.string.copied_username)
                                    else ui(R.string.copy_username)
                                )
                            },
                            leadingContent = { Icon(Icons.Outlined.ContentCopy, null) },
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            modifier =
                                Modifier.clip(RoundedCornerShape(18.dp)).clickable {
                                    clipboard.setText(AnnotatedString(username))
                                    copied = true
                                },
                        )
                }
            }
        }
    }
    if (blockDialog)
        key(server.account, id) {
            blockPerson { blockDialog = false }
        }
    if (resetLink) recoveryLink { resetLink = false }
}

@Composable
private fun ProfileSection(label: String, content: @Composable ColumnScope.() -> Unit) {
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
