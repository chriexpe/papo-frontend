package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiAuditChange
import com.papo.sdk.generated.FfiAuditDeed
import com.papo.sdk.generated.FfiAuditEvent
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

    private fun event(deed: FfiAuditDeed, target: String? = null, channel: String? = null) =
        FfiAuditEvent(null, null, "tomas", target, channel, deed, null, false)

    private val names =
        AuditNames(
            person = { mapOf("u4" to "Rafa")[it] },
            byUsername = { mapOf("tomas" to "Tomás")[it] },
            channel = { mapOf("c7" to "general")[it] },
            role = { mapOf("r3" to "Mods")[it] },
        )

    // The templates by resource, in the English catalog's words (desktop's).
    private val catalog =
        AuditCatalog(
            template = { id ->
                mapOf(
                        R.string.audit_message_deleted to
                            "{{actor}} deleted a message in {{channel}}",
                        R.string.audit_role_given to "{{actor}} gave {{role}} to {{target}}",
                        R.string.audit_channel_deleted to "{{actor}} deleted {{channel}}",
                    )
                    .getValue(id)
            },
            someone = "Someone",
            someoneElse = "someone",
            aChannel = "a channel",
            aRole = "a role",
            aFile = "a file",
            something = "something",
        )

    @Test
    fun people_and_channels_become_pieces_between_the_words() {
        val deleted = event(FfiAuditDeed.Message(FfiAuditChange.DELETED, false), channel = "c7")

        assertEquals(
            listOf(
                AuditPiece.Person("Tomás"),
                AuditPiece.Text(" deleted a message in "),
                AuditPiece.Channel("#general"),
            ),
            auditSentence(deleted, names, catalog),
        )
    }

    @Test
    fun a_role_given_names_the_role_and_the_person() {
        val pieces =
            auditSentence(event(FfiAuditDeed.RoleMember("r3", true), target = "u4"), names, catalog)

        assertEquals(AuditPiece.Name("Mods"), pieces[2])
        assertEquals(AuditPiece.Person("Rafa"), pieces[4])
    }

    @Test
    fun a_person_who_left_reads_as_someone() {
        val pieces =
            auditSentence(
                event(FfiAuditDeed.RoleMember("r3", true), target = "gone"),
                names,
                catalog,
            )

        assertEquals(AuditPiece.Text("someone"), pieces[4])
    }

    @Test
    fun a_deleted_channel_is_named_from_the_deed_or_read_plainly() {
        val named =
            auditSentence(
                event(FfiAuditDeed.Channel(FfiAuditChange.DELETED, "old")),
                names,
                catalog,
            )
        val unnamed =
            auditSentence(event(FfiAuditDeed.Channel(FfiAuditChange.DELETED, null)), names, catalog)

        assertEquals(AuditPiece.Channel("#old"), named.last())
        assertEquals(AuditPiece.Text("a channel"), unnamed.last())
    }
}
