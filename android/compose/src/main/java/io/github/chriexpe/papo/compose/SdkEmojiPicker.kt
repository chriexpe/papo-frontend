@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.ExperimentalFoundationApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.papo.sdk.generated.*

@Composable
internal fun FloatingEmojiPicker(
    session: FfiSession,
    query: String,
    onQueryChange: (String) -> Unit,
    searchFocusRequested: Boolean,
    onSearchFocus: () -> Unit,
    onClose: () -> Unit,
    onPick: (FfiEmojiSuggestion) -> Unit,
    onDetail: (String) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    FloatingExpressionFrame(searchFocusRequested, onSearchFocus, modifier) { body, expand ->
        SdkEmojiPickerBody(
            session,
            query,
            onQueryChange,
            onPick,
            onDetail,
            compact = true,
            showFavorites = true,
            searchFocusRequested = searchFocusRequested,
            onExpand = expand,
            onClose = onClose,
            modifier = body,
        )
    }
}

@Composable
internal fun SdkEmojiPicker(
    session: FfiSession,
    onDismiss: () -> Unit,
    onPick: (FfiEmojiSuggestion) -> Unit,
) {
    var query by rememberSaveable { mutableStateOf("") }
    var detail by rememberSaveable { mutableStateOf<String?>(null) }
    ModalBottomSheet(onDismissRequest = { if (detail == null) onDismiss() }) {
        SdkEmojiPickerBody(
            session,
            query,
            { query = it },
            onPick,
            { detail = it },
            compact = false,
            showFavorites = false,
            onClose = onDismiss,
            modifier = Modifier.fillMaxWidth().fillMaxHeight(.74f),
        )
    }
    detail?.let { SdkStickerDetails(session, it) { detail = null } }
}

/** Query normalization and ranking come from the shared catalog, including pasted glyphs. */
@Composable
internal fun SdkEmojiPickerBody(
    session: FfiSession,
    query: String,
    onQueryChange: (String) -> Unit,
    onPick: (FfiEmojiSuggestion) -> Unit,
    onDetail: (String) -> Unit,
    compact: Boolean,
    showFavorites: Boolean,
    searchFocusRequested: Boolean = false,
    onExpand: () -> Unit = {},
    onClose: () -> Unit = {},
    modifier: Modifier = Modifier,
) {
    var catalogFailed by remember(session) { mutableStateOf(false) }
    val catalog by rememberComposerCatalog(session) { catalogFailed = true }
    LaunchedEffect(catalog) { if (catalog != null) catalogFailed = false }
    val expressions by rememberSdkExpressions(session)
    val entries = remember(catalog) { catalog?.snapshot()?.emojis.orEmpty() }
    val standard = remember { unicodeEmojis() }
    val choices =
        remember(catalog, query) {
            if (query.isBlank()) emptyList()
            else catalog?.search(query, 200u) ?: searchUnicodeEmoji(query, 200u)
        }
    val frequent =
        remember(catalog, expressions.library) {
            catalog
                ?.quickReactions(expressions.library?.emojiUsage.orEmpty(), 12u)
                ?.mapNotNull { it.pickerChoice(entries) }
                .orEmpty()
        }
    val favorites =
        remember(expressions.library, entries) {
            expressions.library
                ?.favorites
                ?.mapNotNull { item ->
                    (item.id as? FfiExpressionId.Sticker)?.let { id ->
                        entries
                            .firstOrNull { it.id == id.id }
                            ?.let { FfiEmojiSuggestion.Custom(it) }
                    }
                }
                .orEmpty()
        }
    val searchFocus = remember { FocusRequester() }
    val grid = rememberLazyGridState()
    LaunchedEffect(searchFocusRequested) {
        if (searchFocusRequested && compact) {
            withFrameNanos {}
            searchFocus.requestFocus()
        }
    }
    Column(modifier.padding(horizontal = 16.dp).testTag("emoji-picker")) {
        if (!compact)
            OutlinedTextField(
                query,
                onQueryChange,
                label = { Text(ui(R.string.find_an_emoji_or_sticker)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth().focusRequester(searchFocus),
                leadingIcon = { Icon(Icons.Outlined.Search, null) },
                trailingIcon = {
                    IconButton(onClick = onClose) { Icon(Icons.Outlined.Close, ui(R.string.close)) }
                },
            )
        else
            Row(
                Modifier.fillMaxWidth().heightIn(min = 48.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (searchFocusRequested)
                    BasicTextField(
                        query,
                        onQueryChange,
                        singleLine = true,
                        modifier = Modifier.weight(1f).focusRequester(searchFocus),
                        textStyle =
                            MaterialTheme.typography.bodyLarge.copy(
                                color = MaterialTheme.colorScheme.onSurface
                            ),
                        decorationBox = { inner ->
                            Box {
                                if (query.isEmpty())
                                    Text(
                                        ui(R.string.find_an_emoji_or_sticker),
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                inner()
                            }
                        },
                    )
                else
                    Text(
                        ui(R.string.emoji),
                        Modifier.weight(1f),
                        style = MaterialTheme.typography.titleSmall,
                    )
                if (!searchFocusRequested)
                    IconButton(onClick = onExpand) {
                        Icon(Icons.Outlined.Search, ui(R.string.find_an_emoji_or_sticker))
                    }
                else
                    Icon(
                        Icons.Outlined.Search,
                        null,
                        Modifier.padding(horizontal = 14.dp).size(20.dp),
                    )
                IconButton(onClick = onClose) { Icon(Icons.Outlined.Close, ui(R.string.close)) }
            }
        if (expressions.failed || catalogFailed)
            Text(
                ui(R.string.sdk_expression_failed),
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
        LazyVerticalGrid(
            GridCells.Adaptive(56.dp),
            state = grid,
            modifier = Modifier.weight(1f).padding(top = 12.dp),
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            if (query.isBlank()) {
                if (frequent.isNotEmpty())
                    item(key = "frequent", span = { GridItemSpan(maxLineSpan) }) {
                        SdkEmojiQuickRow(session, frequent, onPick, onDetail)
                    }
                if (showFavorites && favorites.isNotEmpty())
                    item(key = "favorites", span = { GridItemSpan(maxLineSpan) }) {
                        Column {
                            Text(
                                ui(R.string.favorites),
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            SdkEmojiQuickRow(session, favorites, onPick, onDetail)
                        }
                    }
                if (entries.isEmpty())
                    item(span = { GridItemSpan(maxLineSpan) }) {
                        Text(
                            ui(R.string.this_server_hasn_t_added_emoji_yet),
                            Modifier.padding(bottom = 12.dp),
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                items(entries, key = { "c/${it.id}" }) {
                    SdkEmojiCell(session, FfiEmojiSuggestion.Custom(it), onPick, onDetail)
                }
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Text(
                        ui(R.string.emoji),
                        Modifier.padding(vertical = 12.dp),
                        style = MaterialTheme.typography.titleSmall,
                    )
                }
                items(standard, key = { "u/${it.glyph}" }) {
                    SdkEmojiCell(session, FfiEmojiSuggestion.Unicode(it), onPick, onDetail)
                }
            } else {
                items(choices, key = { it.reactionEmoji().nativeKey() }) {
                    SdkEmojiCell(session, it, onPick, onDetail)
                }
                if (choices.isEmpty())
                    item(span = { GridItemSpan(maxLineSpan) }) {
                        Text(
                            ui(R.string.no_emoji_found_try_another_name),
                            Modifier.padding(vertical = 24.dp),
                        )
                    }
            }
        }
    }
}

@Composable
private fun SdkEmojiQuickRow(
    session: FfiSession,
    choices: List<FfiEmojiSuggestion>,
    onPick: (FfiEmojiSuggestion) -> Unit,
    onDetail: (String) -> Unit,
) {
    BoxWithConstraints(Modifier.fillMaxWidth().padding(bottom = 8.dp)) {
        val slots = (maxWidth / 52.dp).toInt().coerceAtLeast(1)
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
            choices.take(slots).forEach {
                SdkEmojiCell(session, it, onPick, onDetail, Modifier.weight(1f), size = 36)
            }
        }
    }
}

@Composable
private fun SdkEmojiCell(
    session: FfiSession,
    choice: FfiEmojiSuggestion,
    onPick: (FfiEmojiSuggestion) -> Unit,
    onDetail: (String) -> Unit,
    modifier: Modifier = Modifier,
    size: Int = 48,
) {
    val name =
        when (choice) {
            is FfiEmojiSuggestion.Custom ->
                ui(R.string.sticker_name_accessibility, choice.emoji.name)
            is FfiEmojiSuggestion.Unicode -> ui(R.string.emoji_value, choice.emoji.glyph)
        }
    Box(
        modifier
            .fillMaxWidth()
            .height(56.dp)
            .clip(RoundedCornerShape(16.dp))
            .combinedClickable(
                onClick = { onPick(choice) },
                onClickLabel = name,
                onLongClick =
                    (choice as? FfiEmojiSuggestion.Custom)?.let { { onDetail(it.emoji.id) } },
            )
            .semantics { contentDescription = name },
        contentAlignment = Alignment.Center,
    ) {
        SdkEmojiGlyph(session, choice, size)
    }
}

@Composable
internal fun SdkEmojiGlyph(session: FfiSession, choice: FfiEmojiSuggestion, size: Int = 28) {
    when (choice) {
        is FfiEmojiSuggestion.Unicode -> Text(choice.emoji.glyph, fontSize = size.sp, maxLines = 1)
        is FfiEmojiSuggestion.Custom ->
            Box(Modifier.size(size.dp), contentAlignment = Alignment.Center) {
                MediaImage(
                    SdkMediaInput.Source(session, choice.emoji.source),
                    ":${choice.emoji.name}:",
                )
            }
    }
}
