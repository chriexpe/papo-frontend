package io.github.chriexpe.papo.compose

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.fail
import org.junit.Test

class RecoveryIntentTest {
    @Test
    fun bothSupportedEntryLinksPreserveTheTokenAndRequireExplicitServerConfirmation() {
        val legacy = parseRecoveryIntent("https://papo.cyberasilo.online/passwordchange/ab_CD-12")
        assertEquals("ab_CD-12", legacy.token)
        assertNull(legacy.serverHint)
        val scoped =
            parseRecoveryIntent(
                "papo-reset://passwordchange/ab_CD-12?server=https%3A%2F%2Fexample.invalid%2Fpapo"
            )
        assertEquals("ab_CD-12", scoped.token)
        assertEquals("https://example.invalid/papo", scoped.serverHint)
    }

    @Test
    fun foreignOriginsAmbiguousHintsAndEncodedTokenPathsAreRejectedBeforeSubmission() {
        for (link in
            listOf(
                "https://other.invalid/passwordchange/abc",
                "https://papo.cyberasilo.online.other.invalid/passwordchange/abc",
                "https://u@papo.cyberasilo.online/passwordchange/abc",
                "https://papo.cyberasilo.online:444/passwordchange/abc",
                "papo-reset://passwordchange:443/abc",
                "papo-reset://passwordchange/",
                "papo-reset://passwordchange/a/b",
                "papo-reset://passwordchange/abc%2Fdef",
                "papo-reset://passwordchange/abc#hidden",
                "papo-reset://passwordchange/abc?server=https://one.invalid&%73erver=https://two.invalid",
                "papo-reset://passwordchange/abc?server=",
            )) {
            try {
                parseRecoveryIntent(link)
                fail("Malformed recovery intent was accepted")
            } catch (_: RecoveryInputException) {}
        }
    }
}
