package io.github.chriexpe.papo.compose

import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.*
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test

class SdkExpressionUiTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun localizedResources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    @Test
    fun aFavoriteCapacityFailureShowsRecoveryWithoutClaimingTheGifWasSaved() {
        var attempts = 0
        compose.setContent {
            MaterialTheme {
                SdkGifStar(favorite = false, enabled = true) {
                    attempts++
                    throw FfiOwnedGifException.Capacity(100uL, 101uL)
                }
            }
        }
        compose.onNodeWithContentDescription(ui(R.string.favorite_gif)).performClick()
        compose.onNodeWithText(ui(R.string.sdk_owned_gif_storage_full)).assertExists()
        compose.onNodeWithText(ui(R.string.close)).performClick()
        compose
            .onNodeWithContentDescription(ui(R.string.favorite_gif))
            .assertIsEnabled()
            .assert(
                SemanticsMatcher.expectValue(
                    SemanticsProperties.StateDescription,
                    ui(R.string.not_favorite),
                )
            )
            .performClick()
        compose.runOnIdle { assertEquals(2, attempts) }
    }
}
