@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

@Composable
internal fun NativeAccountProfilePreview(
    avatar: @Composable (Modifier) -> Unit,
    banner: @Composable (Modifier) -> Unit,
    displayName: String,
    username: String,
    statusMessage: String,
) {
    SettingsCard {
        Box(Modifier.fillMaxWidth()) {
            banner(Modifier.fillMaxWidth().height(120.dp))
            avatar(Modifier.padding(start = 20.dp, top = 84.dp).size(80.dp))
        }
        Column(
            Modifier.padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(
                displayName,
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.SemiBold,
            )
            Text(
                "@$username",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            val message = statusMessage
            if (message.isNotBlank())
                Text(
                    message,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 3,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                )
        }
    }
}

@Composable
internal fun NativeAccountPresence(presence: String, busy: Boolean, onChange: (String) -> Unit) {
    SettingsCard {
        Column(Modifier.then(settingTarget("presence")).padding(16.dp)) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf(
                        "online" to uiLabel("Online"),
                        "away" to uiLabel("Away"),
                        "busy" to ui(R.string.do_not_disturb),
                    )
                    .forEach { (value, label) ->
                        FilterChip(
                            presence == value,
                            { onChange(value) },
                            label = { Text(label) },
                            enabled = !busy,
                        )
                    }
            }
            Text(
                ui(R.string.presence_description),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
