package io.github.chriexpe.papo.compose

import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test

class SdkContentUiTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun localizedResources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    @Test
    fun aSharedSpoilerStartsConcealedAndRevealsOnlyOnTap() {
        compose.setContent {
            MaterialTheme {
                MessageInlines(
                    listOf(
                        FfiInline.Text("visible ", FfiTextStyle(false, false, false), null),
                        FfiInline.Spoiler(
                            listOf(
                                FfiInline.Text(
                                    "private answer",
                                    FfiTextStyle(false, false, false),
                                    null,
                                )
                            )
                        ),
                    ),
                    session = null,
                )
            }
        }
        compose.onNodeWithText("private answer", substring = true).assertDoesNotExist()
        compose.onNodeWithText(ui(R.string.attachment_spoiler), substring = true).performClick()
        compose.onNodeWithText("private answer", substring = true).assertExists()
    }

    @Test
    fun inlineCodeAndUnresolvedTokensKeepTheirLiteralText() {
        compose.setContent {
            MaterialTheme {
                MessageInlines(
                    listOf(
                        FfiInline.Code("@everyone **literal**"),
                        FfiInline.CustomEmoji("missing", ":missing:"),
                    ),
                    session = null,
                )
            }
        }
        compose.onNodeWithText("@everyone **literal**:missing:").assertExists()
    }
}
