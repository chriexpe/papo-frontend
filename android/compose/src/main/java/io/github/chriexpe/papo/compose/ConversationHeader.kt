package io.github.chriexpe.papo.compose

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * The conversation's floating header: back, name, pins and members, the description it expands to,
 * and the connection banner under it. Status symbols keep a quiet background above it.
 */
@Composable
internal fun BoxScope.ConversationHeader(
    scope: AccountScope,
    channelName: String,
    channelTopic: String,
    direct: Boolean,
    descriptionExpanded: Boolean,
    onToggleDescription: () -> Unit,
    onBack: () -> Unit,
    onPins: () -> Unit,
    onHeight: (Dp) -> Unit,
) {
    val dimensions = LocalUiDimensions.current
    val density = LocalDensity.current
    // Content can continue behind glass, while system status symbols keep a quiet,
    // legible background even when a message scrolls under them.
    Box(
        Modifier.align(Alignment.TopCenter)
            .fillMaxWidth()
            .height(WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + 20.dp)
            .background(
                Brush.verticalGradient(
                    listOf(
                        MaterialTheme.colorScheme.background,
                        MaterialTheme.colorScheme.background,
                        Color.Transparent,
                    )
                )
            )
    )
    Column(
        Modifier.align(Alignment.TopCenter)
            .statusBarsPadding()
            .padding(horizontal = dimensions.floatingPadding, vertical = 8.dp)
            .onSizeChanged {
                val measuredHeight = with(density) { it.height.toDp() }
                onHeight(measuredHeight + dimensions.floatingPadding * 2 + 8.dp)
            }
    ) {
        GlassPill(Modifier.fillMaxWidth()) {
            Column(
                Modifier.fillMaxWidth()
                    .testTag("channel-header")
                    .animateContentSize()
                    .clickable(
                        role = Role.Button,
                        onClickLabel =
                            if (descriptionExpanded) ui(R.string.hide_channel_description)
                            else ui(R.string.show_channel_description),
                    ) {
                        onToggleDescription()
                    }
                    .semantics {
                        stateDescription =
                            if (descriptionExpanded) ui(R.string.expanded)
                            else ui(R.string.collapsed)
                    }
            ) {
                Row(
                    Modifier.fillMaxWidth().padding(dimensions.surfaceInset),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Row(
                        Modifier.width(96.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        IconButton(onClick = onBack) {
                            Icon(
                                Icons.Outlined.ArrowBack,
                                ui(R.string.back_to_conversations),
                            )
                        }
                        UpdateIndicator()
                    }
                    Text(
                        channelName,
                        modifier = Modifier.weight(1f).padding(horizontal = 4.dp),
                        textAlign = TextAlign.Center,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    IconButton(onClick = onPins) {
                        Icon(Icons.Outlined.PushPin, ui(R.string.pinned_messages))
                    }
                    // The member list moves with the people group.
                    IconButton(onClick = {}) {
                        Icon(
                            Icons.Outlined.PeopleOutline,
                            ui(R.string.community_members),
                        )
                    }
                }
                if (descriptionExpanded) {
                    Text(
                        channelTopic.ifBlank {
                            if (direct) ui(R.string.direct_conversation_with_1_s, channelName)
                            else ui(R.string.no_channel_description_yet)
                        },
                        modifier =
                            Modifier.fillMaxWidth()
                                .padding(horizontal = 20.dp)
                                .padding(top = 2.dp, bottom = 18.dp)
                                .heightIn(max = 160.dp)
                                .verticalScroll(rememberScrollState()),
                        textAlign = TextAlign.Center,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
        val connection = scope.connection
        if (connection != null && connection !is com.papo.sdk.generated.FfiConnectionState.Online)
            GlassPill(Modifier.padding(top = 8.dp), radius = 24) {
                ConnectionBanner(
                    if (connection is com.papo.sdk.generated.FfiConnectionState.Offline) "offline"
                    else "connecting"
                ) {
                    runCatching { scope.session.reconnect() }
                }
            }
    }
}
