package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiNotificationException
import com.papo.sdk.generated.FfiProofPushDeleteReply
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiPushCleanupFailure
import com.papo.sdk.generated.FfiPushCleanupStatus
import com.papo.sdk.generated.FfiPushDevice
import com.papo.sdk.generated.FfiPushRegistration
import com.papo.sdk.generated.FfiRemovalMode
import com.papo.sdk.generated.FfiRemovalStep
import com.papo.sdk.generated.FfiRemovalTarget
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Generated callers exercise SDK removal ownership and protected callbacks, never provider
 * delivery.
 */
@RunWith(AndroidJUnit4::class)
class PushRemovalBoundaryProofTest {
    @Test(timeout = 60000)
    fun shutdownPreservesRegistrationAndPermanentRemovalRevokesOnlyTheOriginalServer() =
        runBlocking {
            withProductionProof {
                val primary = FfiProofServer.PRIMARY
                val secondary = FfiProofServer.SECONDARY
                val first = own(proof.login(primary))
                val other = own(proof.login(secondary))
                proof.waitOnline(first)
                proof.waitOnline(other)
                awaitInitialHistoryCatchup(first, "primary push registration setup")
                awaitInitialHistoryCatchup(other, "secondary push registration setup")
                val firstId = first.account()
                val otherId = other.account()
                val firstPush = own(first.notifications()) { it.release() }
                val otherPush = own(other.notifications()) { it.release() }
                assertEquals(
                    FfiPushRegistration.REGISTERED,
                    removalProofPhase("primary initial push registration", first) {
                        firstPush.registerPush(device(ORIGINAL))
                    },
                )
                assertEquals(
                    FfiPushRegistration.REGISTERED,
                    removalProofPhase("secondary initial push registration", other) {
                        otherPush.registerPush(device(ORIGINAL))
                    },
                )
                val deletes = secrets.deletes.get()

                reopenClient()
                assertEquals(firstId.userId, proof.pushOwner(primary, token(ORIGINAL)))
                assertEquals(otherId.userId, proof.pushOwner(secondary, token(ORIGINAL)))
                assertEquals(deletes, secrets.deletes.get())
                val restored = own(withTimeout(10000) { client.waitForSession(firstId) })
                val surviving = own(withTimeout(10000) { client.waitForSession(otherId) })
                proof.waitOnline(restored)
                proof.waitOnline(surviving)
                awaitInitialHistoryCatchup(restored, "restored push rotation setup")
                awaitInitialHistoryCatchup(surviving, "surviving push owner setup")
                val restoredPush = own(restored.notifications()) { it.release() }
                assertEquals(
                    FfiPushRegistration.REGISTERED,
                    removalProofPhase("restored push token rotation", restored) {
                        restoredPush.registerPush(device(REPLACEMENT))
                    },
                )
                assertNull(proof.pushOwner(primary, token(ORIGINAL)))
                assertEquals(firstId.userId, proof.pushOwner(primary, token(REPLACEMENT)))

                removalProofPhase("original server removal", restored) {
                    client.removeServer(firstId.serverId)
                }
                assertTrue(restored.isClosed())
                assertFalse(surviving.isClosed())
                assertNull(proof.pushOwner(primary, token(REPLACEMENT)))
                assertEquals(otherId.userId, proof.pushOwner(secondary, token(ORIGINAL)))
                val saved = removalProofSnapshot()
                assertTrue(saved.servers.none { it.id == firstId.serverId })
                assertEquals(listOf(otherId), saved.accounts.map { it.id })
                assertTrue(
                    saved.removalProofDescription("server removal"),
                    saved.removals.isEmpty(),
                )
                assertTrue(secrets.deletes.get() > deletes)
                val stale = runCatching { restoredPush.unregisterPush() }.exceptionOrNull()
                assertTrue(stale is FfiNotificationException.Session)
                assertTrue(
                    (stale as FfiNotificationException.Session).reason is FfiException.Closed
                )

                val auth = own(client.accountAuth(otherId))
                removalProofPhase("surviving account logout", surviving) { auth.logout() }
                assertNull(proof.pushOwner(secondary, token(ORIGINAL)))
                assertTrue(surviving.isClosed())
                val loggedOut = removalProofSnapshot()
                assertTrue(
                    loggedOut.removalProofDescription("surviving account logout"),
                    loggedOut.removals.isEmpty(),
                )
            }
        }

    @Test(timeout = 60000)
    fun unknownCleanupSurvivesRestartAndExplicitForgetKeepsTheOriginalTokenFenced() = runBlocking {
        withProductionProof {
            val server = FfiProofServer.PRIMARY
            val first = own(proof.login(server))
            proof.waitOnline(first)
            awaitInitialHistoryCatchup(first, "unknown cleanup registration setup")
            val account = first.account()
            val notifications = own(first.notifications()) { it.release() }
            assertEquals(
                FfiPushRegistration.REGISTERED,
                removalProofPhase("unknown cleanup initial registration", first) {
                    notifications.registerPush(device(ORIGINAL))
                },
            )
            val deletes = secrets.deletes.get()
            proof.scriptPushDelete(server, FfiProofPushDeleteReply.UNAVAILABLE)
            removalProofPhase("unknown push account removal", first) {
                client.removeAccount(account)
            }
            assertTrue(first.isClosed())
            val initial = removalProofSnapshot()
            val pending = initial.removals.single()
            assertEquals(account, (pending.target as FfiRemovalTarget.Account).account)
            assertEquals(FfiRemovalMode.PERMANENT, pending.mode)
            assertEquals(
                initial.removalProofDescription("unknown push account removal"),
                FfiRemovalStep.REMOTE_PUSH,
                pending.step,
            )
            assertEquals(FfiPushCleanupStatus.UNKNOWN, pending.push)
            assertEquals(deletes, secrets.deletes.get())
            assertTrue(removalProofSnapshot().accounts.isEmpty())
            assertTrue(
                runCatching { proof.login(server) }.exceptionOrNull() is FfiException.RemovalPending
            )

            reopenClient()
            val recovered = removalProofSnapshot().removals.single()
            assertEquals(pending.id, recovered.id)
            assertEquals(FfiPushCleanupStatus.UNKNOWN, recovered.push)
            client.retryRemovals()
            assertEquals(account.userId, proof.pushOwner(server, token(ORIGINAL)))
            assertEquals(FfiPushCleanupStatus.UNKNOWN, client.retryPushCleanup(recovered.id))
            assertNull(proof.pushOwner(server, token(ORIGINAL)))
            assertEquals(
                FfiPushCleanupStatus.UNKNOWN,
                removalProofSnapshot().removals.single().push,
            )
            assertEquals(deletes, secrets.deletes.get())

            client.forgetRemovalLocally(recovered.id)
            assertTrue(removalProofSnapshot().accounts.isEmpty())
            assertTrue(removalProofSnapshot().removals.isEmpty())
            assertTrue(secrets.deletes.get() > deletes)
            reopenClient()
            val replacement = own(proof.login(server))
            proof.waitOnline(replacement)
            awaitInitialHistoryCatchup(replacement, "fenced replacement registration setup")
            assertEquals(account, replacement.account())
            val current = own(replacement.notifications()) { it.release() }
            assertEquals(
                FfiPushRegistration.TOKEN_FENCED,
                removalProofPhase("fenced original token", replacement) {
                    current.registerPush(device(ORIGINAL))
                },
            )
            assertEquals(
                FfiPushRegistration.REGISTERED,
                removalProofPhase("different replacement token", replacement) {
                    current.registerPush(device(REPLACEMENT))
                },
            )
            assertNull(proof.pushOwner(server, token(ORIGINAL)))
            assertEquals(account.userId, proof.pushOwner(server, token(REPLACEMENT)))
        }
    }

    @Test(timeout = 60000)
    fun genericNotFoundAndUnexpectedAcceptedNeverBecomeConfirmedRemoval() = runBlocking {
        for (reply in
            listOf(
                FfiProofPushDeleteReply.BARE_NOT_FOUND,
                FfiProofPushDeleteReply.UNEXPECTED_ACCEPTED,
            )) {
            withProductionProof {
                val server = FfiProofServer.PRIMARY
                val session = own(proof.login(server))
                proof.waitOnline(session)
                awaitInitialHistoryCatchup(session, "$reply registration setup")
                val account = session.account()
                val notifications = own(session.notifications()) { it.release() }
                assertEquals(
                    FfiPushRegistration.REGISTERED,
                    removalProofPhase("$reply initial push registration", session) {
                        notifications.registerPush(device(ORIGINAL))
                    },
                )
                proof.scriptPushDelete(server, reply)
                removalProofPhase("$reply account removal", session) {
                    client.removeAccount(account)
                }
                val removed = removalProofSnapshot()
                val job = removed.removals.single()
                val outcome = removed.removalProofDescription("$reply account removal")
                assertEquals(outcome, FfiRemovalStep.REMOTE_PUSH, job.step)
                assertNull(outcome, job.failure)
                assertEquals(account.userId, proof.pushOwner(server, token(ORIGINAL)))
                if (reply == FfiProofPushDeleteReply.BARE_NOT_FOUND) {
                    assertEquals(outcome, FfiPushCleanupStatus.PENDING, job.push)
                    assertTrue(outcome, job.pushFailure is FfiPushCleanupFailure.Rejected)
                    assertEquals(
                        404u.toUShort(),
                        (job.pushFailure as FfiPushCleanupFailure.Rejected).status,
                    )
                    assertEquals(FfiPushCleanupStatus.REMOVED, client.retryPushCleanup(job.id))
                } else {
                    assertEquals(FfiPushCleanupStatus.UNKNOWN, job.push)
                    assertEquals(FfiPushCleanupStatus.UNKNOWN, client.retryPushCleanup(job.id))
                    client.forgetRemovalLocally(job.id)
                }
                assertNull(proof.pushOwner(server, token(ORIGINAL)))
                assertTrue(removalProofSnapshot().removals.isEmpty())

                // A profile with no tracked registration still has finite local removal;
                // completion does not invent historical remote-absence evidence.
                val untouched = own(proof.login(FfiProofServer.SECONDARY))
                proof.waitOnline(untouched)
                removalProofPhase("untracked account removal", untouched) {
                    client.removeAccount(untouched.account())
                }
                assertTrue(untouched.isClosed())
                val noTracked = removalProofSnapshot()
                assertTrue(noTracked.accounts.isEmpty())
                assertTrue(
                    noTracked.removalProofDescription("untracked account removal"),
                    noTracked.removals.isEmpty(),
                )
            }
        }
    }

    private fun token(value: String) = SecretBytes(value.encodeToByteArray())

    private fun device(value: String) =
        FfiPushDevice(
            token = token(value),
            platform = "android",
            deviceName = null,
            provider = "fcm",
            appId = "synthetic-app",
        )

    private companion object {
        const val ORIGINAL = "synthetic-r5-original-provider-token"
        const val REPLACEMENT = "synthetic-r5-different-provider-token"
    }
}
