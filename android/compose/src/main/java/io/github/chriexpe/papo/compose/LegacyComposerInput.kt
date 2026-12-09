package io.github.chriexpe.papo.compose

import android.graphics.ImageDecoder
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import io.github.chriexpe.papo.core.EmojiView
import java.nio.ByteBuffer
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

// Retired with the last ServerState caller; the active SDK path uses NativeComposerInput directly.
internal fun composerStickers(
    text: String,
    emojis: List<EmojiView>,
    markdown: List<ComposerMarkdownSpan> = emptyList(),
): List<ComposerSticker> {
    return composerStickers(text, emojis.associate { it.name to it.id }, markdown)
}

/**
 * Keep Compose's native IME, selection and cursor. The visual transformation reserves a measured
 * glyph slot, and animated drawables paint in those exact text-layout bounds, so wrapping and
 * scrolling share the editor's layout.
 */
@Composable
internal fun ComposerInput(
    draft: ComposerDraft,
    server: ServerState,
    model: PapoViewModel,
    placeholder: String,
    onChange: (ComposerDraft) -> Unit,
    modifier: Modifier = Modifier,
    onFocusChange: (Boolean) -> Unit = {},
    animationsAllowed: Boolean = true,
    inputTag: String = "composer-input",
    enabled: Boolean = true,
    channelId: String = server.selected,
    onSubmit: (() -> Unit)? = null,
    markdown: List<ComposerMarkdownSpan>? = null,
) {
    val preview = markdown ?: rememberComposerMarkdown(draft)
    val stickers =
        remember(draft.text, server.emojis, preview) {
            composerStickers(draft.text, server.emojis, preview)
        }
    NativeComposerInput(
        draft = draft,
        owner = "${server.url}/${server.me}/${server.emojis.joinToString {it.revision}}",
        placeholder = placeholder,
        onChange = onChange,
        stickers = stickers,
        markdown = preview,
        highlightEveryone = server.canSuggestEveryone(channelId),
        loadDrawable = { id, pixels ->
            val bytes = model.emojiImage(server, id)
            withContext(Dispatchers.IO) {
                ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) {
                    decoder,
                    info,
                    _ ->
                    decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                    val scale =
                        pixels.toFloat() / maxOf(info.size.width, info.size.height).coerceAtLeast(1)
                    decoder.setTargetSize(
                        (info.size.width * scale).roundToInt().coerceAtLeast(1),
                        (info.size.height * scale).roundToInt().coerceAtLeast(1),
                    )
                }
            }
        },
        modifier = modifier,
        onFocusChange = onFocusChange,
        animationsAllowed = animationsAllowed,
        inputTag = inputTag,
        enabled = enabled,
        onSubmit = onSubmit,
    )
}
