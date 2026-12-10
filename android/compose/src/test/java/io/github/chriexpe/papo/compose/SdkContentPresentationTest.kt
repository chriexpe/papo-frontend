package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.*
import org.junit.Assert.*
import org.junit.Test

class SdkContentPresentationTest {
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
}
