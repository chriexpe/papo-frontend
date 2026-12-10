package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.*
import org.junit.Assert.*
import org.junit.Test

class SdkContentPresentationTest {
    @Test
    fun messageClockUsesTheDeviceZoneForTheSameBackendInstant() {
        val zone = java.time.ZoneId.of("America/Sao_Paulo")
        assertEquals("12:40", sdkMessageTime("2026-12-09T15:40:00Z", java.util.Locale.US, zone))
        assertEquals(
            "12:40",
            sdkMessageTime("2026-12-09T19:40:00+04:00", java.util.Locale.US, zone),
        )
        assertEquals("", sdkMessageTime("unknown", java.util.Locale.US, zone))
    }

    @Test
    fun linkMenusKeepAdmittedLabelsButExcludeLiteralCodeAndConcealedSpoilers() {
        val link =
            FfiInline.Text("named", FfiTextStyle(false, false, false), "https://example.test/named")
        val hidden =
            FfiInline.Text(
                "hidden",
                FfiTextStyle(false, false, false),
                "https://example.test/hidden",
            )
        val blocks =
            listOf(
                FfiBlock.Paragraph(
                    listOf(
                        link,
                        FfiInline.Code("https://example.test/code"),
                        FfiInline.Spoiler(listOf(hidden)),
                        link,
                    )
                )
            )
        assertEquals(listOf("https://example.test/named"), sdkMessageLinks(blocks))
    }

    @Test
    fun unrelatedSourceUpdatesKeepAViewerButRemovalReplacementAndNewConcealmentCloseIt() {
        val original =
            SdkMessageMediaItem(
                FfiMediaSource.EmbedImage("embed", "revision"),
                FfiAttachmentKind.IMAGE,
                "original",
            )
        assertTrue(viewerSourceRetained(original, listOf(original.copy(title = "edited caption"))))
        assertFalse(viewerSourceRetained(original, emptyList()))
        assertFalse(
            viewerSourceRetained(
                original,
                listOf(original.copy(source = FfiMediaSource.EmbedImage("embed", "replacement"))),
            )
        )
        assertFalse(
            viewerSourceRetained(original, listOf(original.copy(kind = FfiAttachmentKind.VIDEO)))
        )
        assertFalse(viewerSourceRetained(original, listOf(original.copy(hidden = true))))
        assertFalse(viewerSourceRetained(original, listOf(original.copy(blocked = true))))
    }
}
