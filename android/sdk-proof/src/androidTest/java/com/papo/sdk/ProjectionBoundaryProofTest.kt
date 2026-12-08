package com.papo.sdk

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiChannelCapabilitiesState
import com.papo.sdk.generated.FfiConnectionState
import com.papo.sdk.generated.FfiConnectionStatus
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiGlobalPermissionsState
import com.papo.sdk.generated.FfiMemberGroupKind
import com.papo.sdk.generated.FfiProfileItem
import com.papo.sdk.generated.FfiProofServer
import com.papo.sdk.generated.FfiServerCapabilitiesState
import com.papo.sdk.generated.FfiSession
import com.papo.sdk.generated.directCandidates
import com.papo.sdk.generated.displayName
import com.papo.sdk.generated.jumpTargets
import com.papo.sdk.generated.observeDirectMessages
import com.papo.sdk.generated.shownAccount
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.TimeoutCancellationException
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

/** Actual generated account projections; native state only applies the SDK's ordered changes. */
@RunWith(AndroidJUnit4::class)
class ProjectionBoundaryProofTest {
    @Test(timeout = 60000)
    fun savedRegistryChangesStayScopedAndCancellationEndsEachOwner() = runBlocking {
        withProductionProof {
            val first = own(proof.login(FfiProofServer.PRIMARY))
            val second = own(proof.login(FfiProofServer.SECONDARY))
            proof.waitOnline(first)
            proof.waitOnline(second)
            val firstAccount = first.account()
            val secondAccount = second.account()
            val observer = own(client.observeServers()) { it.cancel() }
            val state = own(ServerListState())
            withContext(Dispatchers.Main) {
                state.apply(ServerListDelivery.Initial(observer.snapshot()))
            }
            assertEquals(
                setOf(firstAccount, secondAccount),
                state.accounts.items.map { it.id }.toSet(),
            )
            val accounts = own(client.observeAccounts(firstAccount.serverId)) { it.cancel() }
            assertEquals(listOf(firstAccount), accounts.snapshot().accounts.map { it.id })

            val reversed = state.servers.items.map { it.id }.reversed()
            client.reorderServers(reversed)
            withTimeout(10000) {
                while (state.servers.items.map { it.id } != reversed) {
                    val update = checkNotNull(observer.next())
                    withContext(Dispatchers.Main) { state.apply(ServerListDelivery.Change(update)) }
                }
            }
            client.setActiveAccount(firstAccount.serverId, firstAccount)
            withTimeout(10000) {
                while (state.accounts.items.none { it.id == firstAccount && it.active }) {
                    val update = checkNotNull(observer.next())
                    withContext(Dispatchers.Main) { state.apply(ServerListDelivery.Change(update)) }
                }
            }
            assertEquals(
                firstAccount,
                shownAccount(state.accounts.items, firstAccount.serverId)?.id,
            )

            client.removeAccount(firstAccount)
            withTimeout(10000) {
                while (state.accounts.items.any { it.id == firstAccount }) {
                    val update = checkNotNull(observer.next())
                    withContext(Dispatchers.Main) { state.apply(ServerListDelivery.Change(update)) }
                }
            }
            assertEquals(listOf(secondAccount), state.accounts.items.map { it.id })
            assertTrue(first.isClosed())
            assertFalse(second.isClosed())
            assertNull(shownAccount(state.accounts.items, firstAccount.serverId))
            observer.cancel()
            accounts.cancel()
            assertNull(withTimeout(10000) { observer.next() })
            assertNull(withTimeout(10000) { accounts.next() })
            withContext(Dispatchers.Main) { state.close() }
            assertTrue(state.accounts.items.isEmpty())
        }
    }

    @Test(timeout = 60000)
    fun admittedPeopleCapabilitiesAndNavigationKeepTheirOriginalAccountEvidence() = runBlocking {
        withProductionProof {
            val first = own(proof.login(FfiProofServer.PRIMARY))
            val second = own(proof.login(FfiProofServer.SECONDARY))
            proof.waitOnline(first)
            proof.waitOnline(second)
            val account = first.account()
            val channel = proof.channelIds(FfiProofServer.PRIMARY).first()

            val metadata = own(first.observeServerMetadata()) { it.cancel() }
            var server = metadata.snapshot()
            withTimeout(10000) {
                while (server.server == null) server = checkNotNull(metadata.next())
            }
            assertEquals(account, server.account)
            assertEquals(first.generation(), server.generation)
            assertNotNull(server.server?.id)
            assertTrue(
                proofChannels(first, channel).any { it.id == channel && it.parentId == null }
            )
            proofChannels(second, proof.channelIds(FfiProofServer.SECONDARY).first())

            val capabilities = own(first.observeCapabilities(channel)) { it.cancel() }
            var channelFacts = capabilities.snapshot()
            withTimeout(10000) {
                while (channelFacts.channel !is FfiChannelCapabilitiesState.Available) {
                    channelFacts = checkNotNull(capabilities.next())
                }
            }
            assertTrue((channelFacts.channel as FfiChannelCapabilitiesState.Available).value.read)
            assertTrue(channelFacts.global is FfiGlobalPermissionsState.Available)
            val accountCapabilities = own(first.observeAccountCapabilities()) { it.cancel() }
            var accountFacts = accountCapabilities.snapshot()
            withTimeout(10000) {
                while (accountFacts.server !is FfiServerCapabilitiesState.Available) {
                    accountFacts = checkNotNull(accountCapabilities.next())
                }
            }
            assertEquals(channelFacts.generation, accountFacts.generation)

            val roster = proofMembers(first)
            proofMembers(second)
            val fixtureMember = roster.first { it.username == "member-00000" }
            assertEquals(
                "member-00000",
                displayName(fixtureMember.nickname, fixtureMember.username),
            )
            val roles = own(first.observeRoles()) { it.cancel() }
            assertEquals(roster.size, roster.map { it.id }.toSet().size)
            assertEquals(
                roles.snapshot().items.size,
                roles.snapshot().items.map { it.id }.toSet().size,
            )
            val blocks = own(first.observeBlocks()) { it.cancel() }
            assertTrue(blocks.snapshot().items.isEmpty())
            val profiles = own(first.observeProfiles()) { it.cancel() }
            val profileRows = SdkList<FfiProfileItem>()
            withContext(Dispatchers.Main) { profileRows.reset(profiles.snapshot().items) }
            val requestedGeneration = first.loadProfiles(listOf(fixtureMember.id))
            withTimeout(10000) {
                while (profileRows.items.none { it.member.id == fixtureMember.id }) {
                    val update = checkNotNull(profiles.next())
                    assertEquals(requestedGeneration, update.generation)
                    withContext(Dispatchers.Main) {
                        profileRows.apply(update.diffs) { it.asListEdit() }
                    }
                }
            }
            assertEquals(
                fixtureMember.username,
                profileRows.items.first { it.member.id == fixtureMember.id }.member.username,
            )

            val groups = own(first.observeMemberGroups()) { it.cancel() }
            val groupState = own(MemberGroupState())
            withContext(Dispatchers.Main) {
                groupState.apply(MemberGroupDelivery.Initial(groups.snapshot()))
            }
            withTimeout(10000) {
                while (groupState.kind == FfiMemberGroupKind.LOADING) {
                    val update = checkNotNull(groups.next())
                    withContext(Dispatchers.Main) {
                        groupState.apply(MemberGroupDelivery.Change(update))
                    }
                }
            }
            val grouped =
                groupState.unsorted.items + groupState.online.items + groupState.offline.items
            assertEquals(roster.map { it.id }.toSet(), grouped.map { it.member.id }.toSet())
            assertEquals(roster.size, grouped.size)
            val activity = own(first.observeActivity()) { it.cancel() }
            val activityImage = own(activity.snapshot())
            val activityView = activityImage.view(listOf(fixtureMember.id))
            assertEquals(listOf(fixtureMember.id), activityView.people.map { it.userId })
            proveTypingAdmission(first, channel)

            val candidates = directCandidates(listOf(first, second, first), "member-00000")
            assertEquals(setOf(account, second.account()), candidates.map { it.account }.toSet())
            assertEquals(2, candidates.size)
            assertTrue(candidates.none { it.userId == it.account.userId })
            val targets = jumpTargets(listOf(first, second), "boundary-channel-0000")
            assertEquals(setOf(account, second.account()), targets.map { it.account }.toSet())
            val direct = own(observeDirectMessages(listOf(first, second))) { it.cancel() }
            assertTrue(direct.snapshot().items.isEmpty())
            val badges = own(client.observeServerBadges()) { it.cancel() }
            val badgeImage = own(badges.snapshot())
            assertEquals(
                setOf(account, second.account()),
                badgeImage.snapshot().accounts.map { it.account }.toSet(),
            )
            assertEquals(
                badgeImage.directMessages(listOf(account)),
                badgeImage.directMessages(listOf(account, account)),
            )

            direct.cancel()
            activity.cancel()
            metadata.cancel()
            profiles.cancel()
            assertNull(withTimeout(10000) { direct.next() })
            assertNull(withTimeout(10000) { activity.next() })
            assertNull(withTimeout(10000) { metadata.next() })
            assertNull(withTimeout(10000) { profiles.next() })
            withContext(Dispatchers.Main) { groupState.close() }
        }
    }

    /** The proof waits for this session's current transport; the SDK never replays typing. */
    private suspend fun proveTypingAdmission(session: FfiSession, channel: String) {
        val connection = session.observeConnection()
        var latest: FfiConnectionStatus? = null
        var attemptedGeneration: ULong? = null
        var attempts = 0
        fun diagnostics() =
            "typing admission: attempts=$attempts attempted=$attemptedGeneration " +
                "observed=${latest?.generation}/${latest?.state} " +
                "current=${session.generation()} closed=${session.isClosed()}"
        try {
            withTimeout(10000) {
                while (true) {
                    val current =
                        checkNotNull(connection.next()) { "Connection closed; ${diagnostics()}" }
                    latest = current
                    if (
                        current.state !is FfiConnectionState.Online ||
                            current.generation != session.generation()
                    ) {
                        continue
                    }
                    attemptedGeneration = current.generation
                    attempts += 1
                    try {
                        session.reportTyping(channel)
                        return@withTimeout
                    } catch (failure: FfiException.Superseded) {
                        // Only a proven newer epoch can invalidate the Online value just read.
                        // Other typed refusals remain failures, including this one without an
                        // intervening epoch. This is a bounded proof attempt, not app replay.
                        if (session.isClosed() || session.generation() <= current.generation) {
                            failure.addSuppressed(AssertionError(diagnostics()))
                            throw failure
                        }
                        if (attempts >= 3) {
                            throw AssertionError(diagnostics(), failure)
                        }
                    }
                }
            }
        } catch (failure: TimeoutCancellationException) {
            throw AssertionError(diagnostics(), failure)
        } finally {
            connection.cancel()
            connection.close()
        }
    }
}
