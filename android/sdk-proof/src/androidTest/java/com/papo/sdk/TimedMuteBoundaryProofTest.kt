package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiChannelMute
import com.papo.sdk.generated.FfiChannelMuteSetting
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiNotificationException
import com.papo.sdk.generated.FfiProofServer
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Actual generated consumers use SDK deadlines; the fixture clock never changes Android time. */
@RunWith(AndroidJUnit4::class)
class TimedMuteBoundaryProofTest {
    @Test(timeout = 60000)
    fun typedMuteReplacementAndExpiryPublishCommittedSettingsWithoutAKotlinTimer() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            val now = proof.freezeNotificationClock()
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()
            val notifications = own(session.notifications()) { it.release() }
            notifications.setChannelMute(channel, FfiChannelMute.Until(now + 100))
            val observer = own(notifications.observeSettings()) { it.cancel() }
            val initial = checkNotNull(withTimeout(10000) { observer.next() })
            assertEquals(
                listOf(FfiChannelMuteSetting(channel, FfiChannelMute.Until(now + 100))),
                initial.mutes,
            )
            proof.advanceNotificationClock(99u)
            assertEquals(initial.mutes, notifications.settings().mutes)

            notifications.setChannelMute(channel, FfiChannelMute.Until(now + 200))
            proof.advanceNotificationClock(1u)
            assertEquals(
                FfiChannelMute.Until(now + 200),
                notifications.settings().mutes.single().mute,
            )
            proof.advanceNotificationClock(100u)
            withTimeout(10000) {
                while (checkNotNull(observer.next()).mutes.isNotEmpty()) {}
            }
            assertTrue(notifications.settings().mutes.isEmpty())

            notifications.setChannelMute(channel, FfiChannelMute.Indefinite)
            proof.advanceNotificationClock(1000u)
            val indefinite = notifications.settings()
            assertEquals(FfiChannelMute.Indefinite, indefinite.mutes.single().mute)
            val invalid = indefinite.copy(mutes = indefinite.mutes + indefinite.mutes)
            assertTrue(
                runCatching { notifications.setSettings(invalid) }.exceptionOrNull()
                    is FfiNotificationException.InvalidData
            )
            assertEquals(indefinite, notifications.settings())
            notifications.setChannelMute(channel, null)
            assertTrue(notifications.settings().mutes.isEmpty())
            notifications.release()
            assertNull(withTimeout(10000) { observer.next() })
        }
    }

    @Test(timeout = 60000)
    fun restartRetiresElapsedMutesAndOldCapabilitiesCannotChangeAReplacementAccount() =
        runBlocking {
            withProductionProof {
                val server = FfiProofServer.PRIMARY
                val first = own(proof.login(server))
                proof.waitOnline(first)
                val account = first.account()
                val channels = proof.channelIds(server)
                val now = proof.freezeNotificationClock()
                val settings = own(first.notifications()) { it.release() }
                settings.setChannelMute(channels[0], FfiChannelMute.Until(now + 200))
                settings.setChannelMute(channels[1], FfiChannelMute.Indefinite)

                reopenClient()
                val restored = own(withTimeout(10000) { client.waitForSession(account) })
                val beforeExpiry = own(restored.notifications()) { it.release() }
                assertEquals(2, beforeExpiry.settings().mutes.size)
                reopenClient { proof.advanceNotificationClock(200u) }
                val expired = own(withTimeout(10000) { client.waitForSession(account) })
                val afterExpiry = own(expired.notifications()) { it.release() }
                assertEquals(
                    listOf(FfiChannelMuteSetting(channels[1], FfiChannelMute.Indefinite)),
                    afterExpiry.settings().mutes,
                )

                val replacement = own(proof.replaceAccount(server))
                proof.waitOnline(replacement)
                val stale = runCatching {
                    afterExpiry.setChannelMute(channels[1], null)
                }
                    .exceptionOrNull()
                assertTrue(stale is FfiNotificationException.Session)
                assertTrue(
                    (stale as FfiNotificationException.Session).reason is FfiException.Closed
                )
                val fresh = own(replacement.notifications()) { it.release() }
                assertTrue(fresh.settings().mutes.isEmpty())
            }
        }
}
