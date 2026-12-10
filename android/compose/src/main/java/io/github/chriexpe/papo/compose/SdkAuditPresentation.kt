package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.*
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

/** Localized drawing text from the SDK's interpreted deed; no action-code parser lives here. */
internal fun FfiAuditEntry.auditDisplay(
    people: Map<String, FfiMemberItem>,
    channels: Map<String, FfiChannelItem>,
    roles: Map<String, FfiRoleLabel>,
    portuguese: Boolean,
): NativeAuditEntryDisplay {
    val deed = event.deed
    fun words(pt: String, en: String) = if (portuguese) pt else en
    fun retained(name: String): String? =
        metadata
            ?.firstOrNull { it.name == name }
            ?.value
            ?.let {
                auditText(it)?.takeIf(String::isNotEmpty)
            }
    val actor = event.actor?.takeIf(String::isNotEmpty) ?: words("Alguém", "Someone")
    val target =
        people[event.target]?.let { displayName(it.nickname, it.username) }
            ?: retained("author_username")
    val channelName =
        channels[event.channel]?.name
            ?: retained("channel_name")
            ?: when (deed) {
                is FfiAuditDeed.Channel -> deed.name
                is FfiAuditDeed.ChannelMoved -> deed.name
                else -> null
            }
    val named =
        retained("name")
            ?: retained("role_name")
            ?: when (deed) {
                is FfiAuditDeed.Role -> deed.name
                is FfiAuditDeed.RoleMember -> roles[deed.role]?.name
                is FfiAuditDeed.Emoji -> deed.name
                is FfiAuditDeed.Webhook -> deed.name
                else -> null
            }
    val parts = buildList {
        add(NativeAuditPartDisplay("person", actor))
        fun text(pt: String, en: String) {
            add(NativeAuditPartDisplay("text", words(pt, en)))
        }
        fun person(value: String?, pt: String, en: String) {
            if (value != null) add(NativeAuditPartDisplay("person", value)) else text(pt, en)
        }
        fun inChannel() {
            if (channelName != null) {
                text(" em ", " in ")
                add(NativeAuditPartDisplay("channel", "#$channelName"))
            }
        }
        fun channel() {
            if (channelName != null) add(NativeAuditPartDisplay("channel", "#$channelName"))
            else text("um canal", "a channel")
        }
        when (deed) {
            is FfiAuditDeed.Message -> {
                when (deed.change) {
                    FfiAuditChange.CREATED -> text(" enviou uma mensagem", " sent a message")
                    FfiAuditChange.UPDATED -> text(" editou uma mensagem", " edited a message")
                    FfiAuditChange.DELETED -> {
                        if (target != null) {
                            text(" apagou uma mensagem de ", " deleted a message by ")
                            person(target, "", "")
                        } else text(" apagou uma mensagem", " deleted a message")
                    }
                }
                inChannel()
            }
            is FfiAuditDeed.Pin -> {
                if (deed.pinned) text(" fixou uma mensagem", " pinned a message")
                else text(" desafixou uma mensagem", " unpinned a message")
                inChannel()
            }
            FfiAuditDeed.MessageBlocked -> {
                text(
                    " teve uma mensagem barrada pela moderação",
                    " had a message blocked by moderation",
                )
                inChannel()
            }
            is FfiAuditDeed.Upload -> {
                text(" enviou um arquivo", " uploaded a file")
                inChannel()
            }
            is FfiAuditDeed.Channel -> {
                when (deed.change) {
                    FfiAuditChange.CREATED -> text(" criou ", " created ")
                    FfiAuditChange.UPDATED -> text(" editou ", " edited ")
                    FfiAuditChange.DELETED -> text(" apagou ", " deleted ")
                }
                channel()
            }
            is FfiAuditDeed.ChannelMoved -> {
                text(" moveu ", " moved ")
                channel()
            }
            is FfiAuditDeed.ChannelAccess -> {
                text(" mudou as permissões de ", " changed the permissions of ")
                channel()
            }
            is FfiAuditDeed.Role -> {
                when (deed.change) {
                    FfiAuditChange.CREATED -> text(" criou o cargo ", " created the role ")
                    FfiAuditChange.UPDATED -> text(" editou o cargo ", " edited the role ")
                    FfiAuditChange.DELETED -> text(" apagou o cargo ", " deleted the role ")
                }
                person(
                    named,
                    if (deed.change == FfiAuditChange.CREATED) "novo" else "—",
                    if (deed.change == FfiAuditChange.CREATED) "new" else "—",
                )
            }
            is FfiAuditDeed.RoleMember -> {
                if (deed.given) text(" deu o cargo ", " gave the role ")
                else text(" tirou o cargo ", " removed the role ")
                person(named, "—", "—")
                if (deed.given) text(" a ", " to ") else text(" de ", " from ")
                person(target, "alguém", "someone")
            }
            is FfiAuditDeed.Ban -> {
                if (deed.banned) text(" baniu ", " banned ") else text(" desbaniu ", " unbanned ")
                person(target, "alguém", "someone")
            }
            FfiAuditDeed.PasswordReset -> {
                text(" redefiniu a senha de ", " reset the password of ")
                person(target, "alguém", "someone")
            }
            FfiAuditDeed.PasswordChanged -> text(" trocou a senha", " changed their password")
            FfiAuditDeed.Registered -> text(" entrou no servidor", " joined the server")
            is FfiAuditDeed.OwnAccount ->
                when (deed.part) {
                    FfiAuditAccountPart.PROFILE ->
                        text(" atualizou o perfil", " updated their profile")
                    FfiAuditAccountPart.PHOTO -> text(" trocou a foto", " changed their picture")
                    FfiAuditAccountPart.BANNER -> text(" trocou o banner", " changed their banner")
                    FfiAuditAccountPart.STATUS -> text(" mudou o status", " changed their status")
                    FfiAuditAccountPart.SETTINGS ->
                        text(" mudou os próprios ajustes", " changed their settings")
                }
            is FfiAuditDeed.ConnectionsDropped ->
                text(" derrubou uma conexão", " dropped a connection")
            is FfiAuditDeed.Emoji -> {
                if (deed.added) text(" adicionou a figurinha ", " added the sticker ")
                else text(" removeu a figurinha ", " removed the sticker ")
                person(named, if (deed.added) "nova" else "—", if (deed.added) "new" else "—")
            }
            is FfiAuditDeed.Server ->
                if (deed.created) text(" criou o servidor", " created the server")
                else text(" editou o servidor", " edited the server")
            is FfiAuditDeed.Webhook -> {
                when (deed.change) {
                    FfiAuditChange.CREATED -> text(" criou o webhook ", " created webhook ")
                    FfiAuditChange.UPDATED ->
                        text(
                            " atualizou a identidade do webhook ",
                            " updated the identity of webhook ",
                        )
                    FfiAuditChange.DELETED -> text(" revogou o webhook ", " revoked webhook ")
                }
                person(named, "—", "—")
                inChannel()
            }
            is FfiAuditDeed.Unknown -> text(" · ${deed.action}", " · ${deed.action}")
            FfiAuditDeed.Unsupported -> action?.let { text(" · $it", " · $it") }
        }
    }
    val at =
        event.atUs?.let {
            Instant.ofEpochSecond(
                    Math.floorDiv(it, 1_000_000L),
                    Math.floorMod(it, 1_000_000L) * 1_000L,
                )
                .atZone(ZoneId.systemDefault())
        }
    val day = at?.toLocalDate()
    val today = LocalDate.now(ZoneId.systemDefault())
    val label =
        when (day) {
            null -> words("Data desconhecida", "Unknown date")
            today -> words("Hoje", "Today")
            today.minusDays(1) -> words("Ontem", "Yesterday")
            else ->
                day.format(
                    DateTimeFormatter.ofPattern(
                        if (portuguese) "dd/MM/yyyy" else "MMM d, yyyy",
                        if (portuguese) Locale.forLanguageTag("pt") else Locale.ENGLISH,
                    )
                )
        }
    return NativeAuditEntryDisplay(
        id,
        id ?: this,
        when (deed) {
            is FfiAuditDeed.Channel,
            is FfiAuditDeed.ChannelMoved,
            is FfiAuditDeed.ChannelAccess -> NativeAuditIcon.CHANNEL
            is FfiAuditDeed.Role,
            is FfiAuditDeed.RoleMember -> NativeAuditIcon.ROLE
            is FfiAuditDeed.Ban,
            FfiAuditDeed.PasswordReset,
            FfiAuditDeed.PasswordChanged,
            FfiAuditDeed.Registered,
            is FfiAuditDeed.OwnAccount,
            is FfiAuditDeed.ConnectionsDropped -> NativeAuditIcon.PERSON
            is FfiAuditDeed.Emoji -> NativeAuditIcon.STICKER
            is FfiAuditDeed.Webhook -> NativeAuditIcon.WEBHOOK
            is FfiAuditDeed.Server -> NativeAuditIcon.SERVER
            else -> NativeAuditIcon.MESSAGE
        },
        parts,
        if ((deed as? FfiAuditDeed.Message)?.change == FfiAuditChange.DELETED)
            retained("content").orEmpty()
        else "",
        label,
        at?.format(DateTimeFormatter.ofPattern("HH:mm")).orEmpty(),
        event.removes ||
            (deed as? FfiAuditDeed.Ban)?.banned == true ||
            deed is FfiAuditDeed.ConnectionsDropped ||
            deed == FfiAuditDeed.MessageBlocked,
    )
}

private fun auditText(value: FfiAuditValue): String? =
    when (val view = value.view()) {
        is FfiAuditValueView.Text -> view.value
        is FfiAuditValueView.Array -> {
            view.values.forEach { it.close() }
            null
        }
        is FfiAuditValueView.Object -> {
            view.fields.forEach { it.value.close() }
            null
        }
        else -> null
    }
