@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import coil3.request.ImageRequest

internal val LocalOpenProfile = compositionLocalOf<(String) -> Unit> { {} }

/**
 * Avatar bytes stay out of frequently polled snapshots. Both encoded and decoded images are scoped
 * to the server, account, user and image revision.
 */
@Composable
internal fun UserAvatar(
    id: String,
    name: String,
    modifier: Modifier = Modifier,
    shape: androidx.compose.ui.graphics.Shape = CircleShape,
) {
    // The shown account's picture of this person; null keeps the letter tile.
    val image = LocalAccountScope.current?.avatar(id)
    val context = LocalContext.current
    key(image?.identity) {
        var loaded by remember { mutableStateOf(false) }
        Box(
            modifier.size(40.dp).clip(shape).testTag("avatar-$id").semantics {
                contentDescription = ui(R.string.member_avatar, name)
                stateDescription = if (loaded) ui(R.string.avatar_loaded) else uiLabel("Initials")
            },
            contentAlignment = Alignment.Center,
        ) {
            if (!loaded) Avatar(name, Modifier.fillMaxSize(), shape)
            if (image != null)
                ManagedAsyncImage(
                    ImageRequest.Builder(context).data(image).size(256).build(),
                    null,
                    MediaImages.loader(context),
                    modifier = Modifier.fillMaxSize(),
                    contentScale = ContentScale.Crop,
                    onSuccess = { loaded = true },
                    onError = { loaded = false },
                    retentionKey = "avatar/${image.identity}",
                    eager = true,
                )
        }
    }
}

/**
 * A person's name colour: the SDK's choice among their roles (desktop's rule), else the text
 * colour.
 */
@Composable
internal fun userNameColor(id: String): Color =
    LocalAccountScope.current?.member(id)?.nameColour?.let {
        Color(it.red.toInt(), it.green.toInt(), it.blue.toInt())
    } ?: MaterialTheme.colorScheme.onSurface

/** Opens a bridged or app author's card, from the message they wrote. */
internal val LocalOpenExternalProfile = compositionLocalOf<(MessageItem) -> Unit> { {} }

@Composable
internal fun AppBadge() {
    Surface(
        shape = RoundedCornerShape(5.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHighest,
    ) {
        Text(
            "APP",
            Modifier.padding(horizontal = 5.dp, vertical = 2.dp),
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.Bold,
        )
    }
}
