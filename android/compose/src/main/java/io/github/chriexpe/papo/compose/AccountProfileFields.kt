package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.generated.FfiMediaSource

/** Display inputs of the original account form; no registry, network policy or profile cache. */
internal data class AccountSettingsDisplay(
    val me: String,
    val name: String,
    val myName: String,
    val username: String,
    val hasBanner: Boolean,
    val isDemo: Boolean = false,
)

/** One loaded form baseline. Ordinary SDK publications remain the account authority. */
internal data class AccountProfileDisplay(
    val nickname: String,
    val username: String,
    val statusMessage: String,
    val description: String,
    val typing: String,
    val bannerSource: FfiMediaSource?,
    val presence: String = "",
)

/** Native unsaved input; a null field means untouched rather than an empty replacement. */
internal class ProfileFormFields {
    var nickname by mutableStateOf<String?>(null)
    var status by mutableStateOf<String?>(null)
    var about by mutableStateOf<String?>(null)
    var typing by mutableStateOf<String?>(null)

    fun clearFields() {
        nickname = null
        status = null
        about = null
        typing = null
    }
}
