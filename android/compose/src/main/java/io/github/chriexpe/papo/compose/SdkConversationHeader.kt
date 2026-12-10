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
import androidx.compose.runtime.saveable.rememberSaveable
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
import com.papo.sdk.generated.FfiConnectionState
import kotlinx.coroutines.delay

/** Original translucent channel header; a metadata update does not reset the native expansion. */
@Composable
internal fun BoxScope.SdkConversationHeader(
    target: SdkConversationTarget,
    connection: FfiConnectionState?,
    onBack: () -> Unit,
    onPins: () -> Unit,
    onMembers: () -> Unit,
    onReconnect: () -> Unit,
    onHeight: (Dp, Dp) -> Unit,
) {
    NativeConversationHeader(
        target.id,
        target.title,
        target.topic,
        target.isDirect,
        onBack,
        onPins,
        onMembers,
        onHeight,
    ) {
        if (connection != FfiConnectionState.Online)
            GlassPill(Modifier.padding(top = 8.dp), radius = 24) {
                ConnectionBanner(
                    if (
                        connection is FfiConnectionState.Connecting ||
                            connection is FfiConnectionState.Backoff
                    )
                        "connecting"
                    else "offline",
                    onReconnect,
                )
            }
    }
}

/** Native header geometry also used by an explicit offline sample, without connection claims. */
@Composable
internal fun BoxScope.NativeConversationHeader(
    id: String,
    title: String,
    topic: String,
    direct: Boolean,
    onBack: () -> Unit,
    onPins: () -> Unit,
    onMembers: () -> Unit,
    onHeight: (Dp, Dp) -> Unit,
    status: @Composable ColumnScope.() -> Unit = {},
) {
    val appearance = LocalClientPreferences.current
    val dimensions = LocalUiDimensions.current
    val density = LocalDensity.current
    var expanded by
        rememberSaveable(id) {
            mutableStateOf(appearance.showDescription && topic.isNotBlank())
        }
    var touched by remember(id) { mutableStateOf(false) }
    LaunchedEffect(id) {
        if (expanded) {
            delay(6000)
            if (!touched) expanded = false
        }
    }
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
                val measured = with(density) { it.height.toDp() }
                onHeight(measured + dimensions.floatingPadding * 2 + 8.dp, measured - 8.dp)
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
                            ui(
                                if (expanded) R.string.hide_channel_description
                                else R.string.show_channel_description
                            ),
                    ) {
                        touched = true
                        expanded = !expanded
                    }
                    .semantics {
                        stateDescription =
                            ui(if (expanded) R.string.expanded else R.string.collapsed)
                    }
            ) {
                Row(
                    Modifier.fillMaxWidth().padding(dimensions.surfaceInset),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Row(Modifier.width(96.dp), verticalAlignment = Alignment.CenterVertically) {
                        IconButton(onClick = onBack) {
                            Icon(Icons.Outlined.ArrowBack, ui(R.string.back_to_conversations))
                        }
                        UpdateIndicator()
                    }
                    Text(
                        title,
                        Modifier.weight(1f).padding(horizontal = 4.dp),
                        textAlign = TextAlign.Center,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    IconButton(onClick = onPins) {
                        Icon(Icons.Outlined.PushPin, ui(R.string.pinned_messages))
                    }
                    IconButton(onClick = onMembers) {
                        Icon(Icons.Outlined.PeopleOutline, ui(R.string.community_members))
                    }
                }
                if (expanded)
                    Text(
                        topic.ifBlank {
                            if (direct) ui(R.string.direct_conversation_with_1_s, title)
                            else ui(R.string.no_channel_description_yet)
                        },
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
        status()
    }
}
