@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.ExperimentalFoundationApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.papo.sdk.generated.FfiEmojiSuggestion
import com.papo.sdk.generated.FfiGif
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.generated.FfiReactionEmoji
import com.papo.sdk.generated.searchUnicodeEmoji
import com.papo.sdk.generated.unicodeEmojis
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Coil's shared decoded-image memory cache and MediaCache's on-disk encoded cache already have
 * independent LRU budgets. Use their existing identity-based path instead of copying emoji bytes
 * into an additional in-memory LRU or hashing those bytes on the UI thread. Lazy grid composition
 * requests only nearby cells, so no full-server prefetch is needed.
 */
@Composable
internal fun EmojiGlyph(
    server: ServerState,
    emoji: EmojiChoice,
    size: Int = 28,
    model: PapoViewModel,
) {
    if (!emoji.custom) Text(emoji.value, fontSize = size.sp, maxLines = 1)
    else {
        val entry = server.emojis.firstOrNull { it.id == emoji.value }
        val context = LocalContext.current
        val identity =
            "emoji/${server.url}/${server.me}/${emoji.value}/${entry?.revision.orEmpty()}"
        val image =
            remember(model, identity) {
                CachedImage(identity) { model.emojiImage(server, emoji.value) }
            }
        val loader = remember(context) { MediaImages.loader(context) }
        var loaded by remember(image) { mutableStateOf(false) }
        Box(Modifier.size(size.dp), contentAlignment = Alignment.Center) {
            if (!loaded)
                Text(
                    ":${entry?.name ?: emoji.name}:",
                    style = MaterialTheme.typography.labelSmall,
                    maxLines = 1,
                )
            ManagedAsyncImage(
                model = image,
                description = ":${entry?.name ?: emoji.name}:",
                imageLoader = loader,
                modifier = Modifier.matchParentSize(),
                contentScale = ContentScale.Fit,
                retentionKey = "emoji/${emoji.value}/${entry?.revision}/$size",
                onSuccess = { loaded = true },
                onError = { loaded = false },
            )
        }
    }
}

/** A picked emoji as composer text: a server sticker's :name:, or the glyph. */
internal fun FfiReactionEmoji.composerToken(scope: AccountScope): String =
    when (this) {
        is FfiReactionEmoji.Custom -> scope.emojis[emojiId]?.let { ":${it.name}:" }.orEmpty()
        is FfiReactionEmoji.Unicode -> glyph
    }

/** The emoji sheet for reacting with any emoji ("More reactions"). */
@Composable
internal fun EmojiPicker(
    scope: AccountScope,
    onDismiss: () -> Unit,
    onPick: (FfiReactionEmoji) -> Unit,
) {
    var query by remember { mutableStateOf("") }
    var detail by remember(scope) { mutableStateOf<String?>(null) }
    ModalBottomSheet(onDismissRequest = { if (detail == null) onDismiss() }) {
        EmojiPickerBody(
            scope,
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
    detail?.let { id -> StickerDetails(scope, id, onDismiss = { detail = null }) }
}

/** The Unicode table and its alias search are the SDK's; a large search stays bounded. */
private const val UNICODE_SEARCH_LIMIT = 400u

/**
 * Shared content: changing sheet height never replaces this grid or its scroll position. The first
 * row is the SDK's ranking of the account's most used emoji; server stickers and the Unicode set
 * follow, filtered by the SDK's search when there is a query.
 */
@Composable
internal fun EmojiPickerBody(
    scope: AccountScope,
    query: String,
    onQueryChange: (String) -> Unit,
    onPick: (FfiReactionEmoji) -> Unit,
    onDetail: (String) -> Unit,
    showFavorites: Boolean,
    compact: Boolean,
    searchFocusRequested: Boolean = false,
    onExpand: () -> Unit = {},
    onClose: () -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val frequentlyUsed = remember(scope, scope.emojis) { scope.frequentEmoji(12) }
    val favorites =
        scope.favoriteStickers.filter { it in scope.emojis }.map { FfiReactionEmoji.Custom(it) }
    val trimmed = query.trim()
    val custom =
        remember(scope.emojis, trimmed) {
            scope.emojis.values
                .filter { it.name.contains(trimmed, true) }
                .sortedWith(
                    compareBy({ !it.name.startsWith(trimmed, true) }, { it.name.lowercase() })
                )
        }
    val unicode =
        remember(trimmed) {
            if (trimmed.isEmpty()) unicodeEmojis().map { it.glyph }
            else
                searchUnicodeEmoji(trimmed, UNICODE_SEARCH_LIMIT).mapNotNull {
                    (it as? FfiEmojiSuggestion.Unicode)?.emoji?.glyph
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
            if (trimmed.isEmpty() && frequentlyUsed.isNotEmpty())
                item(span = { GridItemSpan(maxLineSpan) }, key = "frequent-row") {
                    EmojiRow(frequentlyUsed, onPick, onDetail)
                }
            if (showFavorites && trimmed.isEmpty() && favorites.isNotEmpty())
                item(span = { GridItemSpan(maxLineSpan) }, key = "favorite-row") {
                    Column(Modifier.fillMaxWidth()) {
                        Text(
                            ui(R.string.favorites),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.labelSmall,
                        )
                        EmojiRow(favorites, onPick, onDetail)
                    }
                }
            if (custom.isEmpty())
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Text(
                        if (scope.emojis.isEmpty()) ui(R.string.this_server_hasn_t_added_emoji_yet)
                        else ui(R.string.no_matching_server_emoji),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(bottom = 12.dp),
                    )
                }
            items(custom, key = { "c/${it.id}" }) { e ->
                Box(
                    Modifier.fillMaxWidth()
                        .height(56.dp)
                        .clip(RoundedCornerShape(16.dp))
                        .combinedClickable(
                            onClickLabel = ui(R.string.insert_sticker, e.name),
                            onLongClickLabel = ui(R.string.sticker_name_accessibility, e.name),
                            onClick = { onPick(FfiReactionEmoji.Custom(e.id)) },
                            onLongClick = { onDetail(e.id) },
                        )
                        .semantics {
                            contentDescription = ui(R.string.sticker_name_accessibility, e.name)
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    CustomEmojiGlyph(e.id, ":${e.name}:", 48)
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
            items(unicode, key = { "u/$it" }) { glyph ->
                Box(
                    Modifier.size(52.dp)
                        .clip(RoundedCornerShape(16.dp))
                        .clickable { onPick(FfiReactionEmoji.Unicode(glyph)) }
                        .semantics { contentDescription = ui(R.string.emoji_value, glyph) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(glyph, fontSize = 28.sp)
                }
            }
            if (custom.isEmpty() && unicode.isEmpty())
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Text(
                        ui(R.string.no_emoji_found_try_another_name),
                        modifier = Modifier.padding(vertical = 24.dp),
                    )
                }
        }
    }
}

/** One row of emoji, as many as fit, evenly spaced; a sticker's long press opens its details. */
@Composable
private fun EmojiRow(
    emoji: List<FfiReactionEmoji>,
    onPick: (FfiReactionEmoji) -> Unit,
    onDetail: (String) -> Unit,
) {
    BoxWithConstraints(Modifier.fillMaxWidth().padding(bottom = 8.dp)) {
        val slots = (maxWidth / 52.dp).toInt().coerceAtLeast(1)
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
            emoji.take(slots).forEach { choice ->
                Box(
                    Modifier.weight(1f)
                        .height(52.dp)
                        .clip(RoundedCornerShape(12.dp))
                        .combinedClickable(
                            onClick = { onPick(choice) },
                            onLongClick =
                                (choice as? FfiReactionEmoji.Custom)?.let { custom ->
                                    { onDetail(custom.emojiId) }
                                },
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    ReactionEmojiGlyph(choice, 36)
                }
            }
        }
    }
}

/** A GIF's grid picture: its small rendition, else the original (desktop's rule). */
internal fun FfiGif.tileUrl(): String = previewUrl.ifEmpty { url }

/**
 * The GIF sheet, in the established layout: search, then Favorites, Recent and Trending from the
 * SDK (the provider is asked only once the sheet is open). A star keeps a GIF in Favorites;
 * Favorites and Recent also hold this account's own copies of GIFs saved from chat.
 */
@Composable
internal fun GifPicker(scope: AccountScope, onDismiss: () -> Unit, onPick: (PickedGif) -> Unit) {
    var tab by remember { mutableIntStateOf(2) }
    var query by remember { mutableStateOf("") }
    var results by remember { mutableStateOf<List<FfiGif>>(emptyList()) }
    var next by remember { mutableStateOf<UInt?>(null) }
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    var retry by remember { mutableIntStateOf(0) }
    // A later page that lands after the query or tab changed is ignored.
    var requestEpoch by remember { mutableIntStateOf(0) }
    val searching = query.isNotBlank()
    val displayed: List<PickedGif> =
        if (searching || tab == 2) results.map(PickedGif::Provider)
        else if (tab == 0) scope.favoriteGifs else scope.recentGifs
    val favorites =
        scope.favoriteGifs.mapNotNullTo(HashSet()) { (it as? PickedGif.Provider)?.gif?.id }
    suspend fun page(offset: UInt) =
        if (searching) scope.session.searchGifs(query.trim(), offset)
        else scope.session.trendingGifs(offset)
    LaunchedEffect(query, tab, retry) {
        requestEpoch++
        error = ""
        loading = false
        next = null
        if (tab != 2 && !searching) return@LaunchedEffect
        results = emptyList()
        loading = true
        try {
            if (searching) delay(300)
            val first = page(0u)
            results = first.gifs
            next = first.nextOffset
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            error = ui(R.string.couldn_t_load_gifs)
        } finally {
            loading = false
        }
    }
    val coroutines = rememberCoroutineScope()
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            Modifier.fillMaxWidth()
                .fillMaxHeight(.78f)
                .imePadding()
                .padding(horizontal = 16.dp)
                .testTag("gif-picker")
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    ui(R.string.gifs),
                    style = MaterialTheme.typography.titleLarge,
                    modifier = Modifier.weight(1f),
                )
                Text(
                    ui(R.string.powered_by_giphy),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            OutlinedTextField(
                query,
                { query = it },
                label = { Text(ui(R.string.search_gifs)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
                leadingIcon = { Icon(Icons.Outlined.Search, null) },
            )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf("Favorites", "Recent", "Trending").forEachIndexed { i, label ->
                    FilterChip(
                        !searching && tab == i,
                        {
                            tab = i
                            query = ""
                        },
                        label = { Text(uiLabel(label)) },
                    )
                }
            }
            if (error.isNotBlank())
                Column(Modifier.padding(vertical = 16.dp)) {
                    Text(
                        error,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    TextButton(onClick = { retry++ }) { Text(ui(R.string.retry)) }
                }
            if (loading && displayed.isEmpty())
                Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(Modifier.size(28.dp))
                }
            if (displayed.isEmpty() && !loading && error.isBlank())
                Text(
                    when {
                        searching || tab == 2 -> ui(R.string.no_gifs_found_try_another_search)
                        tab == 0 -> ui(R.string.star_a_gif_in_chat_to_keep_it_here)
                        else -> ui(R.string.recent_gifs_hint)
                    },
                    modifier = Modifier.padding(vertical = 24.dp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            LazyVerticalGrid(
                GridCells.Fixed(2),
                modifier = Modifier.weight(1f),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
                contentPadding = PaddingValues(bottom = 24.dp),
            ) {
                items(displayed, key = { it.key }) { choice ->
                    when (choice) {
                        is PickedGif.Provider ->
                            GifTile(scope, choice.gif, favorite = choice.gif.id in favorites) {
                                onPick(choice)
                            }
                        is PickedGif.Owned -> OwnedGifTile(scope, choice.gif) { onPick(choice) }
                    }
                }
                val offset = next
                if (offset != null && error.isBlank() && (tab == 2 || searching))
                    item(span = { GridItemSpan(maxLineSpan) }) {
                        TextButton(
                            onClick = {
                                coroutines.launch {
                                    val epoch = requestEpoch
                                    loading = true
                                    try {
                                        val more = page(offset)
                                        if (epoch == requestEpoch) {
                                            results = (results + more.gifs).distinctBy { it.id }
                                            next = more.nextOffset
                                        }
                                    } catch (e: CancellationException) {
                                        throw e
                                    } catch (_: Exception) {
                                        if (epoch == requestEpoch)
                                            error = ui(R.string.couldn_t_load_more_gifs)
                                    } finally {
                                        if (epoch == requestEpoch) loading = false
                                    }
                                }
                            },
                            enabled = !loading,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(if (loading) ui(R.string.loading) else ui(R.string.more_gifs))
                        }
                    }
            }
        }
    }
}

/** One GIF in the grid: its picture through the SDK, a press picks it, the star keeps it. */
@Composable
private fun GifTile(scope: AccountScope, gif: FfiGif, favorite: Boolean, onPick: () -> Unit) {
    val coroutines = rememberCoroutineScope()
    Box(
        Modifier.fillMaxWidth()
            .height(132.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .clickable(onClickLabel = gif.title.ifBlank { ui(R.string.gifs) }, onClick = onPick)
    ) {
        MediaImage(
            scope.media(FfiMediaSource.External(gif.tileUrl())),
            gif.title.ifBlank { "GIF" },
            viewer = false,
            gif = true,
        )
        IconButton(
            onClick = {
                coroutines.launch { runCatching { scope.session.favoriteGif(gif, !favorite) } }
            },
            modifier = Modifier.align(Alignment.TopEnd),
        ) {
            Icon(
                if (favorite) Icons.Outlined.Star else Icons.Outlined.StarBorder,
                if (favorite) ui(R.string.favorited) else ui(R.string.favorite),
                tint = if (favorite) MaterialTheme.colorScheme.primary else Color.White,
            )
        }
    }
}
