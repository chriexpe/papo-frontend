package com.papo.sdk

import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

/** An SDK failure inside a lifecycle-bound collector is a value, never an uncaught crash. */
@OptIn(ExperimentalCoroutinesApi::class)
class LifecycleFailureTest {
    private val main = UnconfinedTestDispatcher()

    @Before fun useTestMain() = Dispatchers.setMain(main)

    @After fun restoreMain() = Dispatchers.resetMain()

    private class Owner : LifecycleOwner {
        val registry = LifecycleRegistry.createUnsafe(this)
        override val lifecycle: Lifecycle
            get() = registry
    }

    @Test
    fun a_failing_source_reaches_onFailure_and_ends_the_collection() =
        runTest(main) {
            val owner = Owner()
            owner.registry.currentState = Lifecycle.State.STARTED
            val failures = mutableListOf<Exception>()
            val applied = mutableListOf<Int>()
            val job = flow {
                emit(1)
                throw IllegalStateException("closed after shutdown")
            }
                .collectWhileActive(owner, onFailure = { failures += it }) { applied += it }
            job.join()
            assertEquals(listOf(1), applied)
            assertEquals(1, failures.size)
            assertTrue(failures.single() is IllegalStateException)
            owner.registry.currentState = Lifecycle.State.DESTROYED
        }

    @Test
    fun a_failing_apply_reaches_onFailure() =
        runTest(main) {
            val owner = Owner()
            owner.registry.currentState = Lifecycle.State.STARTED
            val failures = mutableListOf<Exception>()
            val job = flow {
                emit(1)
            }
                .collectWhileActive(owner, onFailure = { failures += it }) {
                    throw IllegalArgumentException("state refused the batch")
                }
            job.join()
            assertTrue(failures.single() is IllegalArgumentException)
            owner.registry.currentState = Lifecycle.State.DESTROYED
        }

    @Test
    fun leaving_the_lifecycle_is_not_a_failure() =
        runTest(main) {
            val owner = Owner()
            owner.registry.currentState = Lifecycle.State.STARTED
            val failures = mutableListOf<Exception>()
            val job =
                flow<Int> { kotlinx.coroutines.awaitCancellation() }
                    .collectWhileActive(owner, onFailure = { failures += it }) {}
            owner.registry.currentState = Lifecycle.State.DESTROYED
            job.join()
            assertTrue(failures.isEmpty())
        }
}
