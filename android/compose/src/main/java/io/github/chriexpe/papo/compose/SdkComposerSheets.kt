package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewmodel.compose.viewModel

/**
 * Only tentative native dialog fields survive Activity recreation; unsent drafts stay SDK-owned.
 */
private class SdkEmbedSurface(owner: SdkSessionOwner) : ViewModel(owner.childScope()) {
    var fields by mutableStateOf<SdkEmbedEditorFields?>(null)
}

/** Concrete native destinations for the original three composer buttons. */
@Composable
internal fun rememberSdkComposerSheets(
    owner: SdkSessionOwner,
    channelId: String,
): SdkComposerSheets {
    val embeds: SdkEmbedSurface =
        viewModel(owner, "embed-authoring/$channelId") { SdkEmbedSurface(owner) }
    return remember(owner, embeds) {
        SdkComposerSheets(
            emoji = { pick, close, modifier ->
                SdkFloatingEmojiPicker(owner, pick, close, modifier)
            },
            gif = { pick, attach, close -> SdkGifPicker(owner, pick, attach, close) },
            embeds = { original, files, apply, close ->
                val fields =
                    embeds.fields ?: SdkEmbedEditorFields(original).also { embeds.fields = it }
                SdkEmbedDraftEditor(
                    owner,
                    fields,
                    files,
                    onApply = {
                        apply(it)
                        embeds.fields = null
                    },
                    onDismiss = {
                        embeds.fields = null
                        close()
                    },
                )
            },
        )
    }
}
