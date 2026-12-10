package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.unit.dp
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test

class NativeGestureUiTest {
    @get:Rule val compose = createComposeRule()
    private val target = mutableIntStateOf(1)
    private val replies = mutableListOf<Int>()

    @Before
    fun content() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
        compose.setContent {
            MaterialTheme {
                val current = target.intValue
                Box(Modifier.width(320.dp)) {
                    SwipeToReply("row", true, { replies.add(current) }) {
                        Box(Modifier.fillMaxWidth().height(140.dp).testTag("row")) {
                            Text("Message")
                        }
                    }
                }
            }
        }
    }

    @Test
    fun shortVerticalAndRightwardSwipesDoNotReply() {
        val row = compose.onNodeWithTag("row")
        val pixels =
            InstrumentationRegistry.getInstrumentation()
                .targetContext
                .resources
                .displayMetrics
                .density
        row.performTouchInput { swipe(center, center.copy(x = center.x - 28 * pixels), 300) }
        row.performTouchInput { swipeRight() }
        row.performTouchInput { swipeDown() }
        compose.runOnIdle { assertTrue(replies.isEmpty()) }
    }

    @Test
    fun leftwardReplyCommitsOnlyOnReleaseWithTheCurrentHandler() {
        val row = compose.onNodeWithTag("row")
        val pixels =
            InstrumentationRegistry.getInstrumentation()
                .targetContext
                .resources
                .displayMetrics
                .density
        compose.runOnIdle { target.intValue = 2 }
        row.performTouchInput {
            down(center)
            moveBy(Offset(-80 * pixels, 0f))
        }
        compose.runOnIdle { assertTrue(replies.isEmpty()) }
        row.performTouchInput { up() }
        compose.runOnIdle { assertEquals(listOf(2), replies) }
    }
}
