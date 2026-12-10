package io.github.chriexpe.papo.compose

import org.junit.Assert.*
import org.junit.Test

class AccountAppearanceTest {
    @Test
    fun typography_and_spacing_keep_the_accepted_baseline_and_accessible_labels() {
        assertEquals(14f, messageTypography(AccountFontSize.Small).bodyLarge.fontSize.value, .001f)
        assertEquals(16f, messageTypography(AccountFontSize.Normal).bodyLarge.fontSize.value, .001f)
        assertEquals(20f, messageTypography(AccountFontSize.Large).bodyLarge.fontSize.value, .001f)
        assertTrue(messageTypography(AccountFontSize.Small).labelSmall.fontSize.value >= 11f)
        val choices = MessageDensity.entries.map { MessageAppearance(density = it) }
        assertTrue(choices[0].lineHeight < choices[1].lineHeight)
        assertTrue(choices[1].lineHeight < choices[2].lineHeight)
        assertTrue(choices[0].continuationGap < choices[1].continuationGap)
        assertTrue(choices[1].continuationGap < choices[2].continuationGap)
    }
}
