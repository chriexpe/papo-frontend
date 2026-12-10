package io.github.chriexpe.papo.compose

import android.graphics.Bitmap
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.unit.dp
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class EmbedPresentationTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun posterDecodesTheBoundedNativeReaderAndClosesItsPin() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val bytes = context.assets.open("demo/clip.mp4").use { it.readBytes() }
        var released = 0
        var reads = 0
        val bitmap = VideoPosters.decode {
            encodedMediaExtractor {
                EncodedMediaReader(
                    bytes.size.toLong(),
                    { offset, count ->
                        reads++
                        assertTrue(count <= EncodedMediaReader.MAX_READ_BYTES.toUInt())
                        bytes.copyOfRange(offset.toInt(), offset.toInt() + count.toInt())
                    },
                ) {
                    released++
                }
            }
        }
        try {
            assertEquals(640, bitmap.width)
            assertEquals(360, bitmap.height)
            assertTrue(reads > 0)
            assertEquals(1, released)
        } finally {
            bitmap.recycle()
        }
    }

    @Test
    fun changingPosterSourceLoadsAndDisplaysTheNewOriginal() {
        val source = mutableStateOf("first")
        val loaded = mutableListOf<String>()
        val red =
            Bitmap.createBitmap(80, 80, Bitmap.Config.ARGB_8888).apply {
                eraseColor(android.graphics.Color.RED)
            }
        val blue =
            Bitmap.createBitmap(80, 80, Bitmap.Config.ARGB_8888).apply {
                eraseColor(android.graphics.Color.BLUE)
            }
        compose.setContent {
            MaterialTheme {
                val current = source.value
                Box(Modifier.size(120.dp)) {
                    NativeVideoPoster(
                        current,
                        "source",
                        "Poster",
                        {
                            loaded.add(current)
                            if (current == "first") red else blue
                        },
                        {},
                    )
                }
            }
        }
        compose.waitUntil(5000) { loaded.contains("first") }
        compose.onNodeWithTag("video-poster-source").assertIsDisplayed()
        compose.runOnIdle { source.value = "second" }
        compose.waitUntil(5000) { loaded.contains("second") }
        compose.waitUntil(5000) {
            compose
                .onAllNodes(
                    hasTestTag("video-poster-source") and
                        SemanticsMatcher.expectValue(
                            SemanticsProperties.StateDescription,
                            ui(R.string.loaded),
                        )
                )
                .fetchSemanticsNodes()
                .isNotEmpty()
        }
        val pixels = compose.onNodeWithTag("video-poster-source").captureToImage().toPixelMap()
        assertEquals(
            android.graphics.Color.BLUE,
            pixels[pixels.width / 2, pixels.height / 2].toArgb(),
        )
    }
}
