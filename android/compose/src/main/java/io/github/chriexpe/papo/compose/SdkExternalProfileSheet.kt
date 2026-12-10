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
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiAvatarOwner
import com.papo.sdk.generated.FfiExternalAuthor

/** Original external identity sheet; its media grant comes from the selected shared message. */
@Composable
internal fun SdkExternalProfileSheet(
    owner: SdkSessionOwner,
    author: FfiExternalAuthor,
    avatarOwner: FfiAvatarOwner?,
    onDismiss: () -> Unit,
) {
    val name = author.name ?: ui(R.string.unknown)
    val provider = author.source ?: ui(R.string.unknown)
    val uriHandler = androidx.compose.ui.platform.LocalUriHandler.current
    val clipboard = LocalClipboardManager.current
    var copied by remember(author) { mutableStateOf(false) }
    val profile = externalProfileUrl(author.profileUrl.orEmpty())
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
                .testTag("external-profile"),
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            item {
                Box(
                    Modifier.fillMaxWidth()
                        .height(112.dp)
                        .background(MaterialTheme.colorScheme.primary.copy(alpha = .16f))
                ) {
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
                }
                SdkAvatar(
                    owner,
                    avatarOwner,
                    name,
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
                    Text(
                        ui(R.string.via_provider, provider),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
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
                    if (profile != null)
                        ListItem(
                            headlineContent = { Text(ui(R.string.open_external_profile)) },
                            leadingContent = { Icon(Icons.Outlined.OpenInNew, null) },
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            modifier =
                                Modifier.clip(RoundedCornerShape(18.dp)).clickable {
                                    uriHandler.openUri(profile)
                                },
                        )
                    ListItem(
                        headlineContent = {
                            Text(if (copied) ui(R.string.copied_name) else ui(R.string.copy_name))
                        },
                        leadingContent = { Icon(Icons.Outlined.ContentCopy, null) },
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        modifier =
                            Modifier.clip(RoundedCornerShape(18.dp)).clickable {
                                clipboard.setText(AnnotatedString(name))
                                copied = true
                            },
                    )
                }
            }
        }
    }
}
