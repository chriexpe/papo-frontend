package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiChannelDiff
import com.papo.sdk.generated.FfiChannelItem
import com.papo.sdk.generated.FfiChannelNotificationMode
import com.papo.sdk.generated.FfiChannelNotificationSetting
import com.papo.sdk.generated.FfiConnectionState
import com.papo.sdk.generated.FfiConnectionStatus
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiHistoryOrder
import com.papo.sdk.generated.FfiNotificationException
import com.papo.sdk.generated.FfiOperationException
import com.papo.sdk.generated.FfiOperationResult
import com.papo.sdk.generated.FfiOperationResultKind
import com.papo.sdk.generated.FfiOperationValue
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiReactionEmoji
import com.papo.sdk.generated.FfiReactorPage
import com.papo.sdk.generated.FfiRefreshFault
import com.papo.sdk.generated.FfiRefreshStatus
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.FfiTimeZone
import com.papo.sdk.generated.FfiTimelineConfig
import com.papo.sdk.generated.FfiTimelineItem
import com.papo.sdk.generated.FfiTimelineOpen
import com.papo.sdk.generated.FfiUpdateChannelRequest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Actual generated service consumers; fixed backend scripts never replace SDK result owners. */
@RunWith(AndroidJUnit4::class)
class ServiceBoundaryProofTest {
    @Test(timeout = 60000)
    fun acknowledgedMutationKeepsItsReceiptWhenTheIndependentRefreshFails() = runBlocking {
        withProductionProof {
            val server = FfiProofServer.PRIMARY
            val session = own(proof.login(server))
            val channel = proof.channelIds(server).first()
            awaitChannel(session, channel)
            // Online and a channel row do not finish the fixture's concurrent history work.
            // Settle that work before arming a one-shot route failure for this operation.
            val generation = awaitInitialHistoryCatchup(session, "receipt fixture setup")
            val prepared = session.currentProofConnection()
            val setup =
                "receipt fixture setup: prepared=$generation " +
                    "observed=${prepared.generation}/${prepared.state} " +
                    "current=${session.generation()}"
            assertEquals(setup, generation, prepared.generation)
            assertEquals(setup, generation, session.generation())
            assertTrue(setup, prepared.state is FfiConnectionState.Online)
            val operations = own(session.operations())
            assertEquals(0uL, proof.takeServiceRequestCounts(server).channelMutations)
            proof.failNextChannelRefresh(server)

            val result =
                operations.updateChannel(
                    channel,
                    FfiUpdateChannelRequest(name = "acknowledged-name", topic = null),
                )
            own(result.context)
            val observed = session.currentProofConnection()
            val outcome =
                "channel mutation receipt: prepared=$generation " +
                    "receipt=${result.context.generation()} current=${session.generation()} " +
                    "observed=${observed.generation}/${observed.state} " +
                    "caughtUp=${session.historyDiagnostics().work.catchupGeneration} " +
                    "closed=${session.isClosed()} refresh=${result.refresh}"
            assertEquals(outcome, FfiOperationResultKind.ACKNOWLEDGED, result.kind)
            assertTrue(result.value is FfiOperationValue.Channel)
            val returned = (result.value as FfiOperationValue.Channel).value
            assertEquals(channel, returned.id)
            assertEquals("acknowledged-name", returned.name)
            assertTrue(outcome, result.refresh is FfiRefreshStatus.Warning)
            assertEquals(
                outcome,
                FfiRefreshFault.REQUEST,
                (result.refresh as FfiRefreshStatus.Warning).reason,
            )
            assertEquals(outcome, generation, result.context.generation())
            assertEquals(outcome, generation, session.generation())
            assertEquals(session.account(), result.context.account())
            result.context.validate()
            assertEquals(1uL, proof.takeServiceRequestCounts(server).channelMutations)

            // A new login reads the real committed server value. It does not resend a mutation
            // because the prior receipt carried a refresh warning.
            val replacement =
                own(
                    removalProofPhase("receipt account replacement", session) {
                        proof.replaceAccount(server)
                    }
                )
            proof.waitOnline(replacement)
            assertEquals(
                "acknowledged-name",
                awaitChannel(replacement, channel, "acknowledged-name").name,
            )
            assertEquals(0uL, proof.takeServiceRequestCounts(server).channelMutations)
            val stale = runCatching { result.context.validate() }.exceptionOrNull()
            assertTrue(stale is FfiOperationException.Session)
            assertTrue((stale as FfiOperationException.Session).reason is FfiException.Closed)
            // The historical acknowledgment remains a fact after its navigation owner retires.
            assertEquals(FfiOperationResultKind.ACKNOWLEDGED, result.kind)
        }
    }

    @Test(timeout = 60000)
    fun reactorPagesKeepOriginalCursorOwnershipAndUseTheSharedReducer() = runBlocking {
        withProductionProof {
            val server = FfiProofServer.PRIMARY
            // Both totals and account-local ownership precede every authenticated history
            // read. A later totals-only gateway event cannot prove that this user reacted.
            proof.prepareReactors(server, 0u)
            val session = own(proof.login(server))
            val channel = proof.channelIds(server).first()
            awaitChannel(session, channel)
            awaitInitialHistoryCatchup(session, "reactor fixture setup")
            val messageId = proof.messageIds(server, 0u).first()
            val timeline =
                own(
                    session.openTimeline(
                        channel,
                        FfiTimelineOpen.Live,
                        FfiTimelineConfig(100u.toUByte(), 8u, FfiTimeZone.Fixed(0)),
                    )
                ) {
                    it.release()
                }
            val observer = own(timeline.subscribe()) { it.cancel() }
            val image = observer.snapshot()
            own(image.stamp)
            val rows = image.items.filterIsInstance<FfiTimelineItem.Message>()
            rows.forEach {
                own(it.message)
                own(it.content)
            }
            val message = rows.single { it.id == messageId }.message
            val presentation = session.messagePresentation(message, null)
            val thumbs = FfiReactionEmoji.Unicode("👍")
            val fire = FfiReactionEmoji.Unicode("🔥")
            assertEquals(2uL, presentation.reactions.single { it.emoji == thumbs }.count)
            assertEquals(1uL, presentation.reactions.single { it.emoji == fire }.count)
            assertTrue(presentation.reactions.single { it.emoji == thumbs }.mine)
            val panel = own(session.openReactors(message, presentation.reactions)) { it.release() }
            val operations = own(session.operations())
            val first =
                reactorPage(
                    operations.reactionUsers(channel, messageId, FfiHistoryOrder.ASCENDING, null)
                )
            val firstImage = first.snapshot()
            assertEquals(session.account(), firstImage.account)
            assertEquals(messageId, firstImage.messageId)
            val cursor = own(checkNotNull(firstImage.next))
            first.validate()
            panel.push(first)
            assertTrue(panel.snapshot(null).wantsMore)
            assertTrue(panel.snapshot(null).rows.first().you)
            assertTrue(
                runCatching { panel.push(first) }.exceptionOrNull() is FfiException.InvalidInput
            )

            val wrongMessage = proof.messageIds(server, 0u)[1]
            val foreignCursor = runCatching {
                operations.reactionUsers(
                    channel,
                    wrongMessage,
                    FfiHistoryOrder.ASCENDING,
                    cursor,
                )
            }
                .exceptionOrNull()
            assertTrue(foreignCursor is FfiOperationException.InvalidInput)
            val wrongOrder = runCatching {
                operations.reactionUsers(channel, messageId, FfiHistoryOrder.DESCENDING, cursor)
            }
                .exceptionOrNull()
            assertTrue(wrongOrder is FfiOperationException.InvalidInput)

            val second =
                reactorPage(
                    operations.reactionUsers(channel, messageId, FfiHistoryOrder.ASCENDING, cursor)
                )
            val anotherPanel =
                own(session.openReactors(message, presentation.reactions)) { it.release() }
            assertTrue(
                runCatching { anotherPanel.push(second) }.exceptionOrNull()
                    is FfiException.InvalidInput
            )
            panel.push(second)
            val complete = panel.snapshot(null)
            assertEquals(2, complete.rows.size)
            assertEquals(session.account().userId, complete.rows.first().userId)
            assertTrue(complete.rows.first().you)
            assertEquals(setOf(thumbs, fire), complete.rows.last().emoji.toSet())
            assertTrue(complete.exhausted)
            assertFalse(complete.wantsMore)
            val filtered = panel.snapshot(fire)
            assertEquals(1, filtered.rows.size)
            assertFalse(filtered.rows.single().you)
            assertEquals(2uL, proof.takeServiceRequestCounts(server).reactorPages)

            val replacement =
                own(
                    removalProofPhase("reactor account replacement", session) {
                        proof.replaceAccount(server)
                    }
                )
            proof.waitOnline(replacement)
            assertTrue(runCatching { first.validate() }.exceptionOrNull() is FfiException.Closed)
            assertTrue(
                runCatching { panel.snapshot(null) }.exceptionOrNull() is FfiException.Closed
            )
        }
    }

    /** One current observation for diagnostics; never waits for a different epoch or retries. */
    private suspend fun FfiSession.currentProofConnection(): FfiConnectionStatus {
        val observer = observeConnection()
        try {
            return withTimeout(10000) { checkNotNull(observer.next()) }
        } finally {
            observer.cancel()
            observer.close()
        }
    }

    @Test(timeout = 60000)
    fun notificationObserversSettingsAndInboxKeepTheirExactSessionLifetime() = runBlocking {
        withProductionProof {
            val server = FfiProofServer.PRIMARY
            val session = own(proof.login(server))
            proof.waitOnline(session)
            val channel = proof.channelIds(server).first()
            awaitChannel(session, channel)
            proof.prepareNotifications(server, 0u)
            val first = own(session.notifications()) { it.release() }
            val second = own(session.notifications()) { it.release() }
            val status = own(first.observeStatus()) { it.cancel() }
            val policy = own(first.observeAccountSettings()) { it.cancel() }
            assertNotNull(withTimeout(10000) { status.next() })
            // Unknown account policy is a real typed event; only a closed observation is null.
            assertNotNull(withTimeout(10000) { policy.next() })

            val settings = first.settings().copy(enabled = false, preview = false)
            first.setSettings(settings)
            assertEquals(settings, second.settings())
            val invalid =
                settings.copy(
                    channels =
                        listOf(
                            FfiChannelNotificationSetting(channel, FfiChannelNotificationMode.OFF),
                            FfiChannelNotificationSetting(channel, FfiChannelNotificationMode.ALL),
                        )
                )
            assertTrue(
                runCatching { first.setSettings(invalid) }.exceptionOrNull()
                    is FfiNotificationException.InvalidData
            )
            assertEquals(settings, second.settings())

            val initial = first.inbox(null)
            assertNull(initial.next)
            val record = own(initial.records.single())
            assertEquals(session.account(), record.snapshot().account)
            assertEquals(false, record.snapshot().read)
            val target = own(first.target(record))
            assertEquals(proof.messageIds(server, 0u).first(), target.location().messageId)
            second.validateTarget(target)
            second.setVisibleChannels(listOf(channel))
            val stillUnread = second.inbox(null)
            assertEquals(false, own(stillUnread.records.single()).snapshot().read)
            second.markRead(listOf(record))
            val read = second.inbox(null)
            assertEquals(true, own(read.records.single()).snapshot().read)

            first.release()
            assertNull(withTimeout(10000) { status.next() })
            assertNull(withTimeout(10000) { policy.next() })
            assertTrue(
                runCatching { first.settings() }.exceptionOrNull()
                    is FfiNotificationException.Released
            )
            val surviving = own(second.observeStatus()) { it.cancel() }
            assertNotNull(withTimeout(10000) { surviving.next() })
            assertEquals(settings, second.settings())

            val replacement =
                own(
                    removalProofPhase("notification account replacement", session) {
                        proof.replaceAccount(server)
                    }
                )
            proof.waitOnline(replacement)
            val stale = runCatching { second.currentTarget(target) }.exceptionOrNull()
            assertTrue(stale is FfiNotificationException.Session)
            assertTrue((stale as FfiNotificationException.Session).reason is FfiException.Closed)
            val fresh = own(replacement.notifications()) { it.release() }
            val freshStatus = own(fresh.observeStatus()) { it.cancel() }
            assertNotNull(withTimeout(10000) { freshStatus.next() })
        }
    }

    private fun ProductionProofScope.reactorPage(result: FfiOperationResult): FfiReactorPage {
        own(result.context)
        assertEquals(FfiOperationResultKind.READ, result.kind)
        assertTrue(result.value is FfiOperationValue.Reactors)
        return own((result.value as FfiOperationValue.Reactors).value)
    }

    /**
     * Waits for actual projected channel evidence before scheduling the controlled service request.
     */
    private suspend fun awaitChannel(
        session: FfiSession,
        channel: String,
        name: String? = null,
    ): FfiChannelItem {
        val observer = session.observeChannels()
        try {
            val initial = observer.snapshot()
            var generation = initial.generation
            val rows = SdkList<FfiChannelItem>()
            withContext(Dispatchers.Main) { rows.reset(initial.items) }
            return withTimeout(10000) {
                var admitted: FfiChannelItem? = null
                while (admitted == null) {
                    val row = rows.items.firstOrNull { it.id == channel }
                    if (
                        generation == session.generation() &&
                            row != null &&
                            (name == null || row.name == name)
                    ) {
                        admitted = row
                    } else {
                        val update = checkNotNull(observer.next())
                        withContext(Dispatchers.Main) {
                            rows.apply(update.diffs, FfiChannelDiff::asListEdit)
                        }
                        generation = update.generation
                    }
                }
                checkNotNull(admitted)
            }
        } finally {
            observer.cancel()
            observer.close()
        }
    }
}
