package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.SentimentSatisfiedAlt
import androidx.compose.material3.Icon
import androidx.compose.material3.SmallFloatingActionButton
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp

/** Insert at the editor's saved cursor, replacing any selected text. */
internal fun insertAdministrationEmoji(value: TextFieldValue, choice: EmojiChoice): TextFieldValue {
    val start = value.selection.min.coerceIn(0, value.text.length)
    val end = value.selection.max.coerceIn(start, value.text.length)
    val token = choice.token
    return TextFieldValue(
        value.text.replaceRange(start, end, token),
        TextRange(start + token.length),
    )
}

/**
 * The editor's emoji button and floating picker for [scope]'s server: a pick is inserted where the
 * active field's cursor is. The editor root already applies IME insets, so the picker sits directly
 * above the keyboard; neither opening it nor picking clears the active field's focus.
 */
@Composable
internal fun AdministrationEmojiPicker(
    scope: AccountScope,
    enabled: Boolean,
    onPick: (EmojiChoice) -> Unit,
    modifier: Modifier = Modifier,
) {
    var open by remember(scope) { mutableStateOf(false) }
    var query by remember(scope) { mutableStateOf("") }
    var searching by remember(scope) { mutableStateOf(false) }
    var detail by remember(scope) { mutableStateOf<String?>(null) }
    fun close() {
        open = false
        query = ""
        searching = false
    }

    Box(modifier) {
        if (open && enabled) {
            FloatingEmojiPicker(
                scope = scope,
                query = query,
                onQueryChange = { query = it },
                searchFocusRequested = searching,
                onSearchFocus = { searching = true },
                onClose = ::close,
                onPick = { picked ->
                    when (picked) {
                        is com.papo.sdk.generated.FfiReactionEmoji.Custom ->
                            scope.emojis[picked.emojiId]?.let {
                                onPick(EmojiChoice(it.id, true, it.name))
                            }
                        is com.papo.sdk.generated.FfiReactionEmoji.Unicode ->
                            onPick(EmojiChoice(picked.glyph))
                    }
                },
                onDetail = { detail = it },
                modifier =
                    Modifier.align(Alignment.BottomCenter)
                        .fillMaxSize()
                        .padding(bottom = 8.dp)
                        .testTag("admin-floating-emoji-picker"),
            )
        } else if (enabled) {
            SmallFloatingActionButton(
                onClick = { open = true },
                modifier =
                    Modifier.align(Alignment.BottomEnd)
                        .padding(end = 20.dp, bottom = 20.dp)
                        .testTag("admin-emoji-button"),
            ) {
                Icon(Icons.Outlined.SentimentSatisfiedAlt, ui(R.string.emoji_and_stickers))
            }
        }
    }
    detail?.let { id -> StickerDetails(scope, id, onDismiss = { detail = null }) }
}
