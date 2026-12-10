package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.collectWhileActive
import com.papo.sdk.generated.*
import com.papo.sdk.sdkObservation

@Composable
internal fun rememberComposerCatalog(
    session: FfiSession,
    onFailure: () -> Unit = {},
): State<FfiEmojiCatalog?> {
    val catalog = remember(session) { mutableStateOf<FfiEmojiCatalog?>(null) }
    val failed by rememberUpdatedState(onFailure)
    val lifecycle = LocalLifecycleOwner.current
    DisposableEffect(session, lifecycle) {
        val job =
            sdkObservation(
                    open = { session.observeEmojiCatalog() },
                    next = { it.next() },
                    cancel = { it.cancel() },
                )
                .collectWhileActive(
                    lifecycle,
                    onFailure = { failed() },
                ) { update ->
                    when (update) {
                        is FfiEmojiCatalogUpdate.Ready -> {
                            val old = catalog.value
                            catalog.value = update.catalog
                            old?.close()
                        }
                        FfiEmojiCatalogUpdate.Closed -> {
                            catalog.value?.close()
                            catalog.value = null
                            failed()
                        }
                        FfiEmojiCatalogUpdate.Fault -> failed()
                    }
                }
        onDispose {
            job.cancel()
            catalog.value?.close()
            catalog.value = null
        }
    }
    return catalog
}

/** Query boundaries, candidate membership and emoji ranking all come from the original session. */
@Composable
internal fun SdkComposerSuggestions(
    session: FfiSession,
    channelId: String,
    draft: ComposerDraft,
    analysis: FfiComposerAnalysis,
    catalog: FfiEmojiCatalog?,
    resourceVersion: ULong = 0uL,
    onMention: (FfiComposerQuery, FfiMentionSuggestion) -> Unit,
    onEmoji: (FfiComposerQuery, FfiEmojiSuggestion) -> Unit,
) {
    if (!draft.value.selection.collapsed || draft.value.composition != null) return
    val mentionQuery = analysis.mention
    val emojiQuery = analysis.emoji
    val people =
        remember(session, channelId, mentionQuery, resourceVersion) {
            if (mentionQuery == null) emptyList()
            else
                runCatching { session.mentionSuggestions(channelId, mentionQuery.text) }
                    .getOrDefault(emptyList())
        }
    val emojis =
        remember(catalog, emojiQuery) {
            if (emojiQuery == null) emptyList()
            else catalog?.search(emojiQuery.text, 12u) ?: searchUnicodeEmoji(emojiQuery.text, 12u)
        }
    if (people.isEmpty() && emojis.isEmpty()) return
    GlassPill(Modifier.fillMaxWidth().padding(bottom = 8.dp), radius = 24) {
        key(session, channelId, mentionQuery, emojiQuery) {
            LazyColumn(
                Modifier.heightIn(max = 216.dp).testTag("composer-suggestions"),
                contentPadding = PaddingValues(6.dp),
            ) {
                items(people) { person ->
                    val target = person.target
                    SuggestionRow(
                        if (target == FfiMentionTarget.Everyone) "@everyone" else person.name,
                        person.username
                            ?: if (target == FfiMentionTarget.Everyone)
                                ui(R.string.composer_everyone_description)
                            else "",
                        {
                            if (target is FfiMentionTarget.User)
                                UserAvatar(target.userId, person.name)
                            else Text("@", style = MaterialTheme.typography.headlineSmall)
                        },
                        ui(R.string.mention_named, person.name),
                    ) {
                        onMention(requireNotNull(mentionQuery), person)
                    }
                }
                items(emojis) { choice ->
                    when (choice) {
                        is FfiEmojiSuggestion.Custom ->
                            SuggestionRow(
                                ":${choice.emoji.name}:",
                                ui(R.string.server_sticker),
                                {
                                    Box(Modifier.size(36.dp)) {
                                        MediaImage(
                                            SdkMediaInput.Source(session, choice.emoji.source),
                                            choice.emoji.name,
                                        )
                                    }
                                },
                                ui(R.string.insert_sticker, choice.emoji.name),
                            ) {
                                onEmoji(requireNotNull(emojiQuery), choice)
                            }
                        is FfiEmojiSuggestion.Unicode ->
                            SuggestionRow(
                                choice.emoji.nameEn,
                                ui(R.string.emoji),
                                {
                                    Text(
                                        choice.emoji.glyph,
                                        style = MaterialTheme.typography.headlineSmall,
                                    )
                                },
                                ui(R.string.composer_insert_unicode, choice.emoji.glyph),
                            ) {
                                onEmoji(requireNotNull(emojiQuery), choice)
                            }
                    }
                }
            }
        }
    }
}

internal fun SdkComposerDraft.pickEmoji(
    choice: FfiEmojiSuggestion,
    query: FfiComposerQuery? = null,
): SdkComposerDraft {
    val token: String
    when (choice) {
        is FfiEmojiSuggestion.Custom -> {
            token = ":${choice.emoji.name}:"
        }
        is FfiEmojiSuggestion.Unicode -> {
            token = choice.emoji.glyph
        }
    }
    return copy(text = text.insertSdk(query, token), emoji = emptyList(), gif = null)
}
