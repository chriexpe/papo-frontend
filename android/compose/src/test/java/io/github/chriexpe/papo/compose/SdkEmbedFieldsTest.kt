package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.*
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SdkEmbedFieldsTest {
    @Test
    fun recreationKeepsCardOrderTypedAttachmentReferencesAndEveryEditedField() {
        val card =
            FfiEmbedInput(
                title = "Title",
                description = "First line\nSecond line",
                url = "https://example.test/card",
                color = "#3478ab",
                siteName = "Site",
                author = FfiEmbedAuthorInput("Author", "https://example.test/author", null),
                footer = FfiEmbedFooterInput("Footer"),
                thumbnail = FfiEmbedMediaInput(null, "preview.png", null),
                image = FfiEmbedMediaInput("https://example.test/image", null, null),
                video = FfiEmbedMediaInput("https://example.test/video", null, "video/webm"),
                fields =
                    listOf(
                        FfiEmbedFieldInput("Name", "Value", true),
                        FfiEmbedFieldInput("Other", "", null),
                    ),
            )
        val drafts = listOf(card.copy(title = "First card"), card)
        assertEquals(drafts, restoreSdkEmbedFields(saveSdkEmbedFields(drafts)))
    }

    @Test
    fun recreatingAnExplicitlyEmptyReplacementDoesNotInventABlankCard() {
        assertTrue(restoreSdkEmbedFields(saveSdkEmbedFields(emptyList())).isEmpty())
    }
}
