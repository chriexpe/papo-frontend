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
import com.papo.sdk.generated.FfiEmojiSuggestion

/**
 * Original editor FAB and bottom floating picker; focus and UTF-16 cursor placement stay native.
 */
@Composable
internal fun SdkAdministrationEmojiPicker(
    owner: SdkSessionOwner,
    enabled: Boolean,
    onPick: (String) -> Unit,
    modifier: Modifier,
) {
    var open by remember(owner) { mutableStateOf(false) }
    Box(modifier) {
        if (open && enabled) {
            SdkFloatingEmojiPicker(
                owner,
                onPick = { choice ->
                    onPick(
                        when (choice) {
                            is FfiEmojiSuggestion.Custom -> ":${choice.emoji.name}:"
                            is FfiEmojiSuggestion.Unicode -> choice.emoji.glyph
                        }
                    )
                },
                onClose = { open = false },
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
}

internal fun insertSdkAdministrationText(value: TextFieldValue, token: String): TextFieldValue {
    val start = value.selection.min.coerceIn(0, value.text.length)
    val end = value.selection.max.coerceIn(start, value.text.length)
    return TextFieldValue(
        value.text.replaceRange(start, end, token),
        TextRange(start + token.length),
    )
}
