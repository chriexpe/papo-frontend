package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * The native screen retains its editor under one original SDK session. Channel metadata, rows,
 * permissions, media and durable outgoing operations remain the SDK's original projections.
 */
@Composable
internal fun SdkConversationScreen(
    owner: SdkSessionOwner,
    target: SdkConversationTarget,
    requestedOpen: FfiTimelineOpen?,
    onOpenHandled: () -> Unit,
    onBack: () -> Unit,
    onRevealingChannels: (Boolean) -> Unit,
    onMembers: () -> Unit,
    onProfile: (String) -> Unit,
    onExternal: (FfiExternalAuthor, FfiAvatarOwner?) -> Unit,
    covered: Boolean,
) =
    key(owner, target.id) {
        val session = owner.session
        val context = LocalContext.current.applicationContext
        val factory =
            remember(owner, target.id) {
                object : ViewModelProvider.Factory {
                    override fun <T : ViewModel> create(modelClass: Class<T>): T {
                        @Suppress("UNCHECKED_CAST")
                        return SdkComposerViewModel(owner, target.id, context.contentResolver) as T
                    }
                }
            }
        val composer: SdkComposerViewModel = viewModel(owner, "composer/${target.id}", factory)
        val composerSheets = rememberSdkComposerSheets(owner, target.id)
        val interactions = rememberSdkMessageInteractions(owner)
        require(composer.session === session) { "composer belongs to a different session" }
        DisposableEffect(composer) { onDispose { composer.saveDraft(immediate = true) } }
        val members = rememberSdkMembers(owner)
        val capabilities by rememberConversationCapabilities(owner, target.id)
        val connection by rememberConversationConnection(owner)
        val people = if (members.available) members.items else emptyList()
        val typing by rememberConversationTyping(owner, target.id)
        val channelCapabilities = capabilities?.channel ?: FfiChannelCapabilitiesState.Unavailable
        val density = LocalDensity.current
        val dimensions = LocalUiDimensions.current
        val focus = LocalFocusManager.current
        val keyboard = LocalSoftwareKeyboardController.current
        val view = LocalView.current
        val scope = rememberSdkSurfaceScope(owner)
        val overlayBlocking = LocalMediaOverlayBlocking.current
        var headerHeight by remember { mutableStateOf(90.dp) }
        var headerPillBottom by remember { mutableStateOf(82.dp) }
        var composerHeight by remember { mutableStateOf(90.dp) }
        val composerUi = remember(composer) { SdkComposerUi() }
        var mediaCovered by remember { mutableStateOf(false) }
        var outgoingCovered by remember { mutableStateOf<String?>(null) }
        var failure by remember { mutableStateOf<Int?>(null) }
        val outgoing =
            rememberConversationOutgoing(owner) { failure = R.string.sdk_outgoing_action_failed }
        LaunchedEffect(outgoing.contentVersion) {
            interactions.reactions.observeUnresolved(target.id)
        }
        var pendingOpen by remember { mutableStateOf<FfiTimelineOpen?>(null) }
        var pendingLocal by remember { mutableStateOf<String?>(null) }
        var editing by remember { mutableStateOf<FfiMessage?>(null) }
        var sticker by remember { mutableStateOf<String?>(null) }
        var pinsOpen by remember { mutableStateOf(false) }
        var replyLabel by remember { mutableStateOf<String?>(null) }
        var focusRequest by remember { mutableIntStateOf(0) }
        val blocked =
            covered ||
                composerUi.covered ||
                mediaCovered ||
                overlayBlocking ||
                editing != null ||
                sticker != null ||
                pinsOpen ||
                interactions.covered ||
                outgoingCovered != null
        fun hideKeyboard() {
            keyboard?.hide()
            focus.clearFocus()
        }
        fun navigate(open: FfiTimelineOpen) {
            hideKeyboard()
            pendingOpen = open
        }
        fun reply(message: FfiMessage, focusEditor: Boolean) {
            val snapshot = message.snapshot()
            val id = snapshot.id ?: return
            composer.edit(composer.editor.value.copy(reply = FfiMessageTarget.Remote(id)))
            val author =
                when (val identity = snapshot.author) {
                    is FfiAuthorIdentity.Person ->
                        people
                            .firstOrNull { it.id == identity.userId }
                            ?.let { displayName(it.nickname, it.username) }
                    is FfiAuthorIdentity.External -> identity.author.name
                    else -> null
                }
            replyLabel = author?.let {
                ui(
                    R.string.reply_to_1_s_2_s,
                    it,
                    parseMessageContent(snapshot.content.orEmpty()).use { content ->
                        sdkSnippetText(message.snippet(content), people)
                    },
                )
            }
            if (focusEditor) focusRequest++
        }
        fun mention(id: String) {
            val member = people.firstOrNull { it.id == id } ?: return
            val label = displayName(member.nickname, member.username) ?: return
            val suggestion =
                runCatching {
                    session.mentionSuggestions(target.id, label).firstOrNull {
                        (it.target as? FfiMentionTarget.User)?.userId == id
                    }
                }
                    .getOrNull() ?: return
            val current = composer.editor.value
            composer.edit(
                current.copy(text = current.text.insertSdk(null, "@${suggestion.name}", suggestion))
            )
            focusRequest++
        }
        SdkMediaHost(owner, onCovered = { mediaCovered = it }) {
            CompositionLocalProvider(
                LocalTimelineMediaVisible provides !blocked,
                LocalSdkSessionOwner provides owner,
            ) {
                Box(
                    Modifier.fillMaxSize()
                        .conversationSwipeBack(
                            enabled = !blocked && !composerUi.recording,
                            onBack = onBack,
                            onRevealing = onRevealingChannels,
                        )
                        .background(MaterialTheme.colorScheme.background)
                        .imePadding()
                        .navigationBarsPadding()
                ) {
                    val opening = pendingOpen ?: requestedOpen
                    ConversationWindow(
                        owner,
                        target.id,
                        opening,
                        onOpenHandled = {
                            if (pendingOpen != null) pendingOpen = null else onOpenHandled()
                        },
                        requestedLocalId = pendingLocal,
                        onLocalHandled = { pendingLocal = null },
                        mentions = target.badges?.mentionCount,
                        onMentions = { failure = R.string.sdk_mention_navigation_unavailable },
                        covered = blocked,
                        contentPadding =
                            PaddingValues(
                                top = headerHeight + 8.dp,
                                bottom = composerHeight + 8.dp,
                            ),
                        onFailure = { failure = R.string.conversation_unavailable },
                        empty = {
                            val online = connection?.state == FfiConnectionState.Online
                            EmptyState(
                                ui(
                                    if (online) R.string.the_start_of_something_good
                                    else R.string.no_saved_messages_yet
                                ),
                                if (online) ui(R.string.say_hello_in_1_s, target.title)
                                else ui(R.string.messages_will_appear_when_the_server_is_reachable),
                            )
                        },
                        message = { timeline, item, previous, next, highlighted, jump ->
                            SdkMessageRow(
                                session,
                                item,
                                previous,
                                next,
                                highlighted,
                                onReply = { reply(it, true) },
                                onMention = ::mention,
                                onJump = jump,
                                onActions = {
                                    interactions.menu(
                                        it,
                                        { timeline.observeSourceMessage(it) },
                                        { fresh -> reply(fresh, false) },
                                        { fresh ->
                                            hideKeyboard()
                                            editing = fresh
                                        },
                                    )
                                },
                                onReaction = { message, chip ->
                                    interactions.reactions.toggle(message, chip.emoji)
                                },
                                onReactionPeople = { message, chip ->
                                    interactions.people(message, chip) {
                                        timeline.observeSourceMessage(message)
                                    }
                                },
                                members = people,
                                outgoingRevision = outgoing.contentVersion,
                                capabilities = channelCapabilities,
                                observeSource = { timeline.observeSourceMessage(item.message) },
                                onProfile = onProfile,
                                onSticker = { sticker = it },
                                onExternal = onExternal,
                                onEmbedActions = { message, embedId ->
                                    interactions.menu(
                                        message,
                                        { timeline.observeSourceMessage(message) },
                                        { fresh -> reply(fresh, false) },
                                        { fresh ->
                                            hideKeyboard()
                                            editing = fresh
                                        },
                                        embedId = embedId,
                                    )
                                },
                            )
                        },
                        outgoing = { timeline, item ->
                            SdkOutgoingMessage(
                                owner,
                                item,
                                people,
                                outgoing.uploadProgress,
                                onProfile = onProfile,
                                onExternal = onExternal,
                                onSticker = { sticker = it },
                                onJump = ::navigate,
                                observeSource = { message ->
                                    timeline.observeSourceMessage(message)
                                },
                            ) { active ->
                                outgoingCovered =
                                    if (active) item.id
                                    else outgoingCovered.takeUnless { it == item.id }
                            }
                        },
                    )
                    SdkConversationHeader(
                        target,
                        connection?.state,
                        onBack,
                        onPins = {
                            hideKeyboard()
                            pinsOpen = true
                        },
                        onMembers = onMembers,
                        onReconnect = {
                            scope.launch {
                                try {
                                    session.reconnect()
                                } catch (cancelled: CancellationException) {
                                    throw cancelled
                                } catch (_: Exception) {
                                    failure = R.string.conversation_unavailable
                                }
                            }
                        },
                        onHeight = { full, pill ->
                            headerHeight = full
                            headerPillBottom = pill
                        },
                    )
                    Column(
                        Modifier.align(Alignment.BottomCenter)
                            .fillMaxWidth()
                            .onSizeChanged { composerHeight = with(density) { it.height.toDp() } }
                            .testTag("chat-composer")
                            .padding(dimensions.composerPadding)
                    ) {
                        SdkConversationComposer(
                            composer,
                            composerSheets,
                            ui(
                                R.string.message_to,
                                if (target.isDirect) target.title else "#${target.title}",
                            ),
                            enabled = true,
                            resourceVersion = members.version,
                            onOpenReply = {
                                when (it) {
                                    is FfiMessageTarget.Remote ->
                                        navigate(FfiTimelineOpen.FocusedAt(it.id))
                                    is FfiMessageTarget.Local -> {
                                        hideKeyboard()
                                        pendingLocal = it.id
                                    }
                                }
                            },
                            uiState = composerUi,
                            replyLabel = replyLabel,
                            typingNames =
                                typing.mapNotNull { typing ->
                                    people
                                        .firstOrNull { it.id == typing.userId }
                                        ?.let { displayName(it.nickname, it.username) }
                                },
                            typingPhrase = typing.singleOrNull()?.phrase.orEmpty(),
                            requestFocus = focusRequest,
                        )
                    }
                    if (composerUi.emojiOpen)
                        composerSheets.emoji(
                            { composer.edit(composer.editor.value.pickEmoji(it)) },
                            { composerUi.emojiOpen = false },
                            Modifier.align(Alignment.BottomCenter)
                                .fillMaxWidth()
                                .fillMaxHeight()
                                .padding(
                                    top = headerPillBottom + 8.dp,
                                    bottom = composerHeight + 8.dp,
                                )
                                .zIndex(5f),
                        )
                    failure?.let { code ->
                        FeedbackPill(
                            ui(code),
                            { failure = null },
                            Modifier.align(Alignment.TopCenter)
                                .padding(top = headerHeight, start = 16.dp, end = 16.dp),
                        )
                    }
                }
                sticker?.let { id -> SdkStickerDetails(owner, id) { sticker = null } }
                if (pinsOpen)
                    SdkPinnedMessages(
                        owner,
                        target,
                        people,
                        interactions,
                        onDismiss = { pinsOpen = false },
                        onOpen = ::navigate,
                        onProfile = onProfile,
                        onExternal = onExternal,
                        onSticker = { sticker = it },
                        covered =
                            covered ||
                                mediaCovered ||
                                overlayBlocking ||
                                interactions.selected != null ||
                                sticker != null,
                    )
                SdkMessageInteractionOverlays(
                    owner,
                    interactions,
                    people,
                    outgoing.contentVersion,
                    onProfile = onProfile,
                )
            }
        }
        editing?.let { original ->
            val snapshot = remember(original) { original.snapshot() }
            snapshot.id?.let { id ->
                SdkEditMessageSheet(
                    owner,
                    target.id,
                    FfiMessageTarget.Remote(id),
                    snapshot.content.orEmpty(),
                    !snapshot.attachments.isNullOrEmpty() || !snapshot.embeds.isNullOrEmpty(),
                    onDismiss = { editing = null },
                    resourceVersion = members.version,
                    original = original,
                )
            }
        }
        // Registered after the child surfaces: the actual native IME always gets first Back
        // handling.
        val ime = WindowInsets.ime
        BackHandler(!overlayBlocking && !blocked && !composerUi.recording) {
            val visible =
                ViewCompat.getRootWindowInsets(view)?.isVisible(WindowInsetsCompat.Type.ime()) ==
                    true
            if (visible || ime.getBottom(density) > 0) hideKeyboard() else onBack()
        }
    }
