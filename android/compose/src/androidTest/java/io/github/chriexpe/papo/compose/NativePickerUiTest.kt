package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class NativePickerUiTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun floatingPickerCollapseReleaseDoesNotRewindToExpandedHeight() {
        compose.setContent {
            MaterialTheme {
                NativeFloatingEmojiPicker(false, Modifier.fillMaxSize()) { modifier, _ ->
                    Box(modifier) { Text("Picker content") }
                }
            }
        }
        val panel = compose.onNodeWithTag("floating-emoji-picker")
        val compact = panel.fetchSemanticsNode().boundsInRoot
        val density =
            InstrumentationRegistry.getInstrumentation()
                .targetContext
                .resources
                .displayMetrics
                .density
        val handleY = 12f * density
        panel.performTouchInput {
            swipe(
                androidx.compose.ui.geometry.Offset(width / 2f, handleY),
                androidx.compose.ui.geometry.Offset(width / 2f, handleY - compact.height * 1.2f),
                600,
            )
        }
        compose.waitForIdle()
        val expanded = panel.fetchSemanticsNode().boundsInRoot
        assertTrue(expanded.height > compact.height * 1.5f)
        compose.mainClock.autoAdvance = false
        try {
            panel.performTouchInput {
                down(androidx.compose.ui.geometry.Offset(width / 2f, handleY))
                moveBy(androidx.compose.ui.geometry.Offset(0f, 24f * density))
            }
            compose.mainClock.advanceTimeByFrame()
            panel.performTouchInput {
                moveBy(androidx.compose.ui.geometry.Offset(0f, expanded.height - compact.height))
            }
            compose.mainClock.advanceTimeByFrame()
            val beforeRelease = panel.fetchSemanticsNode().boundsInRoot.height
            panel.performTouchInput { up() }
            compose.mainClock.advanceTimeByFrame()
            val afterRelease = panel.fetchSemanticsNode().boundsInRoot.height
            assertTrue(
                "Release must not restore the old expanded endpoint",
                afterRelease < beforeRelease + 24f * density,
            )
        } finally {
            compose.mainClock.autoAdvance = true
        }
        compose.waitForIdle()
        assertEquals(compact.height, panel.fetchSemanticsNode().boundsInRoot.height, 1f)
    }
}
