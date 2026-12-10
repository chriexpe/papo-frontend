package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation

/** The last complete shared image remains visible if its next publication fails. */
internal data class SdkExpressionView(
    val library: FfiExpressionLibrary? = null,
    val failed: Boolean = false,
)

@Composable
internal fun rememberSdkExpressions(session: FfiSession): State<SdkExpressionView> {
    val view = remember(session) { mutableStateOf(SdkExpressionView()) }
    val lifecycle = LocalLifecycleOwner.current
    DisposableEffect(session, lifecycle) {
        val job =
            sdkObservation(
                    open = { session.observeExpressions() },
                    initial = { it.snapshot() },
                    next = { it.next() },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(
                    lifecycle,
                    onFailure = { view.value = view.value.copy(failed = true) },
                ) {
                    view.value =
                        when (it) {
                            is FfiExpressionUpdate.Reset -> SdkExpressionView(it.value)
                            is FfiExpressionUpdate.Fault -> view.value.copy(failed = true)
                            FfiExpressionUpdate.Closed -> SdkExpressionView(failed = true)
                        }
                }
        onDispose { job.cancel() }
    }
    return view
}

internal fun FfiExpressionLibrary.isFavorite(id: FfiExpressionId): Boolean = favorites.any {
    it.id == id
}

internal fun FfiExpressionId.nativeKey(): String =
    when (this) {
        is FfiExpressionId.Gif -> "gif/$id"
        is FfiExpressionId.OwnedGif -> "owned/$id"
        is FfiExpressionId.Sticker -> "sticker/$id"
    }

internal fun FfiReactionEmoji.nativeKey(): String =
    when (this) {
        is FfiReactionEmoji.Custom -> "custom/$emojiId"
        is FfiReactionEmoji.Unicode -> "unicode/$glyph"
    }

internal fun FfiEmojiSuggestion.reactionEmoji(): FfiReactionEmoji =
    when (this) {
        is FfiEmojiSuggestion.Custom -> FfiReactionEmoji.Custom(emoji.id)
        is FfiEmojiSuggestion.Unicode -> FfiReactionEmoji.Unicode(emoji.glyph)
    }

/** Resolve shared ranked identities for drawing; never invent a custom source or revision. */
internal fun FfiReactionEmoji.pickerChoice(entries: List<FfiCustomEmoji>): FfiEmojiSuggestion? =
    when (this) {
        is FfiReactionEmoji.Custom ->
            entries.firstOrNull { it.id == emojiId }?.let { FfiEmojiSuggestion.Custom(it) }
        is FfiReactionEmoji.Unicode -> unicodeEmoji(glyph)?.let { FfiEmojiSuggestion.Unicode(it) }
    }
