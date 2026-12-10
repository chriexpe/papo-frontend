@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.papo.sdk.generated.*

/** Maps only exact shared identities to their catalog presentation; no ranking or usage policy. */
internal fun FfiReactionEmoji.suggestion(catalog: FfiEmojiCatalogView?): FfiEmojiSuggestion? =
    when (this) {
        is FfiReactionEmoji.Custom ->
            catalog?.emojis?.firstOrNull { it.id == emojiId }?.let(FfiEmojiSuggestion::Custom)
        is FfiReactionEmoji.Unicode -> unicodeEmoji(glyph)?.let(FfiEmojiSuggestion::Unicode)
    }

internal fun FfiEmojiSuggestion.reaction(): FfiReactionEmoji =
    when (this) {
        is FfiEmojiSuggestion.Custom -> FfiReactionEmoji.Custom(emoji.id)
        is FfiEmojiSuggestion.Unicode -> FfiReactionEmoji.Unicode(emoji.glyph)
    }

@Composable
internal fun SdkEmojiGlyph(owner: SdkSessionOwner, choice: FfiEmojiSuggestion, size: Int = 28) {
    when (choice) {
        is FfiEmojiSuggestion.Unicode -> Text(choice.emoji.glyph, fontSize = size.sp, maxLines = 1)
        is FfiEmojiSuggestion.Custom ->
            Box(Modifier.size(size.dp), contentAlignment = Alignment.Center) {
                MediaImage(
                    SdkMediaInput.Source(owner, choice.emoji.source),
                    ":${choice.emoji.name}:",
                )
            }
    }
}

@Composable
internal fun SdkReactionGlyph(
    owner: SdkSessionOwner,
    emoji: FfiReactionEmoji,
    catalog: FfiEmojiCatalogView?,
    size: Int = 28,
) {
    val choice = remember(emoji, catalog) { emoji.suggestion(catalog) }
    if (choice != null) SdkEmojiGlyph(owner, choice, size)
    else if (emoji is FfiReactionEmoji.Unicode) Text(emoji.glyph, fontSize = size.sp, maxLines = 1)
    else Text(":?:", style = MaterialTheme.typography.labelSmall, maxLines = 1)
}

/** Original non-modal composer picker; source catalog and confirmed usage remain shared. */
@Composable
internal fun SdkFloatingEmojiPicker(
    owner: SdkSessionOwner,
    onPick: (FfiEmojiSuggestion) -> Unit,
    onClose: () -> Unit,
    modifier: Modifier,
) {
    var query by remember { mutableStateOf("") }
    var searching by remember { mutableStateOf(false) }
    var detail by remember { mutableStateOf<String?>(null) }
    val catalog = rememberSdkEmojiCatalog(owner)
    val expressions by (LocalSdkExpressions.current ?: rememberSdkExpressions(owner))
    NativeFloatingEmojiPicker(searching, modifier) { bodyModifier, expand ->
        SdkEmojiPickerBody(
            owner,
            catalog,
            expressions.library,
            query,
            { query = it },
            onPick,
            onDetail = { detail = it },
            showFavorites = true,
            compact = true,
            searchFocusRequested = searching,
            onExpand = {
                expand()
                searching = true
            },
            onClose = onClose,
            modifier = bodyModifier,
        )
    }
    detail?.let { SdkStickerDetails(owner, it) { detail = null } }
}

/** The original full sheet used by More reactions; the composer keeps its floating picker. */
@Composable
internal fun SdkEmojiPicker(
    owner: SdkSessionOwner,
    onDismiss: () -> Unit,
    onPick: (FfiEmojiSuggestion) -> Unit,
) {
    var query by remember { mutableStateOf("") }
    var detail by remember { mutableStateOf<String?>(null) }
    val catalog = rememberSdkEmojiCatalog(owner)
    val expressions by (LocalSdkExpressions.current ?: rememberSdkExpressions(owner))
    ModalBottomSheet(onDismissRequest = { if (detail == null) onDismiss() }) {
        SdkEmojiPickerBody(
            owner,
            catalog,
            expressions.library,
            query,
            { query = it },
            onPick,
            onDetail = { detail = it },
            showFavorites = false,
            compact = false,
            onClose = onDismiss,
            modifier = Modifier.fillMaxWidth().fillMaxHeight(.74f),
        )
    }
    detail?.let { SdkStickerDetails(owner, it) { detail = null } }
}
