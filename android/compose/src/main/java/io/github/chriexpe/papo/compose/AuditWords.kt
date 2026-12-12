package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiAuditAccountPart
import com.papo.sdk.generated.FfiAuditChange
import com.papo.sdk.generated.FfiAuditDeed
import com.papo.sdk.generated.FfiAuditEvent

/** A piece of an audit sentence (desktop's `audit_words`). */
internal sealed interface AuditPiece {
    data class Text(val text: String) : AuditPiece

    /** A person, by the name the server shows. */
    data class Person(val name: String) : AuditPiece

    /** A channel, as `#name`. */
    data class Channel(val name: String) : AuditPiece

    /** A role, emoji, webhook or file name. */
    data class Name(val name: String) : AuditPiece
}

/** What a sentence names people, channels and roles by: the account's facts now. */
internal class AuditNames(
    val person: (userId: String) -> String?,
    val byUsername: (username: String) -> String?,
    val channel: (channelId: String) -> String?,
    val role: (roleId: String) -> String?,
)

/** The words a sentence is built from, so the building is testable without Android resources. */
internal class AuditCatalog(
    val template: (Int) -> String,
    val someone: String,
    val someoneElse: String,
    val aChannel: String,
    val aRole: String,
    val aFile: String,
    val something: String,
) {
    companion object {
        fun of() =
            AuditCatalog(
                template = { ui(it) },
                someone = ui(R.string.audit_someone),
                someoneElse = ui(R.string.audit_someone_else),
                aChannel = ui(R.string.audit_a_channel),
                aRole = ui(R.string.audit_a_role),
                aFile = ui(R.string.audit_a_file),
                something = ui(R.string.audit_something),
            )
    }
}

/** [event] as pieces of a sentence, in desktop's words. */
internal fun auditSentence(
    event: FfiAuditEvent,
    names: AuditNames,
    catalog: AuditCatalog,
): List<AuditPiece> {
    val (template, name) = auditTemplate(event.deed)
    return fillAuditTemplate(catalog.template(template)) { slot ->
        when (slot) {
            "actor" ->
                event.actor?.let { AuditPiece.Person(names.byUsername(it) ?: it) }
                    ?: AuditPiece.Text(catalog.someone)
            "target" ->
                event.target?.let { id -> names.person(id)?.let(AuditPiece::Person) }
                    ?: AuditPiece.Text(catalog.someoneElse)
            "channel" -> {
                val known = event.channel?.let(names.channel)
                val named =
                    known
                        ?: name.takeIf {
                            event.deed is FfiAuditDeed.Channel ||
                                event.deed is FfiAuditDeed.ChannelMoved
                        }
                named?.let { AuditPiece.Channel("#$it") } ?: AuditPiece.Text(catalog.aChannel)
            }
            "role" -> {
                val roleId =
                    when (val deed = event.deed) {
                        is FfiAuditDeed.RoleMember -> deed.role
                        is FfiAuditDeed.ChannelAccess -> deed.role
                        else -> null
                    }
                (roleId?.let(names.role) ?: name)?.let(AuditPiece::Name)
                    ?: AuditPiece.Text(catalog.aRole)
            }
            "file" -> name?.let(AuditPiece::Name) ?: AuditPiece.Text(catalog.aFile)
            else -> name?.let(AuditPiece::Name) ?: AuditPiece.Text(catalog.something)
        }
    }
}

/** The template [deed] reads as, and the name its `{{name}}`, `{{role}}` or `{{file}}` takes. */
private fun auditTemplate(deed: FfiAuditDeed): Pair<Int, String?> =
    when (deed) {
        is FfiAuditDeed.Message ->
            when (deed.change) {
                FfiAuditChange.CREATED ->
                    if (deed.byWebhook) R.string.audit_webhook_sent else R.string.audit_message_sent
                FfiAuditChange.UPDATED ->
                    if (deed.byWebhook) R.string.audit_webhook_edited
                    else R.string.audit_message_edited
                FfiAuditChange.DELETED ->
                    if (deed.byWebhook) R.string.audit_webhook_deleted
                    else R.string.audit_message_deleted
            } to null
        is FfiAuditDeed.Pin ->
            (if (deed.pinned) R.string.audit_pinned else R.string.audit_unpinned) to null
        is FfiAuditDeed.MessageBlocked -> R.string.audit_blocked to null
        is FfiAuditDeed.Upload -> R.string.audit_uploaded to deed.filename
        is FfiAuditDeed.Channel ->
            when (deed.change) {
                FfiAuditChange.CREATED -> R.string.audit_channel_created
                FfiAuditChange.UPDATED -> R.string.audit_channel_updated
                FfiAuditChange.DELETED -> R.string.audit_channel_deleted
            } to deed.name
        is FfiAuditDeed.ChannelMoved -> R.string.audit_channel_moved to deed.name
        is FfiAuditDeed.ChannelAccess ->
            (if (deed.removed) R.string.audit_access_removed else R.string.audit_access_given) to
                null
        is FfiAuditDeed.Role ->
            when (deed.change) {
                FfiAuditChange.CREATED -> R.string.audit_role_created
                FfiAuditChange.UPDATED -> R.string.audit_role_updated
                FfiAuditChange.DELETED -> R.string.audit_role_deleted
            } to deed.name
        is FfiAuditDeed.RoleMember ->
            (if (deed.given) R.string.audit_role_given else R.string.audit_role_taken) to null
        is FfiAuditDeed.Ban ->
            (if (deed.banned) R.string.audit_banned else R.string.audit_unbanned) to null
        is FfiAuditDeed.PasswordReset -> R.string.audit_password_reset to null
        is FfiAuditDeed.PasswordChanged -> R.string.audit_password_changed to null
        is FfiAuditDeed.Registered -> R.string.audit_registered to null
        is FfiAuditDeed.OwnAccount ->
            when (deed.part) {
                FfiAuditAccountPart.PROFILE -> R.string.audit_own_profile
                FfiAuditAccountPart.PHOTO -> R.string.audit_own_photo
                FfiAuditAccountPart.BANNER -> R.string.audit_own_banner
                FfiAuditAccountPart.STATUS -> R.string.audit_own_status
                else -> R.string.audit_own_settings
            } to null
        is FfiAuditDeed.ConnectionsDropped ->
            (if (deed.all) R.string.audit_connections_all else R.string.audit_connection_one) to
                null
        is FfiAuditDeed.Emoji ->
            when {
                deed.added -> R.string.audit_emoji_added to deed.name?.let { ":$it:" }
                deed.name != null -> R.string.audit_emoji_deleted to ":${deed.name}:"
                else -> R.string.audit_emoji_deleted_unnamed to null
            }
        is FfiAuditDeed.Server ->
            if (deed.created) R.string.audit_server_created to deed.name
            else R.string.audit_server_updated to null
        is FfiAuditDeed.Webhook ->
            when (deed.change) {
                FfiAuditChange.CREATED -> R.string.audit_webhook_made
                FfiAuditChange.UPDATED -> R.string.audit_webhook_changed
                FfiAuditChange.DELETED -> R.string.audit_webhook_revoked
            } to deed.name
        is FfiAuditDeed.Unknown -> R.string.audit_unknown to deed.action
        // A deed a later SDK adds: the words still say who acted.
        else -> R.string.audit_unknown to null
    }

/** [template] with each `{{slot}}` replaced by its piece and the words around it as text. */
internal fun fillAuditTemplate(template: String, piece: (String) -> AuditPiece): List<AuditPiece> {
    val pieces = mutableListOf<AuditPiece>()
    var rest = template
    while (true) {
        val open = rest.indexOf("{{")
        if (open < 0) break
        val close = rest.indexOf("}}", open)
        if (close < 0) break
        if (open > 0) pieces += AuditPiece.Text(rest.substring(0, open))
        pieces += piece(rest.substring(open + 2, close))
        rest = rest.substring(close + 2)
    }
    if (rest.isNotEmpty()) pieces += AuditPiece.Text(rest)
    return pieces
}
