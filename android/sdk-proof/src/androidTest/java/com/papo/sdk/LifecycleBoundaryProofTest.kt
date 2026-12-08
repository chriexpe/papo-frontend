package com.papo.sdk

import android.os.Looper
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.papo.sdk.generated.FfiAuthState
import com.papo.sdk.generated.FfiProofHold
import com.papo.sdk.generated.FfiProofServer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.supervisorScope
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class LifecycleBoundaryProofTest {
    @Test(timeout = 60000)
    fun unavailableAccountVerificationDoesNotGateLocalOpenOrTheOtherAccount() = runBlocking {
        withProductionProof {
            val first = own(proof.login(FfiProofServer.PRIMARY))
            val second = own(proof.login(FfiProofServer.SECONDARY))
            proof.waitOnline(first)
            proof.waitOnline(second)
            val firstAccount = first.account()
            val secondAccount = second.account()
            lateinit var held: FfiProofHold
            reopenClient {
                held = own(proof.holdVerification(FfiProofServer.PRIMARY)) { it.release() }
            }
            withTimeout(10000) { held.waitStarted() }
            val firstAuth = own(client.accountAuth(firstAccount))
            assertEquals(FfiAuthState.RESTORING, firstAuth.state())
            val ready = own(withTimeout(10000) { client.waitForSession(secondAccount) })
            assertEquals(secondAccount, ready.account())
            assertFalse(ready.isClosed())
            coroutineScope {
                val waiting = async { client.waitForSession(firstAccount) }
                waiting.cancelAndJoin()
            }
            held.release()
            val restored = own(withTimeout(10000) { client.waitForSession(firstAccount) })
            assertEquals(firstAccount, restored.account())
            assertTrue(secrets.reads.get() > 0)
            assertTrue(secrets.writes.get() >= 2)
        }
    }

    @Test(timeout = 60000)
    fun blockedKotlinListenerDoesNotBlockAnotherAccountOrSdkWorkers() = runBlocking {
        withProductionProof {
            val first = own(proof.login(FfiProofServer.PRIMARY))
            val second = own(proof.login(FfiProofServer.SECONDARY))
            proof.waitOnline(first)
            proof.waitOnline(second)
            val entered = CompletableDeferred<Unit>()
            val unblock = CountDownLatch(1)
            val callbacks = AtomicInteger()
            coroutineScope {
                val blocked =
                    async(Dispatchers.Default) {
                        first.channelDeliveries().collect {
                            callbacks.incrementAndGet()
                            entered.complete(Unit)
                            unblock.await() // Deliberately noncooperative native presentation code.
                        }
                    }
                try {
                    withTimeout(10000) { entered.await() }
                    val observer = own(second.observeChannels()) { it.cancel() }
                    val state = ChannelState()
                    withContext(Dispatchers.Main) {
                        assertSame(Looper.getMainLooper(), Looper.myLooper())
                        state.apply(ChannelDelivery.Initial(observer.snapshot()))
                    }
                    assertTrue(
                        proof.renameChannel(
                            FfiProofServer.SECONDARY,
                            0u,
                            "changed while listener blocked",
                        )
                    )
                    withTimeout(10000) {
                        while (
                            state.rows.items.none { it.name == "changed while listener blocked" }
                        ) {
                            val update = checkNotNull(observer.next())
                            withContext(Dispatchers.Main) {
                                state.apply(ChannelDelivery.Change(update))
                            }
                        }
                    }
                    blocked.cancel()
                    assertFalse(blocked.isCompleted)
                    assertEquals(1, callbacks.get())
                } finally {
                    unblock.countDown()
                    blocked.cancelAndJoin()
                }
                assertEquals(1, callbacks.get())
            }
        }
    }

    @Test(timeout = 60000)
    fun failingKotlinCollectorRetiresItselfWithoutPoisoningANewOwner() = runBlocking {
        withProductionProof {
            val session = own(proof.login(FfiProofServer.PRIMARY))
            proof.waitOnline(session)
            supervisorScope {
                val failed =
                    async(Dispatchers.Default) {
                        session.channelDeliveries().collect { throw ListenerFailure() }
                    }
                val result = runCatching { withTimeout(10000) { failed.await() } }
                assertTrue(result.exceptionOrNull() is ListenerFailure)
            }
            val observer = own(session.observeChannels()) { it.cancel() }
            assertTrue(observer.snapshot().items.isNotEmpty())
            observer.cancel()
            assertEquals(null, observer.next())
        }
    }

    private class ListenerFailure : RuntimeException("intentional fixture listener failure")
}
