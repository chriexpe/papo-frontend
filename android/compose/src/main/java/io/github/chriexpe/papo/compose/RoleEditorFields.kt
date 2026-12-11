@file:OptIn(
    androidx.compose.material3.ExperimentalMaterial3Api::class,
    androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiRolePermissions

@Composable
internal fun RoleColorEditor(
    color: String,
    colorValid: Boolean,
    enabled: Boolean,
    onChange: (String) -> Unit,
) {
    SettingsCard {
        Column(
            Modifier.padding(16.dp).then(settingTarget("role-color")),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            SettingsLabel(ui(R.string.color))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ROLE_SWATCHES.forEach { value ->
                    FilterChip(
                        color.equals(value, true),
                        { onChange(value) },
                        label = {
                            Box(Modifier.size(22.dp).background(roleColor(value), CircleShape))
                        },
                        enabled = enabled,
                        modifier =
                            Modifier.semantics {
                                contentDescription = ui(R.string.color_value, value)
                            },
                    )
                }
                FilterChip(
                    color.isEmpty(),
                    { onChange("") },
                    label = { Text(ui(R.string.default_color)) },
                    enabled = enabled,
                )
            }
            OutlinedTextField(
                color,
                onChange,
                Modifier.fillMaxWidth(),
                label = { Text(ui(R.string.hex_color)) },
                placeholder = { Text("#RRGGBB") },
                singleLine = true,
                enabled = enabled,
                isError = !colorValid,
            )
        }
    }
}

@Composable
internal fun RolePermissionsEditor(
    permissions: FfiRolePermissions,
    enabled: Boolean,
    onChange: (FfiRolePermissions) -> Unit,
) {
    SettingsCard {
        Column(Modifier.padding(horizontal = 16.dp)) {
            SettingsLabel(ui(R.string.permissions))
            AdministrationToggle(
                ui(R.string.manage_server),
                permissions.manageServer == true,
                enabled,
                target = "role-manage-server",
            ) {
                onChange(permissions.copy(manageServer = it))
            }
            AdministrationToggle(
                ui(R.string.manage_channels),
                permissions.manageChannels == true,
                enabled,
                target = "role-manage-channels",
            ) {
                onChange(permissions.copy(manageChannels = it))
            }
            AdministrationToggle(
                ui(R.string.manage_roles),
                permissions.manageRoles == true,
                enabled,
                target = "role-manage-roles",
            ) {
                onChange(permissions.copy(manageRoles = it))
            }
            AdministrationToggle(
                ui(R.string.manage_webhooks),
                permissions.manageWebhooks == true,
                enabled,
                target = "role-manage-webhooks",
            ) {
                onChange(permissions.copy(manageWebhooks = it))
            }
            AdministrationToggle(
                ui(R.string.ban_people),
                permissions.banMembers == true,
                enabled,
                target = "role-ban-members",
            ) {
                onChange(permissions.copy(banMembers = it))
            }
            AdministrationToggle(
                ui(R.string.pin_messages),
                permissions.pinMessage == true,
                enabled,
                target = "role-pin-message",
            ) {
                onChange(permissions.copy(pinMessage = it))
            }
            AdministrationToggle(
                ui(R.string.mention_everyone),
                permissions.everyoneMessage == true,
                enabled,
                target = "role-everyone-message",
            ) {
                onChange(permissions.copy(everyoneMessage = it))
            }
            AdministrationToggle(
                ui(R.string.send_attachments),
                permissions.sendAttachment == true,
                enabled,
                target = "role-send-attachment",
            ) {
                onChange(permissions.copy(sendAttachment = it))
            }
        }
    }
}
