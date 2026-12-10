package io.github.chriexpe.papo.compose

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import dev.chrisbanes.haze.HazeState
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** Original production forms, without a replacement SDK proof application or transport fixture. */
class AccountEntryUiTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun resources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    @Test
    fun registrationSubmitCapturesOriginalInputAndClearsOnlyThePassword() {
        val registration = mutableStateOf(false)
        val busy = mutableStateOf(false)
        val submitted = mutableListOf<Triple<String, String, Boolean>>()
        compose.setContent {
            MaterialTheme {
                AuthenticationForm(
                    identity = "entry",
                    name = "Community",
                    address = "",
                    fields = SignInFields.ACCOUNT,
                    busy = busy.value,
                    error = "",
                    registration = registration.value,
                    onRegistration = { registration.value = it },
                    onBack = {},
                    onSwitch = {},
                    onRecovery = {},
                    onSubmit = { username, password ->
                        submitted += Triple(username, password, registration.value)
                        busy.value = true
                    },
                )
            }
        }
        compose.onNodeWithTag("sign-in-username").performTextInput("member")
        compose.onNodeWithTag("sign-in-password").performTextInput("temporary-input")
        compose
            .onNodeWithText(ui(R.string.new_here_create_an_account))
            .performScrollTo()
            .performClick()
        compose.onNodeWithTag("sign-in-submit").performScrollTo().performClick()
        compose.runOnIdle {
            assertEquals(listOf(Triple("member", "temporary-input", true)), submitted)
        }
        compose.onNodeWithTag("sign-in-submit").assertIsNotEnabled()
        compose.runOnIdle { busy.value = false }
        assertEquals(
            "",
            compose
                .onNodeWithTag("sign-in-password")
                .fetchSemanticsNode()
                .config[SemanticsProperties.EditableText]
                .text,
        )
        assertEquals(
            "member",
            compose
                .onNodeWithTag("sign-in-username")
                .fetchSemanticsNode()
                .config[SemanticsProperties.EditableText]
                .text,
        )
        compose
            .onNodeWithText(ui(R.string.already_have_an_account_sign_in))
            .performScrollTo()
            .performClick()
        compose.onNodeWithTag("sign-in-submit").assertTextEquals(ui(R.string.sign_in))
    }

    @Test
    fun originalAccountLinksKeepRecoverySwitchAndBackAsSeparateActions() {
        val destinations = mutableListOf<String>()
        compose.setContent {
            MaterialTheme {
                AuthenticationForm(
                    identity = "entry",
                    name = "Community",
                    address = "",
                    fields = SignInFields.ACCOUNT,
                    busy = false,
                    error = "",
                    registration = false,
                    onRegistration = {},
                    onBack = { destinations += "servers" },
                    onSwitch = { destinations += "add" },
                    onRecovery = { destinations += "recovery" },
                    onSubmit = { _, _ -> },
                )
            }
        }
        compose.onNodeWithText(ui(R.string.use_a_recovery_link)).performScrollTo().performClick()
        compose
            .onNodeWithText(ui(R.string.connect_to_another_server))
            .performScrollTo()
            .performClick()
        compose.onNodeWithText(ui(R.string.your_servers)).performScrollTo().performClick()
        compose.runOnIdle { assertEquals(listOf("recovery", "add", "servers"), destinations) }
    }

    @Test
    fun unavailableSharedRecoveryKeepsTheOriginalDialogAndNeverClaimsSuccess() {
        compose.setContent {
            MaterialTheme {
                CompositionLocalProvider(LocalHaze provides HazeState()) {
                    SdkAccountRecovery(
                        initialLink = "uninterpreted recovery input",
                        initialServer = "explicit server input",
                        onDismiss = {},
                    )
                }
            }
        }
        compose.onNodeWithTag("recovery-password").performTextInput("temporary-input")
        compose.onNodeWithTag("recovery-confirmation").performTextInput("temporary-input")
        compose.onNodeWithTag("recover-account").performScrollTo().performClick()
        compose
            .onNodeWithTag("recovery-error")
            .assertTextEquals(ui(R.string.sdk_recovery_link_unavailable))
        compose.onNodeWithTag("account-recovery").assertExists()
        compose.onNodeWithTag("recovery-link").assertExists()
        compose.onNodeWithTag("recovery-server").assertExists()
        compose.onNodeWithText(ui(R.string.password_updated)).assertDoesNotExist()
        compose.onNodeWithText(ui(R.string.back_to_sign_in)).assertDoesNotExist()
    }
}
