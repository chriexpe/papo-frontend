package io.github.chriexpe.papo.compose

import android.graphics.drawable.ColorDrawable
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import dev.chrisbanes.haze.HazeState
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** Production native administration controls; no alternate application or fake domain authority. */
class AdministrationUiTest {
    @get:Rule val compose = createComposeRule()

    @Before
    fun resources() {
        AppLanguage.update(InstrumentationRegistry.getInstrumentation().targetContext)
    }

    @Test
    fun anUncertainDeletionCannotBeReplayedButItsConfirmationCanBeDismissed() {
        var deleted = 0
        var dismissed = 0
        compose.setContent {
            MaterialTheme {
                AdministrationDelete(
                    title = ui(R.string.delete_channel),
                    text = ui(R.string.this_permanently_deletes_the_channel_and_its_messages),
                    busy = false,
                    onDismiss = { dismissed++ },
                    error = ui(R.string.sdk_settings_outcome_unknown),
                    confirmEnabled = false,
                ) {
                    deleted++
                }
            }
        }
        compose.onNodeWithText(ui(R.string.sdk_settings_outcome_unknown)).assertIsDisplayed()
        compose.onNodeWithText(ui(R.string.delete)).assertIsNotEnabled()
        compose.onNodeWithText(ui(R.string.cancel)).assertIsEnabled().performClick()
        compose.runOnIdle {
            assertEquals(0, deleted)
            assertEquals(1, dismissed)
        }
    }

    @Test
    fun missingRolePermissionEvidenceDoesNotSeedAnAllFalseReplacement() {
        compose.setContent {
            MaterialTheme {
                CompositionLocalProvider(LocalHaze provides HazeState()) {
                    NativeRoleAdministrationEditor(
                        existing = NativeAdministrationRoleDisplay("role", "Reviewers"),
                        people = emptyList(),
                        ready = true,
                        ui = NativeAdministrationPageDisplay(false, false, ""),
                        id = "role",
                        onDirty = {},
                        onSaved = {},
                        onSave = { _, _, _, _ -> error("No replacement may be submitted") },
                        onDelete = {},
                        open = { _, _ -> },
                    )
                }
            }
        }
        compose.onNodeWithText(ui(R.string.role_edit_requires_refresh)).assertIsDisplayed()
        compose.onNodeWithTag("save-role").assertDoesNotExist()
    }

    @Test
    fun anUncertainImageSaveKeepsTheNativeCancelControlUsable() {
        var dismissed = 0
        compose.setContent {
            MaterialTheme {
                NativeImageEditor(
                    source = ColorDrawable(android.graphics.Color.GRAY),
                    filename = "picture.png",
                    sourceWidth = 64,
                    sourceHeight = 64,
                    purpose = ImageEditPurpose.ServerIcon,
                    onDismiss = { dismissed++ },
                    onApply = { _, _ -> error("No replay may be submitted") },
                    error = ui(R.string.sdk_settings_outcome_unknown),
                    applyEnabled = false,
                )
            }
        }
        compose.onNodeWithTag("save-media-edit").assertIsNotEnabled()
        compose.onNodeWithText(ui(R.string.cancel)).assertIsEnabled().performClick()
        compose.runOnIdle { assertEquals(1, dismissed) }
    }

    @Test
    fun aLateAcknowledgmentCannotPopANewerNativeDestination() {
        val account = Any()
        var busy by mutableStateOf(false)
        var acknowledged: (() -> Unit)? = null
        compose.setContent {
            MaterialTheme {
                NativeServerSettingsSheet(
                    account,
                    true,
                    {},
                    page = { route, _, _, _, saved, open ->
                        sdkAdministrationStatus(busy, false, "", true, { null }, {}, {})
                        Column {
                            Text(route, Modifier.testTag("current-admin-route"))
                            Button(onClick = { open("Channel/original", "") }) {
                                Text("Open original")
                            }
                            Button(onClick = { acknowledged = saved }) { Text("Capture save") }
                            Button(onClick = { open("Access/newer", "") }) {
                                Text("Open newer")
                            }
                        }
                    },
                    token = {},
                )
            }
        }
        compose.onNodeWithText("Open original").performClick()
        compose.onNodeWithText("Capture save").performClick()
        compose.runOnIdle { busy = true }
        compose.onNodeWithText("Open newer").performClick()
        compose.onNodeWithTag("current-admin-route").assertTextEquals("Channel/original")
        compose.runOnIdle { busy = false }
        compose.onNodeWithText("Open newer").performClick()
        compose.runOnIdle { checkNotNull(acknowledged).invoke() }
        compose.onNodeWithTag("current-admin-route").assertTextEquals("Access/newer")
    }
}
