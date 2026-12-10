@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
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

/** Shared content: changing sheet height never replaces this grid or its scroll position. */
@Composable
internal fun SdkEmojiPickerBody(
    owner: SdkSessionOwner,
    catalogState: SdkEmojiCatalogState,
    library: FfiExpressionLibrary?,
    query: String,
    onQueryChange: (String) -> Unit,
    onPick: (FfiEmojiSuggestion) -> Unit,
    onDetail: (String) -> Unit,
    showFavorites: Boolean,
    compact: Boolean,
    searchFocusRequested: Boolean = false,
    onExpand: () -> Unit = {},
    onClose: () -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val catalog = catalogState.value
    val catalogView = remember(catalog) { catalog?.snapshot() }
    val standard = remember { unicodeEmojis() }
    val candidates =
        remember(catalog, query) {
            if (query.isBlank()) emptyList()
            else {
                val limit = ((catalogView?.emojis?.size ?: 0) + standard.size).toUInt()
                catalog?.search(query.trim(), limit) ?: searchUnicodeEmoji(query.trim(), limit)
            }
        }
    val custom =
        remember(catalogView, query, candidates) {
            if (query.isBlank()) catalogView?.emojis.orEmpty()
            else candidates.filterIsInstance<FfiEmojiSuggestion.Custom>().map { it.emoji }
        }
    val unicode =
        remember(standard, query, candidates) {
            if (query.isBlank()) standard
            else candidates.filterIsInstance<FfiEmojiSuggestion.Unicode>().map { it.emoji }
        }
    val frequentlyUsed =
        remember(catalog, library?.emojiUsage) {
            catalog?.quickReactions(library?.emojiUsage.orEmpty(), 24u).orEmpty().mapNotNull {
                it.suggestion(catalogView)
            }
        }
    val favorites =
        remember(catalogView, library?.favorites) {
            library?.favorites.orEmpty().mapNotNull { item ->
                val id = (item.id as? FfiExpressionId.Sticker)?.id ?: return@mapNotNull null
                catalogView?.emojis?.firstOrNull { it.id == id }?.let(FfiEmojiSuggestion::Custom)
            }
        }

    val gridState = rememberLazyGridState()
    val searchFocus = remember { FocusRequester() }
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
                    IconButton(onClick = onClose) {
                        Icon(Icons.Outlined.Close, ui(R.string.close))
                    }
                },
            )
        else
            Row(
                Modifier.fillMaxWidth().heightIn(min = 48.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (searchFocusRequested)
                    BasicTextField(
                        value = query,
                        onValueChange = onQueryChange,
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
                                        style = MaterialTheme.typography.bodyLarge,
                                    )
                                inner()
                            }
                        },
                    )
                else
                    Text(
                        ui(R.string.emoji),
                        modifier = Modifier.weight(1f),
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
                        modifier = Modifier.padding(horizontal = 14.dp).size(20.dp),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                IconButton(onClick = onClose) {
                    Icon(Icons.Outlined.Close, ui(R.string.close))
                }
            }
        LazyVerticalGrid(
            GridCells.Adaptive(56.dp),
            state = gridState,
            modifier = Modifier.weight(1f).padding(top = 12.dp),
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            // Same first row in both compact and expanded picker states.
            if (query.isBlank() && frequentlyUsed.isNotEmpty())
                item(span = { GridItemSpan(maxLineSpan) }, key = "frequent-row") {
                    BoxWithConstraints(Modifier.fillMaxWidth().padding(bottom = 8.dp)) {
                        val slots = (maxWidth / 52.dp).toInt().coerceAtLeast(1)
                        Row(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceEvenly,
                        ) {
                            frequentlyUsed.take(slots).forEach { choice ->
                                Box(
                                    Modifier.weight(1f)
                                        .height(52.dp)
                                        .clip(RoundedCornerShape(12.dp))
                                        .combinedClickable(
                                            onClick = { onPick(choice) },
                                            onLongClick =
                                                if (choice is FfiEmojiSuggestion.Custom)
                                                    ({ onDetail(choice.emoji.id) })
                                                else null,
                                        ),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    SdkEmojiGlyph(owner, choice, 36)
                                }
                            }
                        }
                    }
                }
            if (showFavorites && query.isBlank() && favorites.isNotEmpty())
                item(span = { GridItemSpan(maxLineSpan) }, key = "favorite-row") {
                    Column(Modifier.fillMaxWidth().padding(bottom = 8.dp)) {
                        Text(
                            ui(R.string.favorites),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.labelSmall,
                        )
                        BoxWithConstraints(Modifier.fillMaxWidth()) {
                            val slots = (maxWidth / 52.dp).toInt().coerceAtLeast(1)
                            Row(Modifier.fillMaxWidth()) {
                                favorites.take(slots).forEach { choice ->
                                    Box(
                                        Modifier.weight(1f)
                                            .height(52.dp)
                                            .clip(RoundedCornerShape(12.dp))
                                            .combinedClickable(
                                                onClick = { onPick(choice) },
                                                onLongClick = { onDetail(choice.emoji.id) },
                                            ),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        SdkEmojiGlyph(owner, choice, 36)
                                    }
                                }
                            }
                        }
                    }
                }
            if (custom.isEmpty())
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Text(
                        if (catalogState.failed || catalogState.closed)
                            ui(R.string.sdk_expression_unavailable)
                        else if (catalogView == null) ui(R.string.loading)
                        else if (catalogView.emojis.isEmpty())
                            ui(R.string.this_server_hasn_t_added_emoji_yet)
                        else ui(R.string.no_matching_server_emoji),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(bottom = 12.dp),
                    )
                }
            items(custom, key = { "c/${it.id}" }) { e ->
                val choice = FfiEmojiSuggestion.Custom(e)
                Box(
                    Modifier.fillMaxWidth()
                        .height(56.dp)
                        .clip(RoundedCornerShape(16.dp))
                        .combinedClickable(
                            onClickLabel = ui(R.string.insert_sticker, e.name),
                            onLongClickLabel = ui(R.string.sticker_name_accessibility, e.name),
                            onClick = { onPick(choice) },
                            onLongClick = { onDetail(e.id) },
                        )
                        .semantics {
                            contentDescription = ui(R.string.sticker_name_accessibility, e.name)
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    SdkEmojiGlyph(owner, choice, 48)
                }
            }
            item(span = { GridItemSpan(maxLineSpan) }) {
                Text(
                    ui(R.string.emoji),
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(vertical = 12.dp),
                )
            }
            items(unicode, key = { "u/${it.glyph}" }) { emoji ->
                val glyph = emoji.glyph
                Box(
                    Modifier.size(52.dp)
                        .clip(RoundedCornerShape(16.dp))
                        .clickable { onPick(FfiEmojiSuggestion.Unicode(emoji)) }
                        .semantics { contentDescription = ui(R.string.emoji_value, glyph) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(glyph, fontSize = 28.sp)
                }
            }
            if (standard.isEmpty())
                item(span = { GridItemSpan(maxLineSpan) }) {
                    CircularProgressIndicator(Modifier.padding(vertical = 16.dp))
                }
            else if (custom.isEmpty() && unicode.isEmpty())
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Text(
                        ui(R.string.no_emoji_found_try_another_name),
                        modifier = Modifier.padding(vertical = 24.dp),
                    )
                }
        }
    }
}
