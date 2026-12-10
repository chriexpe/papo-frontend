package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow

/** Original native policy labels and picker; current policy and mutations come from the SDK. */
internal fun notificationPolicyLabel(value: String) =
    when (value) {
        "all" -> ui(R.string.all_messages)
        "off" -> uiLabel("Off")
        else -> ui(R.string.mentions_only)
    }

@Composable
internal fun NotificationPolicyMenu(
    value: String,
    enabled: Boolean,
    modifier: Modifier,
    onChange: (String) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    Box(modifier) {
        OutlinedButton(
            enabled = enabled,
            onClick = { expanded = true },
            modifier = Modifier.fillMaxWidth().testTag("notification-policy-choice"),
        ) {
            Text(
                notificationPolicyLabel(value),
                Modifier.weight(1f),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Icon(Icons.Outlined.ExpandMore, null)
        }
        PolicyChoices(expanded, { expanded = false }, value) {
            expanded = false
            onChange(it)
        }
    }
}

@Composable
internal fun PolicyChoices(
    expanded: Boolean,
    onDismiss: () -> Unit,
    value: String,
    onSelect: (String) -> Unit,
) {
    DropdownMenu(expanded, onDismissRequest = onDismiss) {
        listOf("all", "only_mentions", "off").forEach { policy ->
            DropdownMenuItem(
                text = { Text(notificationPolicyLabel(policy)) },
                leadingIcon = { if (value == policy) Icon(Icons.Outlined.Check, null) },
                onClick = { onSelect(policy) },
            )
        }
    }
}
