package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiChannelKind
import com.papo.sdk.generated.FfiServerCapabilities

/** One searchable setting: the page it is on, that page's subject, and the field it highlights. */
internal class ServerSettingHit(
    val page: ServerPage,
    val subject: String,
    val entry: SettingEntry,
)

/** The overview's search field (as before). */
@Composable
internal fun ServerSettingsSearchField(query: String, onQuery: (String) -> Unit) {
    OutlinedTextField(
        query,
        onQuery,
        Modifier.fillMaxWidth().testTag("server-settings-search"),
        singleLine = true,
        placeholder = { Text(ui(R.string.search_server_settings)) },
        leadingIcon = { Icon(Icons.Outlined.Search, null) },
        trailingIcon = {
            if (query.isNotBlank())
                IconButton(onClick = { onQuery("") }) {
                    Icon(Icons.Outlined.Close, ui(R.string.clear_server_settings_search))
                }
        },
        shape = RoundedCornerShape(28.dp),
    )
}

/** The settings matching every word of [query], each opening its page at its field. */
internal fun LazyListScope.serverSettingsResults(
    hits: List<ServerSettingHit>,
    query: String,
    open: (ServerSettingHit) -> Unit,
) {
    val words = searchFold(query).trim().split(Regex("\\s+")).filter { it.isNotBlank() }
    val matches = hits.filter { hit ->
        val entry = hit.entry
        val text = searchFold("${entry.title} ${hit.page.name} ${entry.summary} ${entry.keywords}")
        words.all(text::contains)
    }
    items(matches, key = { "${it.page}/${it.subject}/${it.entry.id}" }) { hit ->
        SettingsCard {
            SettingsLink(hit.entry.title, hit.entry.summary, Icons.Outlined.Tune, { open(hit) })
        }
    }
    if (matches.isEmpty())
        item {
            Text(
                ui(R.string.no_matching_settings),
                Modifier.padding(16.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
}

/** Every setting the account may change here, in legacy's words and order. */
internal fun serverSettingHits(
    scope: AccountScope,
    can: FfiServerCapabilities?,
): List<ServerSettingHit> = buildList {
    if (can == null) return@buildList
    fun add(
        page: ServerPage,
        subject: String,
        id: String,
        title: String,
        summary: String,
        keywords: String,
    ) = add(ServerSettingHit(page, subject, SettingEntry(id, page.name, title, summary, keywords)))
    val server = scope.metadata?.server
    if (can.manageServer) {
        add(
            ServerPage.General,
            "",
            "server-name",
            ui(R.string.server_name),
            server?.name.orEmpty(),
            "rename general",
        )
        add(
            ServerPage.General,
            "",
            "server-icon",
            ui(R.string.server_picture),
            ui(R.string.crop_and_update_the_server_icon),
            "photo avatar image",
        )
        add(
            ServerPage.General,
            "",
            "server-access",
            ui(R.string.server_access),
            ui(R.string.public_or_password_protected),
            "private password",
        )
        if (server?.public == false)
            add(
                ServerPage.General,
                "",
                "server-password",
                ui(R.string.server_password),
                ui(R.string.change_the_server_s_access_password),
                "private security",
            )
        add(
            ServerPage.Stickers,
            "",
            "stickers",
            ui(R.string.server_stickers),
            ui(R.string.add_animated_or_static_stickers),
            "emoji GIF images delete",
        )
        add(
            ServerPage.Audit,
            "",
            "audit",
            ui(R.string.audit_log),
            ui(R.string.who_changed_what),
            "activity history deleted messages actor channel date",
        )
    }
    if (can.manageWebhooks)
        add(
            ServerPage.Webhooks,
            "",
            "webhooks",
            ui(R.string.webhooks),
            ui(R.string.webhooks_summary),
            ui(R.string.webhooks_keywords),
        )
    if (can.manageChannels) {
        add(
            ServerPage.Channels,
            "",
            "create-channel",
            ui(R.string.create_channel),
            ui(R.string.text_and_voice_channels),
            "new",
        )
        add(
            ServerPage.Channels,
            "",
            "create-category",
            ui(R.string.create_category),
            ui(R.string.group_server_channels),
            "new",
        )
        add(
            ServerPage.Channels,
            "",
            "reorder",
            ui(R.string.channel_order),
            ui(R.string.move_channels_and_categories),
            "reorder organize",
        )
        scope.channels.rows.items.forEach { channel ->
            val name = channel.name.orEmpty()
            val category = channel.kind == FfiChannelKind.CATEGORY
            add(
                ServerPage.Channel,
                channel.id,
                "channel-name",
                "$name: name",
                ui(R.string.rename_this_channel),
                "channel",
            )
            if (!category)
                add(
                    ServerPage.Channel,
                    channel.id,
                    "channel-topic",
                    "$name: description",
                    channel.topic?.ifBlank { null } ?: ui(R.string.channel_topic),
                    ui(R.string.topic_channel),
                )
            add(
                ServerPage.Channel,
                channel.id,
                "channel-delete",
                "Delete $name",
                ui(R.string.permanently_delete_this_channel),
                "remove channel",
            )
            if (!category)
                add(
                    ServerPage.ChannelAccess,
                    channel.id,
                    "channel-access",
                    ui(R.string.access_to_1_s, name),
                    ui(R.string.role_permissions),
                    "read send voice channel",
                )
        }
    }
    if (can.manageRoles) {
        add(
            ServerPage.Roles,
            "",
            "create-role",
            ui(R.string.create_role),
            ui(R.string.name_color_and_permissions),
            "new tag",
        )
        scope.roles.forEach { role ->
            val name = role.name.orEmpty()
            add(
                ServerPage.Role,
                role.id,
                "role-name",
                "$name: name",
                ui(R.string.rename_this_role),
                "tag",
            )
            add(
                ServerPage.Role,
                role.id,
                "role-color",
                "$name: color",
                ui(R.string.set_a_nickname_color),
                "hex tag",
            )
            ROLE_PERMISSION_TARGETS.forEach { (id, label) ->
                add(
                    ServerPage.Role,
                    role.id,
                    "role-$id",
                    "$name: ${ui(label)}",
                    ui(R.string.role_permission),
                    "permissions",
                )
            }
            add(
                ServerPage.Role,
                role.id,
                "role-delete",
                "Delete $name",
                ui(R.string.remove_this_role_and_its_channel_rules),
                "delete tag",
            )
            add(
                ServerPage.RolePeople,
                role.id,
                "role-members",
                ui(R.string.people_with_1_s, name),
                ui(R.string.assign_or_remove_this_role),
                "member tag",
            )
        }
    }
    if (can.banNonowner)
        add(
            ServerPage.People,
            "",
            "people",
            ui(R.string.people_and_moderation),
            ui(R.string.ban_or_restore_server_access),
            "members unban",
        )
}

/** The role editor's permission switches and the targets search highlights them by. */
internal val ROLE_PERMISSION_TARGETS =
    listOf(
        "manage-server" to R.string.manage_server,
        "manage-channels" to R.string.manage_channels,
        "manage-roles" to R.string.manage_roles,
        "manage-webhooks" to R.string.manage_webhooks,
        "ban-members" to R.string.ban_people,
        "pin-message" to R.string.pin_messages,
        "everyone-message" to R.string.mention_everyone,
        "send-attachment" to R.string.send_attachments,
    )
