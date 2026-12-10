@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*
import dev.chrisbanes.haze.hazeSource
import java.time.LocalDate
import java.time.ZoneId

/** Original global search field/results inserted by the native channel list's existing slot. */
@Composable
internal fun SdkConversationSearch(
    owner: SdkSessionOwner,
    lists: SdkChannelLists,
    direct: Boolean,
    onOpen: (SdkConversationTarget, FfiTimelineOpen?) -> Unit,
    modifier: Modifier,
    defaultList: @Composable () -> Unit,
    onProfile: (String) -> Unit,
    onExternal: (FfiExternalAuthor, FfiAvatarOwner?) -> Unit,
) {
    val model: SdkSearchState = viewModel(owner, "conversation-search") { SdkSearchState(owner) }
    val members = rememberSdkMembers(owner)
    val people = if (members.available) members.items else emptyList()
    val connection by rememberConversationConnection(owner)
    val online = connection?.state == FfiConnectionState.Online
    val settings = rememberSdkNotificationSettings(owner)
    val query = model.query
    val searching = query.text.isNotBlank()
    val exact = model.displayedFor == query.text
    val dimensions = LocalUiDimensions.current
    val keyboard = LocalSoftwareKeyboardController.current
    val focus = LocalFocusManager.current
    val lifecycle by LocalLifecycleOwner.current.lifecycle.currentStateFlow.collectAsState()
    val window = LocalWindowInfo.current
    var focused by remember { mutableStateOf(false) }
    var channelActions by remember(owner) { mutableStateOf<FfiChannelItem?>(null) }
    var sticker by remember(owner) { mutableStateOf<String?>(null) }
    var failure by remember(owner) { mutableStateOf<Int?>(null) }
    var mediaCovered by remember { mutableStateOf(false) }
    val interactions = rememberSdkMessageInteractions(owner)
    val outgoing =
        rememberConversationOutgoing(owner) { failure = R.string.sdk_outgoing_action_failed }
    LaunchedEffect(outgoing.contentVersion) { interactions.reactions.observeUnresolved(null) }
    val list = rememberLazyListState(cacheWindow = remember { LazyLayoutCacheWindow(2f, 2f) })
    val visible by
        remember(list) {
            derivedStateOf {
                list.layoutInfo.let { layout ->
                    layout.visibleItemsInfo
                        .filter {
                            it.offset < layout.viewportEndOffset &&
                                it.offset + it.size > layout.viewportStartOffset
                        }
                        .map { it.key }
                        .toSet()
                }
            }
        }
    val today = LocalDate.now()
    val locale = AppLanguage.locale
    val calendar =
        remember(today, locale) {
            FfiSearchCalendar(
                today.toString(),
                if (locale.language == "pt") FfiDateOrder.DAY_FIRST else FfiDateOrder.MONTH_FIRST,
                if (locale.language == "pt") FfiDateWords.PORTUGUESE else FfiDateWords.ENGLISH,
            )
        }
    val timezone = remember { FfiTimeZone.Iana(ZoneId.systemDefault().id) }
    LaunchedEffect(query.text, members.version, lists.channels.version, connection, calendar) {
        model.analyze(calendar, timezone, connection?.generation, online)
    }
    DisposableEffect(model) { onDispose { model.stop() } }
    val hints =
        remember(model.draft, query.selection, focused, locale) {
            if (focused)
                model.draft
                    ?.let {
                        runCatching { sdkSearchHints(it, query.text, query.selection.end) }
                            .getOrDefault(emptyList())
                    }
                    .orEmpty()
            else emptyList()
        }
    val matching =
        remember(model.draft, query.text) {
            if (searching && model.analysis?.filters?.isEmpty() == true)
                model.draft?.matchingNames(query.text.trim().removePrefix("@").removePrefix("#"))
            else null
        }
    val channels =
        matching?.channelIds.orEmpty().mapNotNull { id ->
            lists.channels.rows.items.firstOrNull { it.id == id && it.kind == FfiChannelKind.TEXT }
        }
    val account = remember(owner) { owner.session.account() }
    val localPeople =
        matching?.userIds.orEmpty().mapNotNull { id ->
            people.firstOrNull { it.id == id && it.id != account.userId }
        }
    fun hideKeyboard() {
        focus.clearFocus()
        keyboard?.hide()
    }
    fun open(hit: FfiSearchHit) {
        try {
            val original = model.service.target(hit)
            val target =
                lists.resolve(original.channelId)
                    ?: run {
                        failure = R.string.sdk_search_source_unavailable
                        return
                    }
            hideKeyboard()
            onOpen(
                target,
                FfiTimelineOpen.Focused(FfiHistoryCursor(original.createdAt, original.messageId)),
            )
        } catch (_: Exception) {
            failure = R.string.sdk_search_source_unavailable
        }
    }
    BackHandler(
        searching &&
            !interactions.covered &&
            !mediaCovered &&
            sticker == null &&
            channelActions == null
    ) {
        model.query = TextFieldValue()
        hideKeyboard()
    }
    SdkMediaHost(owner, onCovered = { mediaCovered = it }) {
        val catalog by rememberSdkEmojiCatalog(owner)
        LaunchedEffect(catalog) { model.emojis(catalog) }
        val blocked =
            interactions.covered ||
                mediaCovered ||
                sticker != null ||
                channelActions != null ||
                LocalMediaOverlayBlocking.current
        Column(modifier.fillMaxSize()) {
            OutlinedTextField(
                query,
                onValueChange = { model.query = it },
                placeholder = { Text(ui(R.string.search_channels_people_messages)) },
                leadingIcon = { Icon(Icons.Outlined.Search, null) },
                trailingIcon =
                    if (query.text.isNotEmpty())
                        ({
                            IconButton(onClick = { model.query = TextFieldValue() }) {
                                Icon(Icons.Outlined.Close, ui(R.string.clear_search))
                            }
                        })
                    else null,
                singleLine = true,
                shape = RoundedCornerShape(24.dp),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions =
                    KeyboardActions(
                        onSearch = {
                            if (hints.isNotEmpty())
                                model.query = applySdkSearchHint(query, hints.first())
                            else hideKeyboard()
                        }
                    ),
                modifier =
                    Modifier.fillMaxWidth()
                        .padding(horizontal = dimensions.screenPadding, vertical = 8.dp)
                        .testTag("global-search")
                        .onFocusChanged { focused = it.isFocused },
            )
            if (hints.isNotEmpty())
                Surface(
                    Modifier.padding(horizontal = dimensions.screenPadding).fillMaxWidth(),
                    shape = RoundedCornerShape(18.dp),
                    color = MaterialTheme.colorScheme.surfaceContainer,
                ) {
                    LazyColumn(Modifier.heightIn(max = 216.dp).testTag("search-suggestions")) {
                        items(hints, key = { it.binding }) { hint ->
                            ListItem(
                                headlineContent = {
                                    Text(hint.label, maxLines = 2, overflow = TextOverflow.Ellipsis)
                                },
                                leadingContent = { Icon(Icons.Outlined.FilterAlt, null) },
                                colors =
                                    ListItemDefaults.colors(containerColor = Color.Transparent),
                                modifier =
                                    Modifier.clickable {
                                        model.query = applySdkSearchHint(query, hint)
                                    },
                            )
                        }
                    }
                }
            if (!searching) Box(Modifier.weight(1f)) { defaultList() }
            else
                LazyColumn(
                    state = list,
                    modifier =
                        Modifier.weight(1f)
                            .fillMaxWidth()
                            .hazeSource(LocalHaze.current)
                            .testTag("conversation-results"),
                    contentPadding = PaddingValues(start = 12.dp, end = 12.dp, bottom = 128.dp),
                ) {
                    if (channels.isNotEmpty())
                        item("channels") { SdkSearchHeading(ui(R.string.channels)) }
                    items(channels, key = { "channel/${it.id}" }) { channel ->
                        SdkChannelItem(
                            channel,
                            settings?.mutes?.any { it.channelId == channel.id },
                            {
                                hideKeyboard()
                                onOpen(SdkConversationTarget.Channel(channel), null)
                            },
                            { channelActions = channel },
                        )
                    }
                    if (localPeople.isNotEmpty())
                        item("people") { SdkSearchHeading(ui(R.string.people)) }
                    items(localPeople, key = { "person/${it.id}" }) {
                        SdkSearchPerson(owner, it, onProfile)
                    }
                    item("messages") { SdkSearchHeading(ui(R.string.messages)) }
                    when {
                        !online ->
                            item("offline") {
                                SdkSearchNotice(
                                    ui(R.string.connect_to_search_messages_across_this_server)
                                )
                            }
                        model.analysis?.problem != null ->
                            item("problem") {
                                SdkSearchNotice(
                                    ui(R.string.complete_a_filter_above_or_enter_a_search_term)
                                )
                            }
                        model.loading || model.analysis == null ->
                            item("loading") {
                                Box(
                                    Modifier.fillMaxWidth().padding(24.dp),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    CircularProgressIndicator(Modifier.size(24.dp))
                                }
                            }
                    }
                    if (model.failure)
                        item("failure") {
                            Row(
                                Modifier.padding(20.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    ui(R.string.sdk_search_failed),
                                    Modifier.weight(1f),
                                    color = MaterialTheme.colorScheme.error,
                                )
                                TextButton(
                                    onClick = {
                                        if (model.draft == null)
                                            model.analyze(
                                                calendar,
                                                timezone,
                                                connection?.generation,
                                                online,
                                            )
                                        else model.retry()
                                    }
                                ) {
                                    Text(ui(R.string.retry))
                                }
                            }
                        }
                    if (
                        exact &&
                            !model.loading &&
                            !model.failure &&
                            model.count is FfiSearchCount.Exact &&
                            model.hits.isEmpty()
                    )
                        item("empty") { SdkSearchNotice(ui(R.string.no_matching_messages)) }
                    items(
                        if (exact) model.hits else emptyList(),
                        key = { "message/${it.id}" },
                    ) { entry ->
                        val hit = entry.hit
                        val row = "message/${entry.id}"
                        val shown =
                            row in visible &&
                                !blocked &&
                                window.isWindowFocused &&
                                lifecycle.isAtLeast(Lifecycle.State.RESUMED)
                        CompositionLocalProvider(
                            LocalMediaRowId provides row,
                            LocalTimelineMediaVisible provides shown,
                        ) {
                            SdkSearchMessageResult(
                                owner,
                                model.service,
                                hit,
                                shown,
                                model.hydrationSlots,
                                people,
                                { open(hit) },
                                interactions,
                                onProfile,
                                onExternal,
                                { sticker = it },
                            )
                        }
                    }
                    if (exact && model.hasMore)
                        item("more") {
                            TextButton(onClick = model::more, enabled = !model.loading) {
                                Text(ui(R.string.load_more_messages))
                            }
                        }
                }
        }
        channelActions?.let { SdkChannelActionsSheet(owner, it) { channelActions = null } }
        sticker?.let { SdkStickerDetails(owner, it) { sticker = null } }
        SdkMessageInteractionOverlays(
            owner,
            interactions,
            people,
            outgoing.contentVersion,
            onProfile,
        )
        failure?.let { error ->
            AlertDialog(
                onDismissRequest = { failure = null },
                text = { Text(ui(error)) },
                confirmButton = {
                    TextButton(onClick = { failure = null }) { Text(ui(R.string.close)) }
                },
            )
        }
    }
}

@Composable
private fun SdkSearchHeading(text: String) =
    Text(
        text,
        Modifier.padding(start = 20.dp, top = 20.dp, bottom = 8.dp),
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )

@Composable
private fun SdkSearchNotice(text: String) =
    Text(
        text,
        Modifier.padding(20.dp),
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )

@Composable
private fun SdkSearchPerson(
    owner: SdkSessionOwner,
    person: FfiMemberItem,
    onProfile: (String) -> Unit,
) {
    val name = displayName(person.nickname, person.username) ?: ui(R.string.unknown)
    DensityListItem(
        headlineContent = {
            Text(
                name,
                color = person.nameColour?.color() ?: MaterialTheme.colorScheme.onSurface,
                modifier = Modifier.testTag("member-name-${person.id}"),
                fontWeight = FontWeight.Medium,
            )
        },
        supportingContent = { Text("@${person.username.orEmpty()}") },
        leadingContent = { SdkUserAvatar(owner, person.id, name) },
        trailingContent = { Icon(Icons.Outlined.PersonOutline, null) },
        modifier = Modifier.clip(RoundedCornerShape(18.dp)).clickable { onProfile(person.id) },
    )
}
