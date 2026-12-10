package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** Original bottom navigation and global headers; navigation state stays with the native shell. */
@Composable
internal fun FloatingNavigation(
    selected: String,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val dimensions = LocalUiDimensions.current
    Row(
        modifier.widthIn(max = 400.dp).fillMaxWidth().height(IntrinsicSize.Min),
        horizontalArrangement = Arrangement.spacedBy(dimensions.contentGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlassPill(Modifier.weight(1f).fillMaxHeight().testTag("chat-navigation")) {
            Row(
                Modifier.padding(dimensions.navigationPadding),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                NavigationDestination(
                    "Chats",
                    Icons.Outlined.Forum,
                    selected == "Chats",
                    { onSelect("Chats") },
                    Modifier.weight(1f),
                )
                NavigationDestination(
                    "Direct",
                    Icons.Outlined.ChatBubbleOutline,
                    selected == "Direct",
                    { onSelect("Direct") },
                    Modifier.weight(1f),
                )
            }
        }
        GlassPill(
            Modifier.width(dimensions.navigationWidth)
                .fillMaxHeight()
                .testTag("servers-navigation"),
            radius = 24,
        ) {
            NavigationDestination(
                "Servers",
                Icons.Outlined.Dns,
                selected == "Servers",
                { onSelect("Servers") },
                Modifier.fillMaxSize().padding(dimensions.navigationPadding),
                radius = 18,
            )
        }
    }
}

@Composable
private fun NavigationDestination(
    name: String,
    icon: ImageVector,
    active: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    radius: Int = 25,
) {
    Column(
        modifier
            .clip(RoundedCornerShape(radius.dp))
            .background(
                if (active) MaterialTheme.colorScheme.primaryContainer else Color.Transparent
            )
            .selectable(selected = active, onClick = onClick, role = Role.Tab)
            .heightIn(min = LocalUiDimensions.current.navigationItemHeight)
            .padding(horizontal = 10.dp, vertical = LocalUiDimensions.current.navigationPadding),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
    ) {
        Icon(
            icon,
            null,
            Modifier.size(22.dp),
            tint =
                if (active) MaterialTheme.colorScheme.primary
                else MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Text(
            uiLabel(name),
            style = MaterialTheme.typography.labelSmall,
            fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
            maxLines = 1,
        )
    }
}

@Composable
internal fun GlobalAction(
    title: String,
    icon: ImageVector,
    count: Int?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    GlassPill(modifier, radius = 24) {
        Column(
            Modifier.fillMaxWidth()
                .heightIn(min = LocalUiDimensions.current.globalActionHeight)
                .clickable(onClick = onClick)
                .padding(LocalUiDimensions.current.rowPadding),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            BadgedBox(
                badge = {
                    if (count != null && count > 0)
                        Badge { Text(if (count > 99) "99+" else count.toString()) }
                }
            ) {
                Icon(icon, null, Modifier.size(24.dp))
            }
            Text(
                title,
                style = MaterialTheme.typography.labelLarge,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
internal fun GlobalHeader(title: String, onBack: () -> Unit, action: @Composable () -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().statusBarsPadding().padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        GlassPill {
            IconButton(onClick = onBack) {
                Icon(Icons.Outlined.ArrowBack, ui(R.string.back_to_servers))
            }
        }
        Text(
            title,
            Modifier.weight(1f),
            style = MaterialTheme.typography.headlineSmall,
            fontWeight = FontWeight.SemiBold,
        )
        action()
    }
}
