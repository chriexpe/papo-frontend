package io.github.chriexpe.papo.compose

import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import com.papo.sdk.generated.*

internal fun emptySdkEmbed() =
    FfiEmbedInput(null, null, null, null, null, null, null, null, null, null, null)

/** Android form fields only: no wire JSON, source transformation or SDK draft persistence. */
internal val SdkEmbedDraftSaver: Saver<List<FfiEmbedInput>, Any> =
    listSaver(save = { saveSdkEmbedFields(it) }, restore = { restoreSdkEmbedFields(it) })

internal fun saveSdkEmbedFields(drafts: List<FfiEmbedInput>): List<Any?> = drafts.map { draft ->
    arrayListOf(
        draft.title,
        draft.description,
        draft.url,
        draft.color,
        draft.siteName,
        draft.author?.let { arrayListOf(it.name, it.url, it.iconUrl) },
        draft.footer?.let { arrayListOf(it.text) },
        draft.thumbnail.savedFields(),
        draft.image.savedFields(),
        draft.video.savedFields(),
        draft.fields?.mapTo(ArrayList()) { arrayListOf(it.name, it.value, it.inline) },
    )
}

internal fun restoreSdkEmbedFields(saved: List<Any?>): List<FfiEmbedInput> = saved.map { value ->
    val row = value as List<*>
    require(row.size == 11)
    FfiEmbedInput(
        title = row[0] as String?,
        description = row[1] as String?,
        url = row[2] as String?,
        color = row[3] as String?,
        siteName = row[4] as String?,
        author =
            (row[5] as List<*>?)?.let {
                FfiEmbedAuthorInput(it[0] as String?, it[1] as String?, it[2] as String?)
            },
        footer = (row[6] as List<*>?)?.let { FfiEmbedFooterInput(it[0] as String?) },
        thumbnail = restoreMediaFields(row[7]),
        image = restoreMediaFields(row[8]),
        video = restoreMediaFields(row[9]),
        fields =
            (row[10] as List<*>?)?.map { entry ->
                val field = entry as List<*>
                FfiEmbedFieldInput(field[0] as String, field[1] as String, field[2] as Boolean?)
            },
    )
}

private fun FfiEmbedMediaInput?.savedFields(): ArrayList<String?>? =
    this?.let { arrayListOf(it.url, it.attachmentName, it.mimeType) }

private fun restoreMediaFields(value: Any?): FfiEmbedMediaInput? =
    (value as List<*>?)?.let {
        FfiEmbedMediaInput(it[0] as String?, it[1] as String?, it[2] as String?)
    }
