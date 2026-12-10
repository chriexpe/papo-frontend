package io.github.chriexpe.papo.compose

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test

class SdkEmbedUiTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun localizedResources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    @Test
    fun protectedCardsStayUnchangedUntilRemovalIsConfirmedAndCanBeKeptAgain() {
        compose.setContent {
            var replacement by remember { mutableStateOf<List<FfiEmbedInput>?>(null) }
            MaterialTheme {
                SdkEmbedReplacementControls(
                    original = null,
                    protectedMedia = true,
                    replacement = replacement,
                    enabled = true,
                    onEdit = { error("Protected received cards must not enter the editor") },
                    onKeep = { replacement = null },
                    onRemove = { replacement = emptyList() },
                )
            }
        }
        compose.onNodeWithText(ui(R.string.embed_editor_title)).assertIsNotEnabled()
        compose.onNodeWithText(ui(R.string.sdk_embed_kept)).assertExists()
        compose.onNodeWithText(ui(R.string.sdk_embed_remove_all)).performClick()
        compose.onNodeWithText(ui(R.string.sdk_embed_remove_confirm)).assertExists()
        compose.onNodeWithText(ui(R.string.cancel)).performClick()
        compose.onNodeWithText(ui(R.string.sdk_embed_kept)).assertExists()
        compose.onNodeWithText(ui(R.string.sdk_embed_remove_all)).performClick()
        compose.onNodeWithText(ui(R.string.remove)).performClick()
        compose.onNodeWithText(ui(R.string.sdk_embed_cleared)).assertExists()
        compose.onNodeWithText(ui(R.string.sdk_embed_keep)).performClick()
        compose.onNodeWithText(ui(R.string.sdk_embed_kept)).assertExists()
    }
}
