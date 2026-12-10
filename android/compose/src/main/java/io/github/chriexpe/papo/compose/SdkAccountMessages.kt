package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.*

/** Native wording for sanitized SDK causes, never credential or backend diagnostic text. */
internal fun accountFailureMessage(failure: Throwable?): String =
    when (failure) {
        is FfiAuthException.Failed ->
            when (failure.classification) {
                FfiAuthFailure.SERVER_ACCESS_REQUIRED ->
                    ui(R.string.private_servers_require_a_server_password)
                FfiAuthFailure.INVALID_CREDENTIALS -> ui(R.string.sdk_invalid_credentials)
                FfiAuthFailure.BANNED -> ui(R.string.sdk_account_banned)
                FfiAuthFailure.USERNAME_TAKEN -> ui(R.string.sdk_username_taken)
                FfiAuthFailure.RATE_LIMITED -> ui(R.string.recovery_rate_limited)
                FfiAuthFailure.NO_RESPONSE -> ui(R.string.recovery_network)
                else -> accountFailureMessage(failure.reason)
            }
        is FfiDiscoveryException.Failed ->
            when (failure.classification) {
                FfiDiscoveryFailure.NOT_SET_UP -> ui(R.string.sdk_server_not_configured)
                FfiDiscoveryFailure.NOT_PAPO -> ui(R.string.sdk_server_not_papo)
                FfiDiscoveryFailure.UNREACHABLE -> ui(R.string.recovery_network)
                else -> accountFailureMessage(failure.reason)
            }
        is FfiServerSetupException.RegistrationRejected -> accountFailureMessage(failure.reason)
        is FfiServerSetupException.RegistrationUnknown -> ui(R.string.sdk_registration_unknown)
        is FfiServerSetupException.Discovery -> accountFailureMessage(failure.reason)
        is FfiServerSetupException.Client -> accountFailureMessage(failure.reason)
        is FfiServerSetupException.AlreadyConfigured -> ui(R.string.sdk_server_already_configured)
        is FfiServerSetupException.Consumed -> ui(R.string.sdk_setup_consumed)
        is FfiServerSetupException.PrivateWithoutPassword ->
            ui(R.string.private_servers_require_a_server_password)
        is FfiException.RemovalPending -> ui(R.string.sdk_cleanup_blocks_sign_in)
        is FfiException.Closed,
        is FfiException.Superseded,
        is FfiException.NotFound -> ui(R.string.account_changed)
        is FfiException.Credential -> ui(R.string.sdk_credentials_unavailable)
        is FfiException.Timeout -> ui(R.string.recovery_network)
        is FfiException.InvalidInput -> ui(R.string.sdk_invalid_input)
        is FfiException.Storage -> ui(R.string.sdk_account_storage_failure)
        is FfiException.Unsupported,
        is FfiException.Unavailable -> ui(R.string.sdk_account_unsupported)
        else -> ui(R.string.sdk_account_request_failed)
    }
