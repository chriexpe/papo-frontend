package io.github.chriexpe.papo.compose

import android.content.Context
import android.net.Uri
import androidx.compose.runtime.*
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * The original account form's drafts and in-flight intent; SDK operations own all account writes.
 */
internal class SdkAccountProfileState(val owner: SdkSessionOwner) : ViewModel(owner.childScope()) {
    private val session = owner.session
    val fields = ProfileFormFields()
    var loaded by mutableStateOf<AccountProfileDisplay?>(null)
        private set

    var loading by mutableStateOf(false)
        private set

    var busy by mutableStateOf(false)
        private set

    var error by mutableStateOf("")
        private set

    var notice by mutableStateOf<String?>(null)
        private set

    var uncertain by mutableStateOf(false)
        private set

    var image by mutableStateOf<ImageSelection?>(null)
        private set

    var imageBanner by mutableStateOf(false)
        private set

    var preparingImage by mutableStateOf(false)
        private set

    init {
        reload()
    }

    fun accept(profile: FfiProfileItem?) {
        if (profile == null) return
        loaded =
            AccountProfileDisplay(
                profile.member.nickname.orEmpty(),
                profile.member.username.orEmpty(),
                profile.statusMessage.orEmpty(),
                profile.description.orEmpty(),
                profile.typingPhrase.orEmpty(),
                profile.bannerSource,
                loaded?.presence.orEmpty(),
            )
    }

    fun presence(mark: FfiPresenceMark?) {
        val value =
            when (mark) {
                FfiPresenceMark.AVAILABLE -> "online"
                FfiPresenceMark.AWAY -> "away"
                FfiPresenceMark.BUSY -> "busy"
                else -> ""
            }
        loaded = loaded?.copy(presence = value)
    }

    fun consumeNotice() {
        notice = null
    }

    fun pickImage(context: Context, uri: Uri, banner: Boolean) {
        if (!canSubmit() || preparingImage) return
        preparingImage = true
        error = ""
        viewModelScope.launch {
            try {
                val selected = ImageSelection.read(context.applicationContext, session, uri)
                image?.close()
                image = selected
                imageBanner = banner
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = ui(R.string.couldn_t_open_this_image)
            } finally {
                preparingImage = false
            }
        }
    }

    fun imageAcknowledged() {
        image?.close()
        image = null
    }

    fun dismissImage() {
        if (busy) return
        image?.close()
        image = null
    }

    fun reload() {
        if (loading || busy) return
        loading = true
        error = ""
        viewModelScope.launch {
            try {
                session.loadProfiles(listOf(session.account().userId))
                if (uncertain) error = ui(R.string.sdk_settings_outcome_unknown)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                error = ui(R.string.couldn_t_load_your_profile)
            } finally {
                loading = false
            }
        }
    }

    fun save() {
        val before = loaded ?: return
        val change = FfiProfileChange(fields.nickname, fields.status, fields.about, fields.typing)
        mutate(
            ui(R.string.profile_saved),
            acknowledged = {
                loaded =
                    before.copy(
                        nickname = change.nickname ?: before.nickname,
                        statusMessage = change.statusMessage ?: before.statusMessage,
                        description = change.description ?: before.description,
                        typing = change.typing ?: before.typing,
                    )
                fields.clearFields()
            },
        ) {
            it.changeProfile(change)
        }
    }

    fun changePresence(value: String) {
        mutate(
            ui(R.string.presence_updated),
            acknowledged = {
                loaded = loaded?.copy(presence = value)
            },
        ) {
            it.updateStatus(FfiUpdateStatusRequest(value.takeUnless { it == "online" }))
        }
    }

    fun removeBanner() {
        mutate(
            ui(R.string.banner_removed),
            acknowledged = {
                loaded = loaded?.copy(bannerSource = null)
            },
        ) {
            it.updateBanner(FfiUpdateBannerRequest("", ""))
        }
    }

    fun saveImage(
        source: FfiStagedAttachment,
        crop: FfiCropRect?,
        banner: Boolean,
        acknowledged: () -> Unit,
    ) {
        mutate(
            ui(if (banner) R.string.profile_banner_updated else R.string.profile_photo_updated),
            acknowledged = acknowledged,
            image = true,
        ) {
            if (banner) it.updateBannerFromImage(source, 0u, crop)
            else it.updateAvatarFromImage(source, 0u, crop)
        }
    }

    fun changePassword(password: String, acknowledged: () -> Unit) {
        mutate(ui(R.string.password_changed), acknowledged = acknowledged) {
            it.changePassword(password)
        }
    }

    private fun canSubmit(): Boolean {
        if (busy || preparingImage) return false
        if (uncertain) {
            error = ui(R.string.sdk_settings_outcome_unknown)
            return false
        }
        return true
    }

    private fun mutate(
        message: String,
        acknowledged: () -> Unit = {},
        image: Boolean = false,
        request: suspend (FfiOperations) -> FfiOperationResult,
    ) {
        if (!canSubmit()) return
        busy = true
        error = ""
        viewModelScope.launch {
            var saved = false
            try {
                val result = session.operations().use { request(it) }
                result.context.use { context ->
                    if (result.kind != FfiOperationResultKind.ACKNOWLEDGED)
                        throw FfiOperationException.InvalidData()
                    // ACK cleanup stays true even when its presentation generation has ended.
                    saved = true
                    notice = message
                    acknowledged()
                    context.validate()
                    if (
                        result.refresh is FfiRefreshStatus.Warning ||
                            result.refresh == FfiRefreshStatus.Unsupported
                    ) {
                        error =
                            ui(
                                if (image)
                                    R.string.image_saved_but_couldn_t_refresh_your_profile_1_s
                                else R.string.saved_but_couldn_t_refresh_the_profile_1_s,
                                ui(R.string.couldn_t_load_your_profile),
                            )
                    }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (saved) {
                    error =
                        ui(
                            R.string.saved_but_couldn_t_refresh_the_profile_1_s,
                            accountFailureMessage(failure),
                        )
                } else {
                    uncertain = failure is FfiOperationException.Unknown
                    error =
                        if (uncertain) ui(R.string.sdk_settings_outcome_unknown)
                        else operationFailureMessage(failure)
                }
            } finally {
                busy = false
            }
        }
    }

    override fun onCleared() {
        image?.close()
        image = null
    }
}

/** Sanitized native feedback from typed causes, without displaying server text or secrets. */
internal fun operationFailureMessage(failure: Exception): String =
    when (failure) {
        is FfiOperationException.Unknown -> ui(R.string.sdk_settings_outcome_unknown)
        is FfiOperationException.InvalidInput -> ui(R.string.sdk_invalid_input)
        is FfiOperationException.Session -> accountFailureMessage(failure.reason)
        is FfiOperationException.Boundary -> accountFailureMessage(failure.reason)
        is FfiOperationException.Image -> ui(R.string.couldn_t_save_this_image)
        else -> ui(R.string.couldn_t_save_changes)
    }
