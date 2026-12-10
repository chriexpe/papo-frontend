package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.*
import java.time.Instant
import java.time.ZoneId

/** Original Android demo script. These identities are local data, never an SDK account. */
internal data class ExploreChannel(
    val key: String,
    val number: Int,
    val name: String,
    val topic: String = "",
    val category: Boolean = false,
    val voice: Boolean = false,
    val direct: Boolean = false,
) {
    val id: String
        get() = exploreId(200 + number)
}

internal data class ExplorePerson(
    val number: Int,
    val name: String,
    val portrait: Boolean = false,
) {
    val id: String
        get() = exploreId(number)
}

internal data class ExploreLine(
    val author: Int,
    val text: String,
    val reply: String? = null,
    val external: FfiExternalAuthor? = null,
    val attachments: List<FfiLocalSampleAttachment> = emptyList(),
    val embeds: List<FfiEmbed> = emptyList(),
)

internal val explorePeople =
    listOf(
        ExplorePerson(1, "Christian"),
        ExplorePerson(2, "Ana", true),
        ExplorePerson(3, "Bruno"),
        ExplorePerson(4, "Dora"),
    )

internal val exploreChannels =
    listOf(
        ExploreChannel("general", 0, "geral", "A little bit of everything."),
        ExploreChannel("projects", 1, "Projetos", category = true),
        ExploreChannel("design", 2, "design", "Small details, better experiences."),
        ExploreChannel("dev", 3, "dev", "What are you building?"),
        ExploreChannel("music", 4, "música", "Something worth listening to."),
        ExploreChannel("media", 5, "mídia", "Photos, GIFs, video and rich cards."),
        ExploreChannel("voice-lounge", 6, "Lounge", "A place to catch up.", voice = true),
        ExploreChannel("voice-studio", 7, "Studio", "Build something together.", voice = true),
        ExploreChannel("dm-ana", 8, "Ana", direct = true),
    )

/** Fixed sample UUIDs replace the former demo-only string keys; no registry identity is created. */
internal fun exploreId(number: Int): String =
    "7061706f-0000-4000-8000-${number.toString(16).padStart(12, '0')}"

internal fun exploreMessageId(channel: ExploreChannel, offset: Int): String =
    exploreId(1000 + channel.number * 100 + offset)

internal fun exploreRows(channel: ExploreChannel, nowMs: Long): List<FfiLocalSampleItem> {
    val zone = ZoneId.systemDefault()
    return localSampleRows(
        exploreScript(channel.key).mapIndexed { index, line ->
            val at = Instant.ofEpochMilli(nowMs - (12 - index) * 60_000L)
            FfiLocalSampleLine(
                id = exploreMessageId(channel, index),
                channelId = channel.id,
                authorId = exploreId(line.author),
                externalAuthor = line.external,
                content = line.text,
                createdAt = at.toString(),
                day = at.atZone(zone).toLocalDate().toEpochDay(),
                reply = line.reply?.let { FfiLocalSampleReply.To(it) } ?: FfiLocalSampleReply.None,
                attachments = line.attachments,
                embeds = line.embeds,
            )
        }
    )
}

private fun exploreScript(channel: String): List<ExploreLine> =
    when (channel) {
        "general" ->
            listOf(
                ExploreLine(2, "bom dia! ☀️", exploreId(900)),
                ExploreLine(3, "bom dia! como ficou a versão nova do Papo?"),
                ExploreLine(
                    1,
                    "agora tem uma casa no Android também :)\nteclado nativo, e as pastilhas de sempre.",
                ),
                ExploreLine(4, "o detalhe do vidro faz toda a diferença"),
                ExploreLine(2, "sim! mas a conversa tem que continuar sendo o centro de tudo."),
                ExploreLine(3, "e o rascunho fica salvo quando troca de canal?"),
                ExploreLine(1, "fica sim. pode escrever, sair e voltar.", exploreId(1005)),
                ExploreLine(
                    2,
                    "boa. vou testar com uma mensagem maior, emoji e umas quebras de linha.\n\nàs vezes o básico é o que mais importa 🌱",
                ),
                ExploreLine(4, "deixei as ideias no #design. depois deem uma olhada!"),
                ExploreLine(2, "o que vocês estão construindo hoje?"),
            )
        "design" ->
            listOf(
                ExploreLine(
                    4,
                    "uma ideia: controles flutuantes, conteúdo livre. o vidro só onde ajuda.",
                    external =
                        FfiExternalAuthor(
                            "Wormhole",
                            "remote-ari",
                            "Ari",
                            "file:///android_asset/demo/portrait.png",
                            "https://example.test/ari",
                        ),
                ),
                ExploreLine(2, "e nada de uma cor diferente pra cada aviso 🙏"),
            )
        "dev" ->
            listOf(
                ExploreLine(
                    3,
                    "papo-core continua cuidando da sessão, cache e sincronização. a interface agora é Compose.",
                )
            )
        "music" -> listOf(ExploreLine(2, "trilha sonora do dia? 🎧"))
        "voice-lounge" -> listOf(ExploreLine(2, "Podemos conversar por aqui também 👋"))
        "voice-studio" -> listOf(ExploreLine(3, "Ideias para a próxima versão?"))
        "dm-ana" -> listOf(ExploreLine(2, "oi! bem-vindo ao Papo 👋"))
        "media" -> exploreMediaScript()
        else -> emptyList()
    }

/** These handles belong only to this sample composition, including its held reply wrappers. */
internal fun closeExploreRows(rows: List<FfiLocalSampleItem>) {
    rows.filterIsInstance<FfiLocalSampleItem.Message>().forEach { item ->
        (item.reply as? FfiReplyOriginal.Held)?.let {
            it.content.close()
            it.message.close()
        }
        item.content.close()
        item.message.close()
    }
}
