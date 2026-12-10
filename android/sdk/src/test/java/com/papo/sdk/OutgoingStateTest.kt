package com.papo.sdk

import com.papo.sdk.generated.*
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

class OutgoingStateTest {
    @Test
    fun uploadProgressKeepsRowIdentityAndUnknownOutcomePublishesOneNewContentStamp() {
        val account =
            FfiAccountId("0123456789abcdef0123456789abcdef", "00000000-0000-0000-0000-000000000001")
        val original =
            FfiOperation(
                id = "00000000-0000-0000-0000-000000000002",
                channelId = "00000000-0000-0000-0000-000000000003",
                kind =
                    FfiOperationKind.Message(
                        FfiOutgoingMessage(
                            "Hello",
                            null,
                            emptyList(),
                            emptyList(),
                            null,
                            emptyList(),
                        )
                    ),
                state = FfiOperationState.SENDING,
                attempts = 1u,
                dependsOn = null,
                failure = null,
                messageId = null,
                historyProjected = false,
                message = null,
                createdAtUs = 10L,
            )
        val state = OutgoingState()
        state.apply(
            OutgoingDelivery.Initial(
                FfiOutgoingSnapshot(account, 41uL, listOf(original), null, null)
            )
        )
        val progress = FfiUploadProgress(account, original.id, 32uL, 100uL, emptyList())
        state.apply(
            OutgoingDelivery.Change(FfiOutgoingUpdate(account, 46uL, emptyList(), progress, null))
        )
        assertSame(original, state.operations.items.single())
        assertSame(progress, state.uploadProgress)
        assertEquals(46uL, state.version)
        assertEquals(41uL, state.contentVersion)

        val unknown = original.copy(state = FfiOperationState.UNKNOWN)
        state.apply(
            OutgoingDelivery.Change(
                FfiOutgoingUpdate(
                    account,
                    49uL,
                    listOf(FfiOutgoingDiff.Set(0uL, unknown)),
                    null,
                    null,
                )
            )
        )
        assertSame(unknown, state.operations.items.single())
        assertEquals(FfiOperationState.UNKNOWN, state.operations.items.single().state)
        assertEquals(49uL, state.version)
        assertEquals(49uL, state.contentVersion)
        assertEquals(null, state.uploadProgress)
    }
}
