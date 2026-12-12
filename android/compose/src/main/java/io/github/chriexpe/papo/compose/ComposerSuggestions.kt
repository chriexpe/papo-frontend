package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.papo.sdk.generated.FfiCustomEmoji
import com.papo.sdk.generated.FfiEmojiSuggestion
import com.papo.sdk.generated.FfiMentionTarget
import com.papo.sdk.generated.FfiUnicodeEmoji

internal sealed interface ComposerSuggestion {
    val key: String

    data object Everyone : ComposerSuggestion {
        override val key = "everyone"
    }

    data class User(val userId: String, val name: String, val username: String?) :
        ComposerSuggestion {
        override val key = "person/$userId"
    }

    data class Sticker(val emoji: FfiCustomEmoji) : ComposerSuggestion {
        override val key = "sticker/${emoji.id}"
    }

    data class Unicode(val emoji: FfiUnicodeEmoji) : ComposerSuggestion {
        override val key = "unicode/${emoji.glyph}"
    }
}

/** At most this many emoji completions; the list scrolls inside a 216 dp popup. */
private const val EMOJI_SUGGESTIONS: UInt = 40u

/**
 * Completions for the open @ or : token. People and the "everyone" token, with its eligibility,
 * come from the SDK; emoji from the account's catalog search, server stickers first.
 */
internal fun AccountScope.composerSuggestions(
    trigger: ComposerTrigger,
    channelId: String,
): List<ComposerSuggestion> =
    if (trigger.people)
        runCatching { session.mentionSuggestions(channelId, trigger.query) }
            .getOrDefault(emptyList())
            .map { suggestion ->
                when (val target = suggestion.target) {
                    is FfiMentionTarget.User ->
                        ComposerSuggestion.User(target.userId, suggestion.name, suggestion.username)
                    FfiMentionTarget.Everyone -> ComposerSuggestion.Everyone
                }
            }
    else
        emojiSearch(trigger.query, EMOJI_SUGGESTIONS).map { suggestion ->
            when (suggestion) {
                is FfiEmojiSuggestion.Custom -> ComposerSuggestion.Sticker(suggestion.emoji)
                is FfiEmojiSuggestion.Unicode -> ComposerSuggestion.Unicode(suggestion.emoji)
            }
        }

internal fun ComposerDraft.pickSuggestion(
    suggestion: ComposerSuggestion,
    trigger: ComposerTrigger,
): ComposerDraft =
    when (suggestion) {
        ComposerSuggestion.Everyone -> insert("@everyone", trigger)
        is ComposerSuggestion.User ->
            insert("@${suggestion.name}", trigger, suggestion.userId, suggestion.name)
        is ComposerSuggestion.Sticker -> insert(":${suggestion.emoji.name}:", trigger)
        is ComposerSuggestion.Unicode -> insert(suggestion.emoji.glyph, trigger)
    }

@Composable
internal fun ComposerSuggestions(
    draft: ComposerDraft,
    scope: AccountScope,
    channelId: String,
    onPick: (ComposerDraft) -> Unit,
) {
    val trigger = draft.trigger() ?: return
    val suggestions =
        remember(trigger, scope, channelId, scope.emojis, scope.members.version) {
            scope.composerSuggestions(trigger, channelId)
        }
    if (suggestions.isEmpty()) return
    GlassPill(Modifier.fillMaxWidth().padding(bottom = 8.dp), radius = 24) {
        // A new token/query starts at the first match rather than inheriting another list's scroll.
        key(scope, trigger.start, trigger.people, trigger.query) {
            LazyColumn(
                Modifier.heightIn(max = 216.dp).testTag("composer-suggestions"),
                contentPadding = PaddingValues(6.dp),
            ) {
                items(suggestions, key = { it.key }) { suggestion ->
                    ComposerSuggestionRow(suggestion) {
                        onPick(draft.pickSuggestion(suggestion, trigger))
                    }
                }
            }
        }
    }
}

@Composable
private fun ComposerSuggestionRow(suggestion: ComposerSuggestion, onClick: () -> Unit) {
    when (suggestion) {
        ComposerSuggestion.Everyone ->
            SuggestionRow(
                "@everyone",
                ui(R.string.composer_everyone_description),
                { Text("@", style = MaterialTheme.typography.headlineSmall) },
                ui(R.string.mention_everyone),
                onClick,
            )
        is ComposerSuggestion.User ->
            SuggestionRow(
                suggestion.name,
                suggestion.username.orEmpty(),
                { UserAvatar(suggestion.userId, suggestion.name) },
                ui(R.string.mention_named, suggestion.name),
                onClick,
            )
        is ComposerSuggestion.Sticker -> {
            val emoji = suggestion.emoji
            SuggestionRow(
                ":${emoji.name}:",
                ui(R.string.server_sticker),
                { CustomEmojiGlyph(emoji.id, ":${emoji.name}:", 36) },
                ui(R.string.insert_sticker, emoji.name),
                onClick,
            )
        }
        is ComposerSuggestion.Unicode -> {
            val emoji = suggestion.emoji
            SuggestionRow(
                if (AppLanguage.locale.language == "pt") emoji.namePt else emoji.nameEn,
                ui(R.string.emoji),
                { Text(emoji.glyph, fontSize = 36.sp, maxLines = 1) },
                ui(R.string.composer_insert_unicode, emoji.glyph),
                onClick,
            )
        }
    }
}

@Composable
private fun SuggestionRow(
    title: String,
    subtitle: String,
    leading: @Composable () -> Unit,
    label: String,
    onClick: () -> Unit,
) {
    ListItem(
        headlineContent = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        supportingContent = { Text(subtitle, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        leadingContent = leading,
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.clickable(onClickLabel = label, onClick = onClick),
    )
}
