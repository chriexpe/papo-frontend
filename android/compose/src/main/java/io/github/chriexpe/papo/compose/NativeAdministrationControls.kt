package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** Original native administration feedback and controls; callers own SDK operations. */
internal fun administrationPeople(count: Int) = uiQuantity(R.plurals.people_count, count)

@Composable
internal fun AdministrationEmpty(text: String) {
    Text(text, Modifier.padding(20.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
internal fun AdministrationDelete(
    title: String,
    text: String,
    busy: Boolean,
    onDismiss: () -> Unit,
    error: String? = null,
    confirmEnabled: Boolean = true,
    onDelete: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        title = { Text(title) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(text)
                if (!error.isNullOrBlank()) Text(error, color = MaterialTheme.colorScheme.error)
            }
        },
        confirmButton = {
            TextButton(enabled = !busy && confirmEnabled, onClick = onDelete) {
                Text(ui(R.string.delete), color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = {
            TextButton(enabled = !busy, onClick = onDismiss) { Text(ui(R.string.cancel)) }
        },
    )
}

@Composable
internal fun AdministrationToggle(
    title: String,
    value: Boolean,
    enabled: Boolean,
    target: String = "",
    onChange: (Boolean) -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).then(settingTarget(target)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(title, Modifier.weight(1f))
        Switch(
            value,
            onChange,
            Modifier.semantics { contentDescription = title },
            enabled = enabled,
        )
    }
}
