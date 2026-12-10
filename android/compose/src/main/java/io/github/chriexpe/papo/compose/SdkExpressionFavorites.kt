@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

internal fun expressionFailureMessage(failure: Exception): String? =
    when (failure) {
        is FfiOwnedGifException.Cancelled -> null
        is FfiOwnedGifException.FavoriteLimit -> ui(R.string.sdk_owned_gif_favorites_full)
        is FfiOwnedGifException.Capacity -> ui(R.string.sdk_owned_gif_storage_full)
        is FfiOwnedGifException.TooLarge -> ui(R.string.sdk_owned_gif_too_large)
        is FfiOwnedGifException.Unsupported,
        is FfiOwnedGifException.Image -> ui(R.string.sdk_owned_gif_invalid)
        is FfiOwnedGifException.Unavailable,
        is FfiExpressionException.Unavailable -> ui(R.string.sdk_expression_unavailable)
        is FfiExpressionException.RateLimited -> ui(R.string.sdk_expression_rate_limited)
        else -> ui(R.string.sdk_expression_failed)
    }

@Composable
internal fun SdkStickerDetails(session: FfiSession, id: String, onDismiss: () -> Unit) {
    val catalog by rememberComposerCatalog(session)
    val sticker = remember(catalog, id) { catalog?.snapshot()?.emojis?.firstOrNull { it.id == id } }
    val expressions by rememberSdkExpressions(session)
    val favorite = expressions.library?.isFavorite(FfiExpressionId.Sticker(id)) == true
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    var copied by remember(id) { mutableStateOf(false) }
    var saving by remember(id) { mutableStateOf(false) }
    var error by remember(id) { mutableStateOf<String?>(null) }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.fillMaxWidth()
                .navigationBarsPadding()
                .padding(horizontal = 24.dp)
                .padding(bottom = 24.dp)
                .testTag("sticker-details"),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            if (sticker == null) Text(ui(R.string.this_sticker_is_no_longer_available))
            else {
                Box(Modifier.size(112.dp), contentAlignment = Alignment.Center) {
                    SdkEmojiGlyph(session, FfiEmojiSuggestion.Custom(sticker), 96)
                }
                Text(":${sticker.name}:", style = MaterialTheme.typography.titleLarge)
                Text(
                    ui(R.string.favorite_stickers_stay_in_your_quick_reactions),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    FilledTonalButton(
                        onClick = {
                            saving = true
                            scope.launch {
                                error = null
                                try {
                                    session.favoriteSticker(sticker.id, sticker.name, !favorite)
                                } catch (cancelled: CancellationException) {
                                    throw cancelled
                                } catch (failure: Exception) {
                                    error = expressionFailureMessage(failure)
                                } finally {
                                    saving = false
                                }
                            }
                        },
                        enabled = !saving && expressions.library != null,
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(
                            if (favorite) Icons.Outlined.Star else Icons.Outlined.StarBorder,
                            null,
                            Modifier.size(20.dp),
                        )
                        Spacer(Modifier.width(8.dp))
                        Text(if (favorite) ui(R.string.favorited) else ui(R.string.favorite))
                    }
                    OutlinedButton(
                        onClick = {
                            scope.launch {
                                clipboard.setClipEntry(
                                    ClipEntry(
                                        android.content.ClipData.newPlainText(
                                            ui(R.string.copy_name),
                                            sticker.name,
                                        )
                                    )
                                )
                                copied = true
                            }
                        },
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Outlined.ContentCopy, null, Modifier.size(20.dp))
                        Spacer(Modifier.width(8.dp))
                        Text(if (copied) ui(R.string.copied) else ui(R.string.copy_name))
                    }
                }
            }
            if (expressions.failed)
                Text(ui(R.string.sdk_expression_failed), color = MaterialTheme.colorScheme.error)
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        }
    }
}

@Composable
internal fun SdkMessageFavoriteActions(session: FfiSession, message: FfiMessage) {
    val gif = remember(message) { message.favoriteGif() }
    val candidates = remember(message) { message.ownedGifCandidates() }
    val expressions by rememberSdkExpressions(session)
    gif?.let {
        val favorite = expressions.library?.isFavorite(FfiExpressionId.Gif(it.id)) == true
        SdkExpressionAction(
            label =
                if (favorite) ui(R.string.remove_gif_from_favorites) else ui(R.string.favorite_gif),
            favorite = favorite,
            enabled = expressions.library != null,
        ) {
            session.favoriteGif(it, !favorite)
        }
    }
    candidates.forEach { candidate ->
        key(candidate.source) {
            var acquired by remember { mutableStateOf<FfiOwnedGif?>(null) }
            val owned = acquired
            val favorite =
                owned != null &&
                    expressions.library?.isFavorite(FfiExpressionId.OwnedGif(owned.id)) == true
            SdkExpressionAction(
                label =
                    if (favorite) ui(R.string.remove_gif_from_favorites)
                    else ui(R.string.sdk_owned_gif_save, candidate.title),
                favorite = favorite,
            ) {
                if (owned == null)
                    acquired = session.acquireOwnedGif(candidate.source, candidate.title)
                else session.favoriteOwnedGif(owned.id, !favorite)
            }
        }
    }
    if (expressions.failed && (gif != null || candidates.isNotEmpty()))
        Text(
            ui(R.string.sdk_expression_failed),
            Modifier.padding(horizontal = 24.dp),
            color = MaterialTheme.colorScheme.error,
        )
}

/** Favorite state is supplied only by SDK publications; a native button owns its active await. */
@Composable
private fun SdkExpressionAction(
    label: String,
    favorite: Boolean,
    enabled: Boolean = true,
    change: suspend () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    SdkMessageActionItem(
        if (favorite) Icons.Outlined.Star else Icons.Outlined.StarBorder,
        label,
        enabled && !busy,
    ) {
        busy = true
        scope.launch {
            error = null
            try {
                change()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                error = expressionFailureMessage(failure)
            } finally {
                busy = false
            }
        }
    }
    error?.let {
        Text(it, Modifier.padding(horizontal = 24.dp), color = MaterialTheme.colorScheme.error)
    }
}

@Composable
internal fun SdkGifStar(
    favorite: Boolean,
    enabled: Boolean,
    modifier: Modifier = Modifier,
    change: suspend () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    IconButton(
        onClick = {
            busy = true
            scope.launch {
                error = null
                try {
                    change()
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (failure: Exception) {
                    error = expressionFailureMessage(failure)
                } finally {
                    busy = false
                }
            }
        },
        enabled = enabled && !busy,
        modifier =
            modifier.padding(4.dp).size(48.dp).semantics {
                stateDescription =
                    if (favorite) ui(R.string.favorite) else ui(R.string.not_favorite)
            },
    ) {
        Icon(
            if (favorite) Icons.Outlined.Star else Icons.Outlined.StarBorder,
            if (favorite) ui(R.string.remove_gif_from_favorites) else ui(R.string.favorite_gif),
            tint =
                if (favorite) MaterialTheme.colorScheme.primary
                else MaterialTheme.colorScheme.onSurface,
        )
    }
    error?.let { text ->
        AlertDialog(
            onDismissRequest = { error = null },
            text = { Text(text) },
            confirmButton = {
                TextButton(onClick = { error = null }) { Text(ui(R.string.close)) }
            },
        )
    }
}
