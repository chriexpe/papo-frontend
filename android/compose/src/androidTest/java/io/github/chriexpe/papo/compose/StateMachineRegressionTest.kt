package io.github.chriexpe.papo.compose

import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class StateMachineRegressionTest {
    @Test
    fun navigationTerminalOnlyUnlocksTheMatchingActiveJump() {
        var phase: ViewportPhase = ViewportPhase.Free(following = true)
        phase = reduceViewport(phase, ViewportEvent.JumpRequested(9uL, "target"))
        phase = reduceViewport(phase, ViewportEvent.Terminal(8uL, NavigationResult.Failed))
        assertTrue(phase.locked)
        phase = reduceViewport(phase, ViewportEvent.Terminal(9uL, NavigationResult.Located))
        assertTrue(phase.locked)
        phase = reduceViewport(phase, ViewportEvent.Terminal(9uL, NavigationResult.Unavailable))
        assertEquals(ViewportPhase.Free(following = true), phase)
        phase = reduceViewport(phase, ViewportEvent.LatestRequested)
        phase = reduceViewport(phase, ViewportEvent.Terminal(10uL, NavigationResult.Cancelled))
        assertEquals(ViewportPhase.ReturningToLatest, phase)
        phase = reduceViewport(phase, ViewportEvent.Settled)
        assertTrue(viewportCanReport(phase))
    }
}
