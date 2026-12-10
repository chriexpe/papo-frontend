package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable

/**
 * Preserves the existing dialog while the shared reset-link admission contract is unavailable.
 * Native routing recognizes the intent but never extracts a token or invents a server binding.
 */
@Composable
internal fun SdkAccountRecovery(
    initialLink: String,
    initialServer: String,
    onDismiss: () -> Unit,
) {
    RecoveryForm(
        initialLink = initialLink,
        initialServer = initialServer,
        serverHint = { null },
        recover = { _, _, _ -> throw RecoveryLinkUnavailable() },
        failureText = { ui(R.string.sdk_recovery_link_unavailable) },
        onDismiss = onDismiss,
        linkValidationAvailable = false,
    )
}

private class RecoveryLinkUnavailable : Exception()
