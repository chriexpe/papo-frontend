package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiLinkCardView
import org.junit.Assert.assertEquals
import org.junit.Test

class EmbedPresentationTest {
    private fun card(title: String, description: String, author: String? = null) =
        FfiLinkCardView(
            "embed",
            null,
            null,
            "x",
            author,
            title,
            description,
            emptyList(),
            null,
            null,
            null,
            null,
        )

    @Test
    fun socialTitlesKeepAuthorAndHandleSeparateFromCaptionAndStatistics() {
        val details =
            card("An author (@author)", "❤️ 5,530  💬 234\n\nA caption\nwith another line.")
                .presentation()
        assertEquals("An author", details.author)
        assertEquals("@author", details.handle)
        assertEquals("", details.title)
        assertEquals("A caption\nwith another line.", details.caption)
        assertEquals("❤️ 5,530  💬 234", details.statistics)
        val generic =
            card("Video (with context)", "A normal description", author = "An author")
                .presentation()
        assertEquals("An author", generic.author)
        assertEquals("Video (with context)", generic.title)
        assertEquals("", generic.handle)
        assertEquals("", generic.statistics)
        assertEquals("A normal description", generic.caption)
    }
}
