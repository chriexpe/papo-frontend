@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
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
import io.github.chriexpe.papo.core.MediaResource
import kotlinx.coroutines.CancellationException

internal data class ProfileContext(val server: ServerState, val model: PapoViewModel)

internal val LocalProfileContext = compositionLocalOf<ProfileContext?> { null }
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

@Composable
internal fun ProfileBanner(
    server: ServerState,
    model: PapoViewModel,
    id: String,
    revision: String,
    modifier: Modifier,
) {
    val context = LocalContext.current
    val image by
        produceState<ByteArray?>(null, server.url, server.me, id, revision) {
            value = null
            if (revision.isNotBlank())
                try {
                    MediaCache.get(context)
                        .images(model.mediaRequest(server.url, MediaResource.ProfileBanner(id)))
                        .collect { bytes -> value = bytes }
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {}
        }
    Box(modifier.background(MaterialTheme.colorScheme.primary.copy(alpha = .16f))) {
        image?.let {
            ManagedAsyncImage(
                it,
                ui(R.string.profile_banner),
                MediaImages.loader(context),
                Modifier.fillMaxSize(),
                ContentScale.Crop,
            )
        }
    }
}

internal fun roleColor(raw: String, fallback: Color): Color = runCatching {
    Color(android.graphics.Color.parseColor(raw))
}
    .getOrDefault(fallback)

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

/**
 * External identities have no Papo user id. Only the documented webhook avatar route may be
 * resolved relative to the connected server. No auth cookies are sent to the external image/profile
 * URL.
 */
internal fun externalAvatarUrl(server: String, raw: String): String? {
    if (
        raw.startsWith("/webhooks/") &&
            Regex(
                    "^/webhooks/[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}/avatar$"
                )
                .matches(raw)
    ) {
        return runCatching { java.net.URI(server).resolve(raw).toString() }
            .getOrNull()
            ?.let(::externalProfileUrl)
    }
    return externalProfileUrl(raw)
}

internal fun externalProfileUrl(raw: String): String? = runCatching {
    val uri = java.net.URI(raw)
    raw.takeIf {
        uri.scheme in listOf("http", "https") && !uri.host.isNullOrBlank() && uri.userInfo == null
    }
}
    .getOrNull()

internal fun externalAvatarMedia(
    server: ServerState,
    author: io.github.chriexpe.papo.core.ExternalAuthorView,
    url: String,
) =
    if (server.isDemo) publicGifSource(url)
    else
        publicMediaSource(url)
            .copy(
                cacheKey = "${server.url}/${server.me}/external/${author.source}/${author.id}/$url"
            )

@Composable
internal fun ExternalAvatar(
    server: ServerState,
    author: io.github.chriexpe.papo.core.ExternalAuthorView,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val url =
        remember(server.url, author.avatarUrl) {
            if (server.isDemo && author.avatarUrl.startsWith("file:///android_asset/demo/"))
                author.avatarUrl
            else externalAvatarUrl(server.url, author.avatarUrl)
        }
    val bytes by
        produceState<ByteArray?>(null, server.url, server.me, author.source, author.id, url) {
            value = null
            if (url != null)
                try {
                    val raw = externalAvatarMedia(server, author, url)
                    val source = MediaCache.get(context).scoped(raw, server.url)
                    MediaCache.get(context).images(source).collect { value = it }
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {}
        }
    val image = bytes
    var loaded by remember(url) { mutableStateOf(false) }
    Box(
        modifier
            .size(40.dp)
            .clip(CircleShape)
            .testTag("external-avatar-${author.source}-${author.id}")
            .semantics {
                contentDescription = ui(R.string.member_avatar, author.name)
                stateDescription = if (loaded) ui(R.string.avatar_loaded) else uiLabel("Initials")
            }
    ) {
        if (!loaded) Avatar(author.name, Modifier.fillMaxSize())
        image?.let {
            ManagedAsyncImage(
                it,
                null,
                MediaImages.loader(context),
                Modifier.fillMaxSize(),
                ContentScale.Crop,
                onSuccess = { loaded = true },
                onError = { loaded = false },
                retentionKey =
                    "external/${author.source}/${author.id}/$url/${bytes?.contentHashCode()}",
                eager = true,
            )
        }
    }
}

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
