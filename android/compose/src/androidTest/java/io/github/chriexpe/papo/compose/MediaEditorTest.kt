package io.github.chriexpe.papo.compose

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.*
import io.github.chriexpe.papo.core.*
import java.io.File
import org.junit.Assert.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test

class MediaEditorTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun localizedResources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    @Test
    fun cancellingTheSdkCropDoesNotApplyTentativeChanges() {
        var applied = false
        var dismissed = false
        compose.setContent {
            MaterialTheme {
                NativeImageEditor(
                    android.R.drawable.ic_menu_gallery,
                    "photo.png",
                    800,
                    400,
                    ImageEditPurpose.Attachment,
                    { dismissed = true },
                    { _, _ -> applied = true },
                )
            }
        }
        compose.onNodeWithTag("crop-zoom").performSemanticsAction(SemanticsActions.SetProgress) {
            it(2f)
        }
        compose.onNodeWithText(ui(R.string.cancel)).performClick()
        compose.runOnIdle {
            assertTrue(dismissed)
            assertFalse(applied)
        }
    }

    @Test
    fun reopeningAnUnchangedSdkCropReturnsItsExactOriginalPixels() {
        val original = FfiCropRect(317u, 103u, 17u, 29u)
        var applied: FfiCropRect? = null
        compose.setContent {
            MaterialTheme {
                NativeImageEditor(
                    android.R.drawable.ic_menu_gallery,
                    "photo.png",
                    1001,
                    801,
                    ImageEditPurpose.Attachment,
                    {},
                    { crop, _ -> applied = crop },
                    initialCrop = original,
                )
            }
        }
        compose.onNodeWithTag("save-media-edit").performClick()
        compose.runOnIdle { assertEquals(original, applied) }
    }

    @Test
    fun consecutiveDragsContinueFromTheCurrentCrop() {
        val original = FfiCropRect(200u, 100u, 400u, 200u)
        var applied: FfiCropRect? = null
        compose.setContent {
            MaterialTheme {
                NativeImageEditor(
                    android.R.drawable.ic_menu_gallery,
                    "photo.png",
                    800,
                    400,
                    ImageEditPurpose.Attachment,
                    {},
                    { crop, _ -> applied = crop },
                    initialCrop = original,
                )
            }
        }
        compose.onNodeWithTag("media-crop-area").performTouchInput {
            swipe(center, center + Offset(30f, 0f))
        }
        compose.onNodeWithTag("save-media-edit").performClick()
        compose.runOnIdle { assertTrue(applied!!.x < original.x) }
        val first = applied!!
        compose.onNodeWithTag("media-crop-area").performTouchInput {
            swipe(center, center + Offset(30f, 0f))
        }
        compose.onNodeWithTag("save-media-edit").performClick()
        compose.runOnIdle {
            assertTrue(applied!!.x < first.x)
            assertEquals(original.width, applied!!.width)
        }
    }

    @Test
    fun anonymizeKeepsTheChosenRandomFilenameAcrossApplyAndReopen() {
        val original = attachmentOptionsFixture()
        var current by mutableStateOf(original)
        var shown by mutableStateOf(true)
        compose.setContent {
            MaterialTheme {
                if (shown)
                    SdkAttachmentOptions(
                        current,
                        {
                            current = it
                            shown = false
                        },
                        {},
                        FfiAttachmentInspection.Image(
                            FfiImageInfo(FfiImageFormat.PNG, 800u, 400u, false)
                        ),
                    )
            }
        }
        compose.onNodeWithTag("attachment-metadata/REQUIRED").performClick()
        compose.onNodeWithTag("attachment-random-name").assertIsOn().assertIsNotEnabled()
        compose.onNodeWithTag("attachment-apply").performClick()
        var chosen = ""
        compose.runOnIdle {
            chosen = current.filename
            assertFalse(chosen == original.filename)
            assertTrue(current.edit.randomName && current.edit.randomNameChosen)
            shown = true
        }
        compose.onNodeWithTag("attachment-filename").assertTextContains(chosen)
        compose.onNodeWithTag("attachment-apply").performClick()
        compose.runOnIdle { assertEquals(chosen, current.filename) }
    }

    @Test
    fun cancellingOptionsDoesNotChangeTheOriginalFilenameOrPrivacy() {
        val original = attachmentOptionsFixture()
        var applied: FfiOutgoingAttachment? = null
        compose.setContent {
            MaterialTheme {
                SdkAttachmentOptions(original, { applied = it }, {}, FfiAttachmentInspection.Other)
            }
        }
        compose.onNodeWithTag("attachment-filename").performTextReplacement("tentative.txt")
        compose.onNodeWithText(ui(R.string.cancel)).performClick()
        compose.runOnIdle {
            assertNull(applied)
            assertEquals("photo.png", original.filename)
            assertEquals(FfiAnonymize.OFF, original.edit.anonymize)
        }
    }

    @Test
    fun documentOptionsKeepRenameAndSpoilerWithoutImageControls() {
        val original = attachmentOptionsFixture().copy(filename = "notes.txt")
        var applied: FfiOutgoingAttachment? = null
        compose.setContent {
            MaterialTheme {
                SdkAttachmentOptions(original, { applied = it }, {}, FfiAttachmentInspection.Other)
            }
        }
        compose.onNodeWithTag("attachment-edit-image").assertDoesNotExist()
        compose.onNodeWithTag("attachment-random-name").assertDoesNotExist()
        compose.onNodeWithTag("attachment-filename").performTextReplacement("renamed.txt")
        compose.onNodeWithTag("attachment-spoiler").performClick()
        compose.onNodeWithTag("attachment-apply").performClick()
        compose.runOnIdle {
            assertEquals("renamed.txt", applied?.filename)
            assertTrue(applied!!.spoiler)
        }
    }

    @Test
    fun unsupportedRequiredPrivacyNeedsAnExplicitKeepMetadataChoice() {
        val original =
            attachmentOptionsFixture().let {
                it.copy(edit = it.edit.copy(anonymize = FfiAnonymize.REQUIRED))
            }
        var applied: FfiOutgoingAttachment? = null
        compose.setContent {
            MaterialTheme {
                SdkAttachmentOptions(original, { applied = it }, {}, FfiAttachmentInspection.Other)
            }
        }
        compose.onNodeWithTag("attachment-apply").assertIsNotEnabled()
        compose.onNodeWithTag("attachment-keep-metadata").performClick()
        compose.onNodeWithTag("attachment-apply").performClick()
        compose.runOnIdle { assertEquals(FfiAnonymize.OFF, applied?.edit?.anonymize) }
    }

    private fun attachmentOptionsFixture() =
        FfiOutgoingAttachment(
            "photo.png",
            FfiAttachmentPayload.Released,
            defaultAttachmentEdit().copy(anonymize = FfiAnonymize.OFF),
            false,
        )

    @Test
    fun cropGeometryStaysBoundedAndMatchesTheVisibleAspect() {
        val random = kotlin.random.Random(714)
        repeat(1000) {
            val width = random.nextInt(1, 10000)
            val height = random.nextInt(1, 10000)
            val aspect = listOf(1f, 3f, 16f / 9, width.toFloat() / height).random(random)
            val crop =
                mediaCrop(
                    width,
                    height,
                    aspect,
                    random.nextFloat() * 8,
                    random.nextFloat() * 4 - 2,
                    random.nextFloat() * 4 - 2,
                )
            assertTrue(crop.x >= -.00001f && crop.y >= -.00001f)
            assertTrue(crop.x + crop.width <= 1.00001f && crop.y + crop.height <= 1.00001f)
            assertEquals(
                aspect.toDouble(),
                (crop.width * width / (crop.height * height)).toDouble(),
                aspect * .0001,
            )
        }
    }

    @Test
    fun exportedCropUsesTheSameSourceRegionAsThePreviewAndPreservesTheOriginal() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val input = File.createTempFile("crop-test-", ".png", context.cacheDir)
        val bitmap =
            android.graphics.Bitmap.createBitmap(400, 200, android.graphics.Bitmap.Config.ARGB_8888)
        for (y in 0 until 200) for (x in 0 until 400) bitmap.setPixel(
            x,
            y,
            if (x < 200) android.graphics.Color.RED else android.graphics.Color.BLUE,
        )
        input.outputStream().use {
            bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it)
        }
        bitmap.recycle()
        val original = input.readBytes()
        try {
            val dimensions = inspectMediaImage(input.absolutePath)
            assertEquals(400u, dimensions.width)
            assertEquals(200u, dimensions.height)
            val crop = mediaCrop(400, 200, 1f, 1f, 1f, .5f)
            val output = prepareMediaImage(input.absolutePath, crop, MediaEditPurpose.AVATAR)
            assertEquals(200u, output.width)
            assertEquals(200u, output.height)
            assertTrue(output.bytes <= 2uL * 1024u * 1024u)
            val bytes = android.util.Base64.decode(output.blob, android.util.Base64.DEFAULT)
            val exported = android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
            assertEquals(android.graphics.Color.BLUE, exported.getPixel(100, 100))
            exported.recycle()
            assertArrayEquals(original, input.readBytes())
        } finally {
            input.delete()
        }
    }
}
