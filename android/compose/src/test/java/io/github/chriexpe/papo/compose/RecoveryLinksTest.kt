package io.github.chriexpe.papo.compose

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class RecoveryLinksTest {
    @Test
    fun readsBothSupportedLinksAndTheirServerHint() {
        for (raw in
            listOf(
                "https://papo.cyberasilo.online/passwordchange/ab_CD-12",
                "papo-reset://passwordchange/ab_CD-12",
            )) {
            assertEquals(RecoveryLink("ab_CD-12", null), readRecoveryLink(raw))
            assertEquals(
                RecoveryLink("ab_CD-12", "https://EXAMPLE.org/"),
                readRecoveryLink("$raw?server=https%3A%2F%2FEXAMPLE.org%2F"),
            )
        }
    }

    @Test
    fun rejectsAmbiguousAndForeignLinks() {
        for (raw in
            listOf(
                "",
                "https://evil.org/passwordchange/abc",
                "https://papo.cyberasilo.online.evil.org/passwordchange/abc",
                "https://u@papo.cyberasilo.online/passwordchange/abc",
                "https://papo.cyberasilo.online:444/passwordchange/abc",
                "papo-reset://passwordchange/",
                "papo-reset://passwordchange/a/b",
                "papo-reset://passwordchange/abc%2Fdef",
                "papo-reset://passwordchange/abc?server=https://a&server=https://b",
                "papo-reset://passwordchange/abc?server=https://u:p@a",
                "papo-reset://passwordchange/abc#hidden",
            )) assertNull(raw, readRecoveryLink(raw))
    }

    @Test
    fun aBareHostGetsHttpsAndAnyTypedSchemeIsKept() {
        assertEquals("https://chat.example.invalid", withDefaultScheme(" chat.example.invalid "))
        assertEquals("https://localhost:8080", withDefaultScheme("localhost:8080"))
        assertEquals("http://10.0.0.2:5000", withDefaultScheme("http://10.0.0.2:5000"))
        assertEquals("", withDefaultScheme("  "))
    }
}
