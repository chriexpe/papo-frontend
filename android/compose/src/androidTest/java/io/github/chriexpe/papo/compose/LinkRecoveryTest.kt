package io.github.chriexpe.papo.compose

import android.content.res.Configuration
import android.os.LocaleList
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test

class LinkRecoveryTest {
    private val context
        get() = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun trustedDomainsAreCanonicalExactHostsAndPersistRevocation() {
        val storage = context.getSharedPreferences("link-test-${System.nanoTime()}", 0)
        val prefs = ClientPreferences(storage)
        try {
            assertTrue(prefs.boolean("confirm-external-links"))
            prefs.trust("HTTPS://Example.COM./")
            assertEquals(setOf("example.com"), prefs.trustedDomains)
            assertFalse("sub.example.com" in prefs.trustedDomains)
            assertFalse("example.com.evil.test" in prefs.trustedDomains)
            assertEquals("xn--bcher-kva.example", trustedDomain("bücher.example"))
            for (raw in
                listOf(
                    "https://a@evil.test",
                    "https://example.com/path",
                    "example.com?x=1",
                    "example.com#x",
                    "not a domain",
                    "javascript:alert(1)",
                )) assertNull(raw, trustedDomain(raw))
            val reopened = ClientPreferences(storage)
            try {
                assertEquals(prefs.trustedDomains, reopened.trustedDomains)
                reopened.untrust("example.com")
                assertTrue(reopened.trustedDomains.isEmpty())
            } finally {
                reopened.close()
            }
        } finally {
            prefs.close()
            storage.edit().clear().commit()
        }
    }

    @Test
    fun englishAndPortugueseResourcesIncludePluralAndAccessibilityWording() {
        fun resources(tag: String) =
            context
                .createConfigurationContext(
                    Configuration(context.resources.configuration).apply {
                        setLocales(LocaleList.forLanguageTags(tag))
                    }
                )
                .resources
        val english = resources("en")
        val portuguese = resources("pt-BR")
        assertEquals("Search settings", english.getString(R.string.search_settings))
        assertEquals("Buscar nos ajustes", portuguese.getString(R.string.search_settings))
        assertEquals("Open external link?", english.getString(R.string.open_external_link))
        assertEquals("Abrir link externo?", portuguese.getString(R.string.open_external_link))
        assertEquals("Enviar mensagem", portuguese.getString(R.string.send_message))
        assertEquals("1 pessoa", portuguese.getQuantityString(R.plurals.people_count, 1, 1))
        assertEquals("2 pessoas", portuguese.getQuantityString(R.plurals.people_count, 2, 2))
        assertEquals("Expanded", english.getString(R.string.expanded))
        assertEquals("Recolhido", portuguese.getString(R.string.collapsed))
        assertEquals("1 cargo", portuguese.getQuantityString(R.plurals.role_count, 1, 1))
        assertEquals("2 cargos", portuguese.getQuantityString(R.plurals.role_count, 2, 2))
        assertEquals("0 new messages", english.getQuantityString(R.plurals.new_message_count, 0, 0))
    }
}
