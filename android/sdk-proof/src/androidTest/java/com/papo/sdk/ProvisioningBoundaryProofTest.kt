package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiAuthException
import com.papo.sdk.generated.FfiAuthFailure
import com.papo.sdk.generated.FfiCreateServerRequest
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiProofSetupStep
import com.papo.sdk.generated.FfiRequestFailure
import com.papo.sdk.generated.FfiServerListSnapshot
import com.papo.sdk.generated.FfiServerSetupException
import com.papo.sdk.generated.FfiServerSetupResult
import com.papo.sdk.generated.FfiSetupCredentialCleanup
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Original SDK setup capabilities through generated bindings, without a Kotlin onboarding owner.
 */
@RunWith(AndroidJUnit4::class)
class ProvisioningBoundaryProofTest {
    @Test(timeout = 60000)
    fun aNewOwnerCanConfigureAPrivateServerWithoutBecomingAnSdkSession() = runBlocking {
        withProductionProof {
            val server = FfiProofServer.PRIMARY
            val setup = own(proof.prepareInitialServer(server)) { it.release() }
            val serverId = setup.serverId()
            val baseline = registrySnapshot()
            val writes = secrets.writes.get()
            assertFalse(baseline.servers.any { it.id == serverId })
            assertTrue(baseline.accounts.isEmpty())
            val registered = setup.registerOwner("initial-owner", ownerSecret())
            assertNotNull(registered.id)
            assertFalse(setup.isConsumed())
            val outcome =
                setup.provision(
                    "initial-owner",
                    ownerSecret(),
                    request()
                        .copy(
                            public = null,
                            password = SecretBytes(PRIVATE_PASSWORD.encodeToByteArray()),
                        ),
                )
            assertTrue(outcome.result is FfiServerSetupResult.Created)
            val receipt = (outcome.result as FfiServerSetupResult.Created).response
            assertEquals(registered.id, receipt.ownerId)
            assertEquals(serverId, outcome.serverId)
            assertEquals(FfiSetupCredentialCleanup.REVOKED, outcome.credentials)
            assertTrue(setup.isConsumed())
            assertEquals(baseline.version, registrySnapshot().version)
            assertEquals(writes, secrets.writes.get())
            assertEquals(0uL, proof.initialSetupCounts(server, "initial-owner").activeSessions)
            assertTrue(
                runCatching { client.auth(serverId) }.exceptionOrNull() is FfiException.NotFound
            )
            assertFalse(proof.discoverProvisionedServer(server).public)

            // Discovery/addition and ordinary sign-in remain separate explicit actions.
            val added = proof.addProvisionedServer(server)
            assertEquals(serverId, added.id)
            val auth = own(client.auth(added.id))
            val failure = runCatching {
                auth.login("initial-owner", OWNER_PASSWORD, 0)
            }
                .exceptionOrNull()
            assertTrue(failure is FfiAuthException.Failed)
            assertEquals(
                FfiAuthFailure.SERVER_ACCESS_REQUIRED,
                (failure as FfiAuthException.Failed).classification,
            )
            auth.serverLogin(PRIVATE_PASSWORD)
            val session = own(auth.login("initial-owner", OWNER_PASSWORD, 0))
            withTimeout(10000) { proof.waitOnline(session) }
            assertEquals(serverId, session.account().serverId)
            assertEquals(registered.id, session.account().userId)
            assertEquals(writes + 1, secrets.writes.get())
            assertEquals(1uL, proof.initialSetupCounts(server, "initial-owner").activeSessions)
        }
    }

    @Test(timeout = 60000)
    fun independentCapabilitiesRaceAtTheBackendAndEachIsConsumedExactlyOnce() = runBlocking {
        withProductionProof {
            val server = FfiProofServer.PRIMARY
            val first = own(proof.prepareInitialServer(server)) { it.release() }
            val second = own(proof.rediscoverInitialServer(server)) { it.release() }
            val unused = own(proof.rediscoverInitialServer(server)) { it.release() }
            assertEquals(first.serverId(), second.serverId())
            val baseline = registrySnapshot()
            unused.release()
            assertTrue(
                runCatching { unused.provision(EXISTING_OWNER, ownerSecret(), request()) }
                    .exceptionOrNull() is FfiServerSetupException.Consumed
            )
            val one = async { first.provision(EXISTING_OWNER, ownerSecret(), request()) }
            val two = async { second.provision(EXISTING_OWNER, ownerSecret(), request()) }
            val outcomes = withTimeout(10000) { listOf(one.await(), two.await()) }
            assertEquals(1, outcomes.count { it.result is FfiServerSetupResult.Created })
            assertEquals(1, outcomes.count { it.result is FfiServerSetupResult.AlreadyConfigured })
            assertTrue(outcomes.all { it.credentials == FfiSetupCredentialCleanup.REVOKED })
            assertTrue(first.isConsumed() && second.isConsumed())
            assertTrue(
                runCatching { first.provision(EXISTING_OWNER, ownerSecret(), request()) }
                    .exceptionOrNull() is FfiServerSetupException.Consumed
            )
            assertTrue(
                runCatching { proof.rediscoverInitialServer(server) }.exceptionOrNull()
                    is FfiServerSetupException.AlreadyConfigured
            )
            val counts = proof.initialSetupCounts(server, EXISTING_OWNER)
            assertEquals(0uL, counts.registrations)
            assertEquals(2uL, counts.logins)
            assertEquals(2uL, counts.creations)
            assertEquals(1uL, counts.created)
            assertEquals(2uL, counts.logouts)
            assertEquals(0uL, counts.activeSessions)
            assertEquals(baseline.version, registrySnapshot().version)
            assertEquals(0L, secrets.writes.get())
        }
    }

    @Test(timeout = 60000)
    fun cancelingTheForeignWaitDoesNotRetractCreationOrSkipBoundedCleanup() = runBlocking {
        withProductionProof {
            val server = FfiProofServer.PRIMARY
            val setup = own(proof.prepareInitialServer(server)) { it.release() }
            val created =
                own(proof.holdInitialSetup(server, FfiProofSetupStep.CREATE_SERVER)) {
                    it.release()
                }
            val cleanup =
                own(proof.holdInitialSetup(server, FfiProofSetupStep.LOGOUT)) { it.release() }
            val waiting = async { setup.provision(EXISTING_OWNER, ownerSecret(), request()) }
            withTimeout(10000) { created.waitStarted() }
            waiting.cancelAndJoin()
            assertTrue(setup.isConsumed())
            assertTrue(
                runCatching { setup.provision(EXISTING_OWNER, ownerSecret(), request()) }
                    .exceptionOrNull() is FfiServerSetupException.Consumed
            )
            created.release()
            withTimeout(10000) { cleanup.waitStarted() }
            val counts = proof.initialSetupCounts(server, EXISTING_OWNER)
            assertEquals(1uL, counts.creations)
            assertEquals(1uL, counts.created)
            assertEquals(1uL, counts.logouts)
            assertEquals(0uL, counts.activeSessions)
            cleanup.release()
            assertTrue(
                runCatching { proof.rediscoverInitialServer(server) }.exceptionOrNull()
                    is FfiServerSetupException.AlreadyConfigured
            )
            assertTrue(registrySnapshot().accounts.isEmpty())
            assertEquals(0L, secrets.writes.get())
        }
    }

    @Test(timeout = 60000)
    fun uncertainCreationAndUnconfirmedCleanupRemainDifferentTypedOutcomes() = runBlocking {
        withProductionProof {
            val server = FfiProofServer.PRIMARY
            val first = own(proof.prepareInitialServer(server)) { it.release() }
            proof.failInitialSetup(server, FfiProofSetupStep.CREATE_SERVER)
            val unknown = first.provision(EXISTING_OWNER, ownerSecret(), request())
            assertTrue(unknown.result is FfiServerSetupResult.Unknown)
            val failure = (unknown.result as FfiServerSetupResult.Unknown).reason
            assertTrue(failure is FfiException.Request)
            val requestFailure = (failure as FfiException.Request).reason
            assertTrue(requestFailure is FfiRequestFailure.Problem)
            assertEquals(503u.toUShort(), (requestFailure as FfiRequestFailure.Problem).status)
            assertEquals(FfiSetupCredentialCleanup.REVOKED, unknown.credentials)
            assertTrue(first.isConsumed())
            var counts = proof.initialSetupCounts(server, EXISTING_OWNER)
            assertEquals(1uL, counts.creations)
            assertEquals(0uL, counts.created)
            assertEquals(0uL, counts.activeSessions)

            // The next explicit discovery supplies fresh unconfigured evidence; the old
            // uncertain capability never becomes reusable and no mutation retries itself.
            val second = own(proof.rediscoverInitialServer(server)) { it.release() }
            proof.failInitialSetup(server, FfiProofSetupStep.LOGOUT)
            val created = second.provision(EXISTING_OWNER, ownerSecret(), request())
            assertTrue(created.result is FfiServerSetupResult.Created)
            assertEquals(FfiSetupCredentialCleanup.UNCONFIRMED, created.credentials)
            counts = proof.initialSetupCounts(server, EXISTING_OWNER)
            assertEquals(2uL, counts.creations)
            assertEquals(1uL, counts.created)
            assertEquals(2uL, counts.logouts)
            assertEquals(1uL, counts.activeSessions)
            assertTrue(registrySnapshot().accounts.isEmpty())
            assertEquals(0L, secrets.writes.get())
        }
    }

    private fun ProductionProofScope.registrySnapshot(): FfiServerListSnapshot {
        val observer = client.observeServers()
        return try {
            observer.snapshot()
        } finally {
            observer.cancel()
            observer.close()
        }
    }

    private fun request() =
        FfiCreateServerRequest(
            name = "Initial server",
            iconBlob = null,
            iconFormat = null,
            password = null,
            public = true,
        )

    private fun ownerSecret() = SecretBytes(OWNER_PASSWORD.encodeToByteArray())

    private companion object {
        const val EXISTING_OWNER = "boundary-proof"
        const val OWNER_PASSWORD = "Aabcdefghijklmnop!"
        const val PRIVATE_PASSWORD = "Aprivate-server-password!"
    }
}
