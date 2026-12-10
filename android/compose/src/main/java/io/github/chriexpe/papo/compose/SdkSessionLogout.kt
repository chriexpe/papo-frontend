package io.github.chriexpe.papo.compose

import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Flush exact-owner native drafts before the SDK logout revokes their original capability. */
internal fun SdkShellNavigation.logout(original: SdkSessionOwner) {
    if (owner !== original || !route(original).isCurrent()) return
    val auth =
        try {
            original.session.auth()
        } catch (failure: Exception) {
            error = accountFailureMessage(failure)
            return
        }
    sessionEnded(original)
    val intent = entryEpoch
    viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
        try {
            withContext(NonCancellable) {
                // sessionEnded begins retirement; close also awaits an already running drain.
                original.close()
                auth.logout()
            }
        } catch (failure: Exception) {
            if (intent == entryEpoch) error = accountFailureMessage(failure)
        } finally {
            auth.close()
        }
    }
}
