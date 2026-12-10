@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Native original Favorites/Recent/Trending sheet; SDK owns provider requests and saved sources.
 */
@Composable
internal fun SdkGifPicker(
    owner: SdkSessionOwner,
    onPick: (FfiGif) -> Unit,
    onAttachment: (FfiOutgoingAttachment) -> Unit,
    onDismiss: () -> Unit,
) {
    var tab by remember { mutableIntStateOf(2) }
    var query by remember { mutableStateOf("") }
    val results = remember { mutableStateListOf<FfiGif>() }
    var next by remember { mutableStateOf<UInt?>(null) }
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<Int?>(null) }
    var retry by remember { mutableIntStateOf(0) }
    var requestEpoch by remember { mutableLongStateOf(0L) }
    var selecting by remember { mutableStateOf<String?>(null) }
    val scope = rememberSdkSurfaceScope(owner)
    val expressions by (LocalSdkExpressions.current ?: rememberSdkExpressions(owner))
    val connection by rememberConversationConnection(owner)
    val fromProvider = query.isNotBlank() || tab == 2
    val library = expressions.library
    val saved =
        remember(library, tab) {
            (if (tab == 0) library?.favorites else library?.recents).orEmpty().filter {
                it.gif != null || it.ownedGif != null
            }
        }
    val libraryLoading =
        !fromProvider && library == null && expressions.fault == null && !expressions.closed
    val libraryFailed = !fromProvider && (expressions.fault != null || expressions.closed)
    suspend fun request(search: String, offset: UInt, epoch: Long) {
        try {
            val page =
                if (search.isBlank()) owner.session.trendingGifs(offset)
                else owner.session.searchGifs(search, offset)
            if (epoch != requestEpoch || owner.isRetiring) return
            if (page.generation != owner.session.generation()) {
                error = R.string.account_changed
                return
            }
            // Native lazy keys keep the first original provider record if pages overlap.
            val existing = results.mapTo(hashSetOf()) { it.id }
            results.addAll(page.gifs.filter { existing.add(it.id) })
            next = page.nextOffset
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            if (epoch == requestEpoch) error = R.string.couldn_t_load_gifs
        } finally {
            if (epoch == requestEpoch) loading = false
        }
    }
    DisposableEffect(owner, query, tab, retry, connection?.generation) {
        val epoch = ++requestEpoch
        val search = query
        error = null
        loading = false
        next = null
        val job =
            if (fromProvider) {
                results.clear()
                loading = true
                scope.launch {
                    if (search.isNotBlank()) delay(300)
                    request(search, 0u, epoch)
                }
            } else null
        onDispose { job?.cancel() }
    }
    fun select(item: FfiExpressionItem) {
        if (selecting != null || owner.isRetiring) return
        val owned = item.ownedGif
        if (owned == null) {
            item.gif?.let(onPick)
            return
        }
        selecting = owned.id
        scope.launch {
            var unadopted: FfiOutgoingAttachment? = null
            try {
                val original = owner.session.selectOwnedGif(owned.id)
                unadopted = original
                if (!owner.isRetiring) {
                    onAttachment(original)
                    unadopted = null
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = R.string.gif_unavailable
            } finally {
                unadopted?.let { releaseComposerAttachments(listOf(it)) }
                selecting = null
            }
        }
    }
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
                listOf(R.string.favorites, R.string.recent, R.string.trending).forEachIndexed {
                    index,
                    label ->
                    FilterChip(
                        query.isBlank() && tab == index,
                        {
                            tab = index
                            query = ""
                        },
                        label = { Text(ui(label)) },
                    )
                }
            }
            val failure = error ?: if (libraryFailed) R.string.sdk_expression_unavailable else null
            failure?.let {
                Column(Modifier.padding(vertical = 16.dp)) {
                    Text(
                        ui(it),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (fromProvider) TextButton(onClick = { retry++ }) { Text(ui(R.string.retry)) }
                }
            }
            val empty = if (fromProvider) results.isEmpty() else saved.isEmpty()
            if ((loading || libraryLoading) && empty)
                Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(Modifier.size(28.dp))
                }
            if (empty && !loading && !libraryLoading && failure == null)
                Text(
                    ui(
                        when {
                            fromProvider -> R.string.no_gifs_found_try_another_search
                            tab == 0 -> R.string.star_a_gif_in_chat_to_keep_it_here
                            else -> R.string.recent_gifs_hint
                        }
                    ),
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
                if (fromProvider)
                    items(results, key = { it.id }) { gif ->
                        SdkGifTile(
                            owner,
                            gif.title,
                            FfiMediaSource.External(gif.previewUrl.ifBlank { gif.url }),
                            onPick = { if (!owner.isRetiring) onPick(gif) },
                        ) {
                            SdkKnownGifStar(
                                owner,
                                gif,
                                null,
                                { error = it },
                                Modifier.align(Alignment.TopEnd),
                            )
                        }
                    }
                else
                    items(saved, key = { it.id.toString() }) { item ->
                        SdkGifTile(owner, item.name, item.media, onPick = { select(item) }) {
                            SdkKnownGifStar(
                                owner,
                                item.gif,
                                item.ownedGif,
                                { error = it },
                                Modifier.align(Alignment.TopEnd),
                            )
                            if (selecting == item.ownedGif?.id && selecting != null)
                                CircularProgressIndicator(
                                    Modifier.align(Alignment.Center).size(24.dp)
                                )
                        }
                    }
                if (next != null && error == null && fromProvider)
                    item(span = { GridItemSpan(maxLineSpan) }) {
                        TextButton(
                            onClick = {
                                val offset = next ?: return@TextButton
                                val epoch = requestEpoch
                                val search = query
                                loading = true
                                scope.launch { request(search, offset, epoch) }
                            },
                            enabled = !loading,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(ui(if (loading) R.string.loading else R.string.more_gifs))
                        }
                    }
            }
        }
    }
}

/** Original fixed native tile; all encoded bytes and cache identity are supplied by SDK media. */
@Composable
private fun SdkGifTile(
    owner: SdkSessionOwner,
    name: String,
    source: FfiMediaSource?,
    onPick: () -> Unit,
    overlay: @Composable BoxScope.() -> Unit,
) {
    Box(
        Modifier.fillMaxWidth()
            .height(132.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(MaterialTheme.colorScheme.surfaceContainer)
    ) {
        if (source != null) MediaImage(SdkMediaInput.Source(owner, source), name, onClick = onPick)
        else Text(ui(R.string.gif_unavailable), Modifier.align(Alignment.Center).padding(12.dp))
        overlay()
    }
}
