package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.*

/** Original Android bundled media examples; every image/player reads a fixed native asset. */
internal fun exploreMediaScript(): List<ExploreLine> =
    listOf(
        ExploreLine(
            2,
            "Uma imagem, sem sair da conversa.",
            attachments =
                listOf(
                    exploreAttachment(
                        3000,
                        "image/png",
                        "landscape.png",
                        512,
                        288,
                        sizeBytes = 12000,
                        moderation = "pending",
                    )
                ),
        ),
        ExploreLine(
            4,
            "E uma foto em pé.",
            attachments = listOf(exploreAttachment(3001, "image/png", "portrait.png", 288, 512)),
        ),
        ExploreLine(
            2,
            "GIFs também se mexem 🙂",
            attachments = listOf(exploreAttachment(3002, "image/gif", "animation.gif", 128, 85)),
        ),
        ExploreLine(
            4,
            "Vídeo com controles nativos.",
            attachments =
                listOf(
                    exploreAttachment(
                        3003,
                        "video/mp4",
                        "clip.mp4",
                        512,
                        288,
                        width = 640,
                        height = 360,
                        poster = exploreId(3010),
                    )
                ),
        ),
        ExploreLine(
            2,
            "Um trecho de áudio.",
            attachments = listOf(exploreAttachment(3004, "video/mp4", "voice-note.m4a")),
        ),
        ExploreLine(
            4,
            "Arquivos continuam sendo arquivos.",
            attachments =
                listOf(exploreAttachment(3005, "text/plain", "notes.txt", sizeBytes = 64)),
        ),
        ExploreLine(
            2,
            "Um card personalizado, com os campos na ordem do servidor.",
            embeds =
                listOf(
                    exploreEmbed(
                        3100,
                        sourceType = "custom",
                        title = "A place for your people",
                        description = "Rich cards keep their author, fields, footer and image.",
                        siteName = "Papo",
                        color = "#0A84FF",
                        url = "https://github.com/chriexpe/papo-frontend",
                        author = FfiEmbedAuthor("Papo", null, exploreEmbedMedia("image/png")),
                        image = exploreEmbedMedia("image/png", 960, 540),
                        fields =
                            listOf(
                                FfiEmbedField(2, "Platform", "Android", true),
                                FfiEmbedField(1, "Built with", "Compose + Rust", true),
                            ),
                        footer = FfiEmbedFooter("Made for good conversations", null),
                    )
                ),
        ),
        ExploreLine(
            4,
            "As dimensões chegam antes dos pixels.\nhttps://cdn.example.test/portrait.png?sig=fixture\nhttps://example.test/more",
            embeds =
                listOf(
                    exploreEmbed(
                        3101,
                        url = "https://cdn.example.test/portrait.png?sig=fixture",
                        title = "Portrait preview",
                        image = exploreEmbedMedia("image/png", 540, 960),
                    )
                ),
        ),
        ExploreLine(
            2,
            "Um GIF do resolvedor de embeds.\nhttps://cdn.example.test/animation.gif",
            embeds =
                listOf(
                    exploreEmbed(
                        3102,
                        url = "https://cdn.example.test/animation.gif",
                        sourceType = "link",
                        fetchMethod = "gif",
                        siteName = "GIF preview",
                        title = "A little motion",
                        image = exploreEmbedMedia("image/gif", 480, 320),
                    )
                ),
        ),
        ExploreLine(
            4,
            "Vídeo de embed usa o relay autenticado.\nhttps://example.invalid/clip.mp4",
            embeds =
                listOf(
                    exploreEmbed(
                        3103,
                        url = "https://example.invalid/clip.mp4",
                        title = "Video preview",
                        thumbnail = exploreEmbedMedia("image/png", 960, 540),
                        video =
                            exploreEmbedMedia(
                                "video/mp4",
                                1280,
                                720,
                                "https://example.invalid/clip.mp4",
                            ),
                    )
                ),
        ),
        ExploreLine(
            2,
            "Um player de provedor só abre quando você pede.",
            embeds =
                listOf(
                    exploreEmbed(
                        3104,
                        sourceType = "link",
                        siteName = "YouTube",
                        title = "YouTube preview",
                        url = "https://www.youtube.com/watch?v=jfKfPfyJRdk",
                        thumbnail = exploreEmbedMedia("image/png", 1280, 720),
                        video =
                            exploreEmbedMedia(
                                null,
                                1280,
                                720,
                                "https://www.youtube.com/embed/jfKfPfyJRdk",
                            ),
                    )
                ),
        ),
        ExploreLine(
            4,
            "Às vezes, o texto basta.",
            embeds =
                listOf(
                    exploreEmbed(
                        3105,
                        title = "Papo on GitHub",
                        description = "A simple link card without media.",
                        url = "https://github.com/chriexpe/papo-frontend",
                        siteName = "GitHub",
                    )
                ),
        ),
    )

private fun exploreAttachment(
    number: Int,
    mime: String,
    filename: String,
    thumbnailWidth: Long? = null,
    thumbnailHeight: Long? = null,
    width: Long? = null,
    height: Long? = null,
    poster: String? = null,
    sizeBytes: Long? = null,
    moderation: String = "clean",
) =
    FfiLocalSampleAttachment(
        exploreId(number),
        mime,
        filename,
        sizeBytes,
        width,
        height,
        poster,
        thumbnailWidth,
        thumbnailHeight,
        moderation,
    )

private fun exploreEmbedMedia(
    mime: String?,
    width: Long? = null,
    height: Long? = null,
    url: String? = null,
) = FfiEmbedMedia(url, mime, width, height, null)

private fun exploreEmbed(
    number: Int,
    sourceType: String? = null,
    fetchMethod: String? = null,
    siteName: String? = null,
    url: String? = null,
    title: String? = null,
    description: String? = null,
    color: String? = null,
    author: FfiEmbedAuthor? = null,
    thumbnail: FfiEmbedMedia? = null,
    image: FfiEmbedMedia? = null,
    video: FfiEmbedMedia? = null,
    footer: FfiEmbedFooter? = null,
    fields: List<FfiEmbedField>? = null,
) =
    FfiEmbed(
        id = exploreId(number),
        sourceType = sourceType,
        fetchMethod = fetchMethod,
        provider = null,
        siteName = siteName,
        url = url,
        title = title,
        description = description,
        color = color,
        author = author,
        thumbnail = thumbnail,
        image = image,
        video = video,
        footer = footer,
        fields = fields,
        embedUrl = null,
        createdAt = null,
        fetchedAt = null,
    )

/** Fixed Desktop-style bundled-byte lookup. It never treats a sample URL as a network source. */
internal fun exploreAsset(id: String): String? =
    when (id) {
        exploreId(3000),
        exploreId(3010),
        exploreId(3100),
        exploreId(3103),
        exploreId(3104) -> "demo/landscape.png"
        exploreId(3001),
        exploreId(3101) -> "demo/portrait.png"
        exploreId(3002),
        exploreId(3102) -> "demo/animation.gif"
        exploreId(3003) -> "demo/clip.mp4"
        exploreId(3004) -> "demo/voice-note.m4a"
        exploreId(3005) -> "demo/notes.txt"
        else -> null
    }
