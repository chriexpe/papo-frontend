package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.papo.sdk.ChannelState
import com.papo.sdk.DirectMessageState
import com.papo.sdk.MemberGroupState
import com.papo.sdk.blockDeliveries
import com.papo.sdk.channelDeliveries
import com.papo.sdk.collectWhileActive
import com.papo.sdk.connectionStates
import com.papo.sdk.directMessageDeliveries
import com.papo.sdk.generated.FfiAccountCapabilityView
import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiChannelBadges
import com.papo.sdk.generated.FfiConnectionState
import com.papo.sdk.generated.FfiConversationBadges
import com.papo.sdk.generated.FfiCustomEmoji
import com.papo.sdk.generated.FfiEmojiCatalogUpdate
import com.papo.sdk.generated.FfiMediaChange
import com.papo.sdk.generated.FfiMediaSource
import com.papo.sdk.generated.FfiReactionEmoji
import com.papo.sdk.generated.FfiServerCapabilities
import com.papo.sdk.generated.FfiServerCapabilitiesState
import com.papo.sdk.generated.FfiServerMetadata
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.memberGroupDeliveries
import com.papo.sdk.profileDeliveries
import com.papo.sdk.roleDeliveries
import com.papo.sdk.rosterDeliveries
import com.papo.sdk.sdkObservation
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch

/**
 * One shown account's original session and the observations its screens share: channels, direct
 * conversations, per-conversation badges, server facts, connection and account capabilities, plus
 * its avatar pictures. Each observation starts the first time a screen reads it and runs while the
 * Activity is started; [close] ends them all. Domain facts stay in the SDK; this only holds the
 * images the SDK published, for one exact session that is never swapped for another.
 */
@Stable
internal class AccountScope(val session: FfiSession, private val owner: LifecycleOwner) :
    AutoCloseable {
    val account: FfiAccountId = session.account()

    /**
     * Work that must outlive the screen that started it, such as settling a send whose screen was
     * left; it ends with the account's scope.
     */
    val work =
        kotlinx.coroutines.CoroutineScope(
            kotlinx.coroutines.SupervisorJob() + kotlinx.coroutines.Dispatchers.Main.immediate
        )
    private val collections = mutableListOf<Job>()
    private var closed = false

    /** Set when one of this account's observations ends with an SDK failure (sign-out, closure). */
    var ended by mutableStateOf(false)
        private set

    private val channelsStart = lazy {
        ChannelState().also { state -> start(session.channelDeliveries(), state::apply) }
    }
    val channels: ChannelState by channelsStart

    /** This account's direct conversations alone; the global list observes every account. */
    private val directsStart = lazy {
        DirectMessageState().also { state ->
            start(directMessageDeliveries(listOf(session)), state::apply)
        }
    }
    val directs: DirectMessageState by directsStart

    private val membersStart = lazy {
        MemberGroupState().also { state -> start(session.memberGroupDeliveries(), state::apply) }
    }
    val members: MemberGroupState by membersStart

    private val profilesStart = lazy {
        com.papo.sdk.ProfileState().also { state ->
            start(session.profileDeliveries()) { delivery ->
                state.apply(delivery)
                reloadDroppedProfiles(state)
            }
        }
    }

    // Profiles shown now (how many screens show each), and which of them the last delivery held.
    // A reconnect's full refresh drops every profile read on request, so a shown one it dropped is
    // asked for again; one the server never gave is not, which keeps a missing profile from being
    // asked for in a loop.
    private val shownProfiles = mutableMapOf<String, Int>()
    private var heldProfiles = emptySet<String>()

    private fun reloadDroppedProfiles(state: com.papo.sdk.ProfileState) {
        val held = state.rows.items.mapTo(HashSet()) { it.member.id }
        val dropped = shownProfiles.keys.filter { it in heldProfiles && it !in held }
        heldProfiles = held
        if (dropped.isNotEmpty()) work.launch { readProfiles(dropped) }
    }

    /** Member profiles (description, status, member since) as the SDK publishes them. */
    val profiles: com.papo.sdk.ProfileState by profilesStart

    /**
     * Asks the SDK to read [userId]'s profile from the server, as desktop does when a card or the
     * Profile page opens; [profile] follows. A failure leaves what was known.
     */
    suspend fun loadProfile(userId: String) {
        readProfiles(listOf(userId))
    }

    /**
     * For a screen showing [userId]'s profile, while it shows: reads it now, and again whenever a
     * reconnect drops it. Returns only by cancellation, when the screen leaves.
     */
    suspend fun showProfile(userId: String): Nothing {
        shownProfiles[userId] = (shownProfiles[userId] ?: 0) + 1
        try {
            loadProfile(userId)
            awaitCancellation()
        } finally {
            val left = (shownProfiles[userId] ?: 1) - 1
            if (left > 0) shownProfiles[userId] = left else shownProfiles.remove(userId)
        }
    }

    private suspend fun readProfiles(userIds: List<String>) {
        try {
            session.loadProfiles(userIds)
        } catch (cancellation: kotlin.coroutines.cancellation.CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            // The card shows what the SDK already knows.
        }
    }

    fun profile(userId: String): com.papo.sdk.generated.FfiProfileItem? =
        profiles.rows.items.firstOrNull { it.member.id == userId }

    private val rosterStart = lazy {
        com.papo.sdk.MemberListState().also { state ->
            start(session.rosterDeliveries(), state::apply)
        }
    }

    /**
     * Everyone on the server, banned people included, in the SDK's order (desktop's People source);
     * the member list (`members`) leaves banned people out.
     */
    val roster: List<com.papo.sdk.generated.FfiMemberItem>
        get() = rosterStart.value.rows.items

    private val blocksStart = lazy {
        com.papo.sdk.MemberListState().also { state ->
            start(session.blockDeliveries(), state::apply)
        }
    }

    /** The people this account blocked, in the SDK's order. */
    val blockedPeople: List<com.papo.sdk.generated.FfiMemberItem>
        get() = blocksStart.value.rows.items

    /** Whether this account blocked [userId], as the SDK's block list says. */
    fun blocked(userId: String): Boolean = blocksStart.value.rows.items.any { it.id == userId }

    /** A person's presence as the SDK's live activity reports it; null while unknown. */
    fun presence(userId: String): com.papo.sdk.generated.FfiPresenceMark? {
        activityObservation
        val view = activityImage?.let { runCatching { it.view(listOf(userId)) }.getOrNull() }
        return view?.people?.firstOrNull { it.userId == userId }?.presence
    }

    private var badgeImage by mutableStateOf<FfiConversationBadges?>(null)
    private val badgeObservation by lazy {
        start(
            sdkObservation(
                open = { session.observeConversationBadges() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        ) {
            badgeImage = it
        }
    }

    /** Badge evidence of one conversation; null until the SDK has evaluated it. */
    fun badges(channelId: String): FfiChannelBadges? {
        badgeObservation
        val image = badgeImage?.takeIf { it.version != 0uL } ?: return null
        return image.conversations.firstOrNull { it.channelId == channelId }?.badges
    }

    private var metadataImage by mutableStateOf<FfiServerMetadata?>(null)
    private val metadataObservation by lazy {
        start(session.serverMetadata()) { metadataImage = it }
    }

    val metadata: FfiServerMetadata?
        get() {
            metadataObservation
            return metadataImage
        }

    private var connectionImage by mutableStateOf<FfiConnectionState?>(null)
    private val connectionObservation by lazy {
        start(session.connectionStates()) { connectionImage = it.state }
    }

    /** Null until the first status; connection does not mean history or reads have caught up. */
    val connection: FfiConnectionState?
        get() {
            connectionObservation
            return connectionImage
        }

    // The account's notification handle for this phone's settings, released with the scope.
    private val phoneNotifications = lazy { session.notifications() }
    private var phoneSettingsImage by
        mutableStateOf<com.papo.sdk.generated.FfiNotificationSettings?>(null)
    private val phoneSettingsObservation by lazy {
        start(
            sdkObservation(
                open = { phoneNotifications.value.observeSettings() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        ) {
            phoneSettingsImage = it
        }
    }

    /**
     * This phone's notification settings for the account (the SDK's phone layer: its switch and the
     * channels muted here); null until read. An ended mute is gone from it.
     */
    val phoneSettings: com.papo.sdk.generated.FfiNotificationSettings?
        get() {
            phoneSettingsObservation
            return phoneSettingsImage
        }

    /** How [channelId] is muted on this phone, or null when it is not. */
    fun channelMute(channelId: String): com.papo.sdk.generated.FfiChannelMute? =
        phoneSettings?.mutes?.firstOrNull { it.channelId == channelId }?.mute

    private val rolesStart = lazy {
        com.papo.sdk.RoleListState().also { state -> start(session.roleDeliveries(), state::apply) }
    }

    /** The server's roles in the SDK's order; empty until read. */
    val roles: List<com.papo.sdk.generated.FfiRoleLabel>
        get() = rolesStart.value.rows.items

    private var capabilityImage by mutableStateOf<FfiAccountCapabilityView?>(null)
    private val capabilityObservation by lazy {
        start(
            sdkObservation(
                open = { session.observeAccountCapabilities() },
                initial = { it.snapshot() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        ) {
            capabilityImage = it
        }
    }

    /** Server-wide capabilities; null while unknown, which offers no action. */
    val serverCapabilities: FfiServerCapabilities?
        get() {
            capabilityObservation
            return (capabilityImage?.server as? FfiServerCapabilitiesState.Available)?.value
        }

    private var emojiCatalog by mutableStateOf<Map<String, FfiCustomEmoji>>(emptyMap())
    private var emojiSearcher by mutableStateOf<com.papo.sdk.generated.FfiEmojiCatalog?>(null)
    private val emojiObservation by lazy {
        start(
            sdkObservation(
                open = { session.observeEmojiCatalog() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        ) { update ->
            if (update is FfiEmojiCatalogUpdate.Ready) {
                emojiSearcher = update.catalog
                emojiCatalog = update.catalog.snapshot().emojis.associateBy { it.id }
            }
        }
    }

    /** This server's custom emoji catalog by id; empty until the SDK has published it. */
    val emojis: Map<String, FfiCustomEmoji>
        get() {
            emojiObservation
            return emojiCatalog
        }

    /**
     * The SDK's emoji search over this server's stickers and the Unicode set, stickers first.
     * Before the catalog arrives, only Unicode emoji are searched.
     */
    fun emojiSearch(query: String, limit: UInt): List<com.papo.sdk.generated.FfiEmojiSuggestion> {
        emojiObservation
        return emojiSearcher?.let { runCatching { it.search(query, limit) }.getOrNull() }
            ?: com.papo.sdk.generated.searchUnicodeEmoji(query, limit)
    }

    private var expressionLibrary by
        mutableStateOf<com.papo.sdk.generated.FfiExpressionLibrary?>(null)
    private val expressionObservation by lazy {
        start(
            sdkObservation(
                open = { session.observeExpressions() },
                initial = { it.snapshot() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        ) { update ->
            if (update is com.papo.sdk.generated.FfiExpressionUpdate.Reset)
                expressionLibrary = update.value
        }
    }

    /**
     * The reactions a message's sheet offers first: the SDK's pick from this account's emoji use
     * and favourites; empty until the catalog arrives.
     */
    fun quickReactions(count: Int): List<FfiReactionEmoji> {
        emojiObservation
        expressionObservation
        val usage = expressionLibrary?.emojiUsage.orEmpty()
        return emojiSearcher
            ?.let { runCatching { it.quickReactions(usage, count.toUInt()) }.getOrNull() }
            .orEmpty()
    }

    /**
     * The SDK's ranking of this account's most used emoji, with its defaults while there is none.
     */
    fun frequentEmoji(count: Int): List<FfiReactionEmoji> {
        emojiObservation
        expressionObservation
        val usage = expressionLibrary?.emojiUsage.orEmpty()
        return emojiSearcher
            ?.let { runCatching { it.frequent(usage, count.toUInt()) }.getOrNull() }
            .orEmpty()
    }

    /** This account's favourite server stickers, by emoji id, in the library's order. */
    val favoriteStickers: List<String>
        get() {
            expressionObservation
            return expressionLibrary?.favorites.orEmpty().mapNotNull {
                (it.id as? com.papo.sdk.generated.FfiExpressionId.Sticker)?.id
            }
        }

    /**
     * This account's favourite GIFs, newest first, from the SDK's expression library: the
     * provider's and the copies it owns of GIFs saved from messages.
     */
    val favoriteGifs: List<PickedGif>
        get() {
            expressionObservation
            return expressionLibrary?.favorites.orEmpty().mapNotNull(::pickedGif)
        }

    /** The GIFs this account sent lately, from the SDK's expression library. */
    val recentGifs: List<PickedGif>
        get() {
            expressionObservation
            return expressionLibrary?.recents.orEmpty().mapNotNull(::pickedGif)
        }

    /** One of this server's custom emoji, from the SDK catalog; null while unknown. */
    fun customEmoji(id: String): FfiCustomEmoji? {
        emojiObservation
        return emojiCatalog[id]
    }

    /** A custom emoji's picture through its SDK media source. */
    fun emojiImage(emoji: FfiCustomEmoji): CachedImage =
        CachedImage("${account.serverId}/${account.userId}/emoji/${emoji.id}/${emoji.createdAt}") {
            session.imageBytes(emoji.source)
        }

    private var activityImage by mutableStateOf<com.papo.sdk.generated.FfiActivitySnapshot?>(null)
    private val activityObservation by lazy {
        start(
            sdkObservation(
                open = { session.observeActivity() },
                initial = { it.snapshot() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        ) {
            activityImage = it
        }
    }

    /** Who is typing in a channel now, by shown name, as the SDK's live activity reports it. */
    fun typingNames(channelId: String): List<String> {
        activityObservation
        // Typing rows are complete in every view; no people are asked for here.
        val view = activityImage?.let { runCatching { it.view(emptyList()) }.getOrNull() }
        val channel = view?.typing?.firstOrNull { it.channelId == channelId } ?: return emptyList()
        return channel.people
            .filter { it.userId != account.userId }
            .map { memberName(it.userId) ?: ui(R.string.someone) }
    }

    // The roster keeps banned people, so their messages and audit lines still name them.
    private val memberIndex by derivedStateOf { roster.associateBy { it.id } }

    /** A person's shown name (nickname, else username); null when the roster has no such person. */
    fun memberName(userId: String): String? = memberIndex[userId]?.name

    /**
     * A person's roster row, for name colour and roles; null when the roster has no such person.
     */
    fun member(userId: String) = memberIndex[userId]

    /** Whether this account may mention everyone; false while unknown. */
    val everyoneMessage: Boolean
        get() {
            capabilityObservation
            return (capabilityImage?.global
                    as? com.papo.sdk.generated.FfiGlobalPermissionsState.Available)
                ?.value
                ?.everyoneMessage == true
        }

    // Avatars: a picture that failed to load is not asked for again until the SDK says the
    // picture changed; a change also gives the new picture a new cache identity.
    private val avatarRevisions = mutableStateMapOf<String, Int>()
    private val missingAvatars = mutableStateMapOf<String, Boolean>()
    private val mediaObservation by lazy {
        start(
            sdkObservation(
                open = { session.subscribeMediaChanges() },
                next = { it.next() },
                cancel = { it.cancel() },
            )
        ) { change ->
            when (change) {
                is FfiMediaChange.Source ->
                    change.source.avatarKey()?.let { key ->
                        missingAvatars.remove(key)
                        avatarRevisions[key] = (avatarRevisions[key] ?: 0) + 1
                    }
                is FfiMediaChange.Reset -> {
                    missingAvatars.clear()
                    avatarRevisions.keys.toList().forEach {
                        avatarRevisions[it] = (avatarRevisions[it] ?: 0) + 1
                    }
                }
                else -> {}
            }
        }
    }

    /** A person's avatar picture, or null when they have none (the letter tile shows). */
    fun avatar(userId: String): CachedImage? = picture(FfiMediaSource.UserAvatar(userId))

    /** A webhook's (or relayed author's) avatar picture, or null when it has none. */
    fun webhookAvatar(webhookId: String): CachedImage? =
        picture(FfiMediaSource.WebhookAvatar(webhookId))

    private fun picture(source: FfiMediaSource): CachedImage? {
        mediaObservation
        val key = source.avatarKey() ?: return null
        if (missingAvatars[key] == true) return null
        val revision = avatarRevisions[key] ?: 0
        return CachedImage("${account.serverId}/${account.userId}/$key/$revision") {
            try {
                session.imageBytes(source)
            } catch (failure: Exception) {
                if (failure !is kotlin.coroutines.cancellation.CancellationException)
                    missingAvatars[key] = true
                throw failure
            }
        }
    }

    private fun <Event> start(flow: Flow<Event>, apply: (Event) -> Unit) {
        if (closed) return
        collections +=
            flow.collectWhileActive(owner, onFailure = { ended = true }) { event ->
                if (!closed) apply(event)
            }
    }

    override fun close() {
        if (closed) return
        closed = true
        work.coroutineContext[Job]?.cancel()
        collections.forEach { it.cancel() }
        collections.clear()
        // Only states that were started exist; reading an unstarted one would start it.
        if (channelsStart.isInitialized()) channelsStart.value.close()
        if (directsStart.isInitialized()) directsStart.value.close()
        if (membersStart.isInitialized()) membersStart.value.close()
        if (profilesStart.isInitialized()) profilesStart.value.close()
        if (blocksStart.isInitialized()) blocksStart.value.close()
        if (rosterStart.isInitialized()) rosterStart.value.close()
        if (rolesStart.isInitialized()) rolesStart.value.close()
        if (phoneNotifications.isInitialized()) phoneNotifications.value.release()
    }
}

/** The account whose screens are showing, for components that need its pictures or facts. */
internal val LocalAccountScope = compositionLocalOf<AccountScope?> { null }

/** Every listed member, whichever presence group the SDK put them in. */
internal val MemberGroupState.everyone
    get() = unsorted.items + online.items + offline.items

/**
 * One scope per signed-in account, following the SDK's session map as desktop's session tasks do:
 * after each change a closed session is dropped and the account's current session, when it has one,
 * is opened. So an account signed in again after its session ended gets a new scope. A scope whose
 * account is no longer listed, or whose session ended, is closed; the others keep their
 * observations.
 */
@Composable
internal fun rememberAccountScopes(
    client: com.papo.sdk.generated.FfiClient,
    accounts: List<FfiAccountId>,
): Map<FfiAccountId, AccountScope> {
    val owner = LocalLifecycleOwner.current
    val sessions by
        androidx.compose.runtime.produceState(
            emptyMap<FfiAccountId, FfiSession>(),
            client,
            accounts,
        ) {
            val changes = client.observeSessionChanges()
            try {
                do {
                    val open = value.filter { (account, session) ->
                        account in accounts && !session.isClosed()
                    }
                    val opened =
                        accounts
                            .filter { it !in open }
                            .mapNotNull { account ->
                                // No current session yet (restoring, signed out): the next change
                                // says when to look again.
                                runCatching { client.session(account) }
                                    .getOrNull()
                                    ?.let { account to it }
                            }
                    value = open + opened
                } while (changes.nextOrEnd())
            } finally {
                changes.cancel()
            }
        }
    val scopes = remember(owner) { mutableMapOf<FfiSession, AccountScope>() }
    val current = sessions.mapValues { (_, session) ->
        scopes.getOrPut(session) { AccountScope(session, owner) }
    }
    val retired = scopes.filterKeys { it !in sessions.values }
    androidx.compose.runtime.SideEffect {
        retired.forEach { (session, scope) ->
            scope.close()
            scopes.remove(session)
        }
    }
    DisposableEffect(owner) {
        onDispose {
            scopes.values.forEach { it.close() }
            scopes.clear()
        }
    }
    return current
}

private fun FfiMediaSource.avatarKey(): String? =
    when (this) {
        is FfiMediaSource.UserAvatar -> "avatar/$user"
        is FfiMediaSource.WebhookAvatar -> "webhook-avatar/$webhook"
        else -> null
    }

/** The next session-map wakeup; a failed pull ends the watch like a closed client does. */
internal suspend fun com.papo.sdk.generated.FfiSessionChanges.nextOrEnd(): Boolean =
    try {
        next()
    } catch (cancellation: kotlin.coroutines.cancellation.CancellationException) {
        throw cancellation
    } catch (_: Exception) {
        false
    }
