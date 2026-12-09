@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** Existing native DM row, shared while its legacy caller is retired by the final entry switch. */
@Composable
internal fun DirectMessageRow(
    id: String,
    name: String,
    serverName: String?,
    unread: Boolean,
    avatar: @Composable (Modifier) -> Unit,
    badges: @Composable () -> Unit,
    onProfile: () -> Unit,
    onOptions: () -> Unit,
    onOpen: () -> Unit,
) {
    DensityListItem(
        headlineContent = {
            Text(
                name,
                fontWeight = if (unread) FontWeight.SemiBold else FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        },
        supportingContent =
            serverName?.let { { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) } },
        leadingContent = {
            Box(
                Modifier.size(48.dp).clickable(onClick = onProfile),
                contentAlignment = Alignment.Center,
            ) {
                avatar(Modifier.size(LocalUiDimensions.current.listIcon))
            }
        },
        trailingContent = badges,
        modifier =
            Modifier.testTag("dm-$id")
                .clip(RoundedCornerShape(18.dp))
                .combinedClickable(
                    onClick = onOpen,
                    onLongClick = onOptions,
                    onLongClickLabel = ui(R.string.conversation_options),
                ),
    )
}
