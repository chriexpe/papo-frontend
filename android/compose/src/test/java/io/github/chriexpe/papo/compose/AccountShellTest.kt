package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiAuthException
import com.papo.sdk.generated.FfiAuthFailure
import com.papo.sdk.generated.FfiAuthState
import com.papo.sdk.generated.FfiCredentialError
import com.papo.sdk.generated.FfiDiscoveryException
import com.papo.sdk.generated.FfiDiscoveryFailure
import com.papo.sdk.generated.FfiException
import com.papo.sdk.generated.FfiProblemKind
import com.papo.sdk.generated.FfiRequestFailure
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AccountShellTest {
    @Test
    fun restoringAndUnreachableAccountsKeepTheirChatsWhileSignedOutOnesSignIn() {
        listOf(FfiAuthState.READY, FfiAuthState.NEEDS_SERVER, FfiAuthState.RESTORING).forEach {
            assertTrue(it.name, it.showsChat)
        }
        listOf(
                FfiAuthState.SIGNED_OUT,
                FfiAuthState.EXPIRED,
                FfiAuthState.NEEDS_SERVER_PASSWORD,
                FfiAuthState.SIGNING_IN,
                FfiAuthState.UNSUPPORTED,
            )
            .forEach { assertFalse(it.name, it.showsChat) }
    }

    @Test
    fun aPrivateServerAsksForItsPasswordAndEveryOtherStateForCredentials() {
        assertEquals(AuthStep.Locked, FfiAuthState.NEEDS_SERVER_PASSWORD.authStep())
        assertEquals(AuthStep.Starting, FfiAuthState.RESTORING.authStep())
        assertEquals(AuthStep.Credentials, FfiAuthState.SIGNED_OUT.authStep())
        assertEquals(AuthStep.Credentials, FfiAuthState.EXPIRED.authStep())
    }

    @Test
    fun signInFailuresUseTheirTypedClassification() {
        fun failed(classification: FfiAuthFailure?, reason: FfiException = FfiException.Closed()) =
            FfiAuthException.Failed(classification, reason)
        assertEquals(
            R.string.sign_in_error_wrong_credentials,
            authFailure(failed(FfiAuthFailure.INVALID_CREDENTIALS)),
        )
        assertEquals(
            R.string.sign_in_error_name_taken,
            authFailure(failed(FfiAuthFailure.USERNAME_TAKEN)),
        )
        assertEquals(R.string.sign_in_error_banned, authFailure(failed(FfiAuthFailure.BANNED)))
        assertEquals(
            R.string.sign_in_error_rate_limited,
            authFailure(failed(FfiAuthFailure.RATE_LIMITED)),
        )
        assertEquals(
            R.string.sign_in_error_no_response,
            authFailure(failed(FfiAuthFailure.NO_RESPONSE)),
        )
        assertEquals(
            R.string.sign_in_error_keyring,
            authFailure(failed(null, FfiException.Credential(FfiCredentialError.Busy))),
        )
        assertEquals(R.string.sign_in_error_failed, authFailure(failed(null)))
        assertEquals(R.string.sign_in_error_failed, authFailure(IllegalStateException()))
    }

    @Test
    fun aRefusedServerPasswordIsReportedAsTheServerPassword() {
        listOf(FfiAuthFailure.INVALID_CREDENTIALS, FfiAuthFailure.SERVER_ACCESS_REQUIRED).forEach {
            assertEquals(
                R.string.sign_in_error_wrong_server_password,
                serverPasswordFailure(FfiAuthException.Failed(it, FfiException.Closed())),
            )
        }
        assertEquals(
            R.string.sign_in_error_rate_limited,
            serverPasswordFailure(
                FfiAuthException.Failed(FfiAuthFailure.RATE_LIMITED, FfiException.Closed())
            ),
        )
    }

    @Test
    fun discoveryFailuresNameWhatWentWrongWithTheAddress() {
        fun failed(classification: FfiDiscoveryFailure?, reason: FfiException) =
            FfiDiscoveryException.Failed(classification, reason)
        assertEquals(
            R.string.sign_in_error_not_papo,
            discoveryFailure(failed(FfiDiscoveryFailure.NOT_PAPO, FfiException.Closed())),
        )
        assertEquals(
            R.string.sign_in_error_unreachable,
            discoveryFailure(failed(FfiDiscoveryFailure.UNREACHABLE, FfiException.Closed())),
        )
        assertEquals(
            R.string.invalid_server_address,
            discoveryFailure(failed(null, FfiException.InvalidInput())),
        )
        assertEquals(
            R.string.could_not_open_server,
            discoveryFailure(failed(null, FfiException.Closed())),
        )
    }

    @Test
    fun aSpentOrUnknownRecoveryTokenSaysTheLinkIsInvalid() {
        fun refused(kind: FfiProblemKind) =
            FfiAuthException.Failed(
                null,
                FfiException.Request(FfiRequestFailure.Problem(410u, kind)),
            )
        assertEquals(
            R.string.invalid_recovery_link,
            resetFailure(refused(FfiProblemKind.RESET_LINK_INVALID)),
        )
        assertEquals(
            R.string.recovery_rate_limited,
            resetFailure(
                FfiAuthException.Failed(FfiAuthFailure.RATE_LIMITED, FfiException.Closed())
            ),
        )
        assertEquals(R.string.recovery_unavailable, resetFailure(IllegalStateException()))
    }
}
