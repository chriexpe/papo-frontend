@file:OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiPresenceMark

/** The status the backend takes for a presence: none for available (its default). */
internal fun FfiPresenceMark.wire(): String? =
    when (this) {
        FfiPresenceMark.AWAY -> "away"
        FfiPresenceMark.BUSY -> "busy"
        else -> null
    }

/** Online, Away or Do not disturb, as the server last confirmed it; a press asks to change it. */
@Composable
internal fun AccountPresence(
    presence: FfiPresenceMark?,
    busy: Boolean,
    onChange: (FfiPresenceMark) -> Unit,
) {
    SettingsCard {
        Column(Modifier.then(settingTarget("presence")).padding(16.dp)) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf(
                        FfiPresenceMark.AVAILABLE to uiLabel("Online"),
                        FfiPresenceMark.AWAY to uiLabel("Away"),
                        FfiPresenceMark.BUSY to ui(R.string.do_not_disturb),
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
