@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

@Composable
internal fun StickerDetails(scope: AccountScope, id: String, onDismiss: () -> Unit) {
    val sticker = scope.emojis[id]
    val favorite = id in scope.favoriteStickers
    val clipboard = LocalClipboardManager.current
    val coroutines = rememberCoroutineScope()
    var copied by remember(id) { mutableStateOf(false) }
    var error by remember(id) { mutableStateOf("") }
    var saving by remember(id) { mutableStateOf(false) }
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
            if (sticker == null)
                Text(
                    ui(R.string.this_sticker_is_no_longer_available),
                    style = MaterialTheme.typography.bodyLarge,
                )
            else {
                Box(Modifier.size(112.dp), contentAlignment = Alignment.Center) {
                    CustomEmojiGlyph(id, ":${sticker.name}:", 96)
                }
                Text(":${sticker.name}:", style = MaterialTheme.typography.titleLarge)
                Text(
                    ui(R.string.favorite_stickers_stay_in_your_quick_reactions),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    FilledTonalButton(
                        onClick = {
                            coroutines.launch {
                                saving = true
                                error = ""
                                try {
                                    scope.session.favoriteSticker(id, sticker.name, !favorite)
                                } catch (e: CancellationException) {
                                    throw e
                                } catch (_: Exception) {
                                    error = ui(R.string.couldn_t_update_this_favorite_try_again)
                                } finally {
                                    saving = false
                                }
                            }
                        },
                        enabled = !saving,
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
                            clipboard.setText(AnnotatedString(sticker.name))
                            copied = true
                        },
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Outlined.ContentCopy, null, Modifier.size(20.dp))
                        Spacer(Modifier.width(8.dp))
                        Text(if (copied) ui(R.string.copied) else ui(R.string.copy_name))
                    }
                }
                if (error.isNotBlank())
                    Text(
                        error,
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                    )
            }
        }
    }
}
