package io.github.chriexpe.papo.compose

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewmodel.compose.viewModel
import com.papo.sdk.generated.FfiProfileItem
import com.papo.sdk.generated.displayName

/** Binds the unchanged native account form to one SDK incarnation and its typed operations. */
@Composable
internal fun SdkAccountSettings(
    owner: SdkSessionOwner,
    serverName: String,
    profile: FfiProfileItem?,
    onBack: () -> Unit,
    onLogout: () -> Unit,
    feedback: (String) -> Unit,
) {
    val factory =
        remember(owner) {
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T =
                    SdkAccountProfileState(owner) as T
            }
        }
    val state = viewModel<SdkAccountProfileState>(owner, "sdk-account-profile", factory)
    require(state.owner === owner)
    val id = owner.session.account().userId
    val activity = rememberSdkPersonActivity(owner, id)
    LaunchedEffect(state, profile, activity) {
        state.accept(profile)
        state.presence(activity?.presence)
    }
    val showFeedback by rememberUpdatedState(feedback)
    LaunchedEffect(state, state.notice) {
        state.notice?.let {
            state.consumeNotice()
            showFeedback(it)
        }
    }
    val context = LocalContext.current
    val avatarPicker =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) {
            it?.let { uri -> state.pickImage(context, uri, banner = false) }
        }
    val bannerPicker =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) {
            it?.let { uri -> state.pickImage(context, uri, banner = true) }
        }
    val name =
        displayName(profile?.member?.nickname, profile?.member?.username) ?: ui(R.string.unknown)
    val display =
        AccountSettingsDisplay(
            id,
            serverName,
            name,
            profile?.member?.username.orEmpty(),
            state.loaded?.bannerSource != null,
        )
    NativeAccountSettings(
        server = display,
        fields = state.fields,
        loaded = state.loaded,
        loading = state.loading,
        error = state.error,
        busy = state.busy || state.preparingImage,
        onLoad = state::reload,
        onSave = state::save,
        onPresence = state::changePresence,
        onPickAvatar = {
            avatarPicker.launch(arrayOf("image/png", "image/jpeg", "image/gif", "image/webp"))
        },
        onPickBanner = {
            bannerPicker.launch(arrayOf("image/png", "image/jpeg", "image/gif", "image/webp"))
        },
        onRemoveBanner = state::removeBanner,
        onChangePassword = state::changePassword,
        avatar = { SdkUserAvatar(owner, id, name, it) },
        banner = { SdkProfileBanner(owner, state.loaded?.bannerSource, it) },
        onBack = onBack,
        onLogout = onLogout,
    )
    state.image?.let { selection ->
        SdkProfileImageEditor(
            selection = selection,
            purpose = if (state.imageBanner) ImageEditPurpose.Banner else ImageEditPurpose.Avatar,
            onDismiss = state::dismissImage,
            onApply = { source, crop ->
                state.saveImage(source, crop, state.imageBanner, state::imageAcknowledged)
            },
            busy = state.busy,
            applyEnabled = !state.uncertain,
            error = state.error.takeIf { it.isNotBlank() },
            profilePreview = { SdkUserAvatar(owner, id, name, it) },
        )
    }
}
