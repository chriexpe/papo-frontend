@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*

/**
 * Original native administration presentation; shared state and commands are supplied by the
 * caller.
 */
internal fun nativeServerSettingEntries(
    server: NativeAdministrationServerDisplay,
    channels: List<NativeAdministrationChannelDisplay>,
): List<SettingEntry> = buildList {
    val p = server.capabilities
    if (p.manageServer == true) {
        add(
            SettingEntry(
                "server-name",
                "General",
                ui(R.string.server_name),
                server.name,
                "rename general",
            )
        )
        add(
            SettingEntry(
                "server-icon",
                "General",
                ui(R.string.server_picture),
                ui(R.string.crop_and_update_the_server_icon),
                "photo avatar image",
            )
        )
        add(
            SettingEntry(
                "server-access",
                "General",
                ui(R.string.server_access),
                ui(R.string.public_or_password_protected),
                "private password",
            )
        )
        if (server.serverPublic == false)
            add(
                SettingEntry(
                    "server-password",
                    "General",
                    ui(R.string.server_password),
                    ui(R.string.change_the_server_s_access_password),
                    "private security",
                )
            )
        add(
            SettingEntry(
                "stickers",
                "Stickers",
                ui(R.string.server_stickers),
                ui(R.string.add_animated_or_static_stickers),
                "emoji GIF images delete",
            )
        )
        add(
            SettingEntry(
                "audit",
                "Audit",
                ui(R.string.audit_log),
                ui(R.string.who_changed_what),
                "activity history deleted messages actor channel date",
            )
        )
    }
    if (p.manageWebhooks == true) {
        add(
            SettingEntry(
                "webhooks",
                "Webhooks",
                ui(R.string.webhooks),
                ui(R.string.webhooks_summary),
                ui(R.string.webhooks_keywords),
            )
        )
    }
    if (p.manageChannels == true) {
        add(
            SettingEntry(
                "create-channel",
                "Channels",
                ui(R.string.create_channel),
                ui(R.string.text_and_voice_channels),
                "new",
            )
        )
        add(
            SettingEntry(
                "create-category",
                "Channels",
                ui(R.string.create_category),
                ui(R.string.group_server_channels),
                "new",
            )
        )
        add(
            SettingEntry(
                "reorder",
                "Channels",
                ui(R.string.channel_order),
                ui(R.string.move_channels_and_categories),
                "reorder organize",
            )
        )
        channels.forEach { channel ->
            add(
                SettingEntry(
                    "channel-name",
                    "Channel/${channel.id}",
                    "${channel.name}: name",
                    ui(R.string.rename_this_channel),
                    "channel",
                )
            )
            if (channel.kind != "category")
                add(
                    SettingEntry(
                        "channel-topic",
                        "Channel/${channel.id}",
                        "${channel.name}: description",
                        channel.topic.ifBlank { ui(R.string.channel_topic) },
                        ui(R.string.topic_channel),
                    )
                )
            add(
                SettingEntry(
                    "channel-delete",
                    "Channel/${channel.id}",
                    "Delete ${channel.name}",
                    ui(R.string.permanently_delete_this_channel),
                    "remove channel",
                )
            )
            if (channel.kind != "category")
                add(
                    SettingEntry(
                        "channel-access",
                        "Access/${channel.id}",
                        ui(R.string.access_to_1_s, channel.name),
                        ui(R.string.role_permissions),
                        "read send voice channel",
                    )
                )
        }
    }
    if (p.manageRoles == true) {
        add(
            SettingEntry(
                "create-role",
                "Roles",
                ui(R.string.create_role),
                ui(R.string.name_color_and_permissions),
                "new tag",
            )
        )
        server.roles.forEach { role ->
            add(
                SettingEntry(
                    "role-name",
                    "Role/${role.id}",
                    "${role.name}: name",
                    ui(R.string.rename_this_role),
                    "tag",
                )
            )
            add(
                SettingEntry(
                    "role-color",
                    "Role/${role.id}",
                    "${role.name}: color",
                    ui(R.string.set_a_nickname_color),
                    "hex tag",
                )
            )
            listOf(
                    "manage-server" to ui(R.string.manage_server),
                    "manage-channels" to ui(R.string.manage_channels),
                    "manage-roles" to ui(R.string.manage_roles),
                    "manage-webhooks" to ui(R.string.manage_webhooks),
                    "ban-members" to ui(R.string.ban_people),
                    "pin-message" to ui(R.string.pin_messages),
                    "everyone-message" to ui(R.string.mention_everyone),
                    "send-attachment" to ui(R.string.send_attachments),
                )
                .forEach { (id, label) ->
                    add(
                        SettingEntry(
                            "role-$id",
                            "Role/${role.id}",
                            "${role.name}: $label",
                            ui(R.string.role_permission),
                            "permissions",
                        )
                    )
                }
            add(
                SettingEntry(
                    "role-delete",
                    "Role/${role.id}",
                    "Delete ${role.name}",
                    ui(R.string.remove_this_role_and_its_channel_rules),
                    "delete tag",
                )
            )
            add(
                SettingEntry(
                    "role-members",
                    "RolePeople/${role.id}",
                    ui(R.string.people_with_1_s, role.name),
                    ui(R.string.assign_or_remove_this_role),
                    "member tag",
                )
            )
        }
    }
    if (p.canBanMembers == true)
        add(
            SettingEntry(
                "people",
                "People",
                ui(R.string.people_and_moderation),
                ui(R.string.ban_or_restore_server_access),
                "members unban",
            )
        )
}
