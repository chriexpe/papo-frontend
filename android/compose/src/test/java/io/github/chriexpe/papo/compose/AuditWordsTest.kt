package io.github.chriexpe.papo.compose

import org.junit.Assert.assertEquals
import org.junit.Test

class AuditWordsTest {
    @Test
    fun a_template_becomes_its_words_and_slots_in_order() {
        val pieces =
            fillAuditTemplate("{{actor}} gave {{role}} to {{target}}") { slot ->
                AuditPiece.Name(slot.uppercase())
            }

        assertEquals(
            listOf(
                AuditPiece.Name("ACTOR"),
                AuditPiece.Text(" gave "),
                AuditPiece.Name("ROLE"),
                AuditPiece.Text(" to "),
                AuditPiece.Name("TARGET"),
            ),
            pieces,
        )
    }

    @Test
    fun an_unclosed_slot_stays_text() {
        assertEquals(
            listOf(AuditPiece.Text("a "), AuditPiece.Name("X"), AuditPiece.Text(" {{broken")),
            fillAuditTemplate("a {{x}} {{broken") { AuditPiece.Name("X") },
        )
    }
}
