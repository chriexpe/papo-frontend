package io.github.chriexpe.papo.compose

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** What a profile picture may be picked as; the SDK refuses an animated one once read. */
private val PICKABLE = arrayOf("image/png", "image/jpeg", "image/gif", "image/webp")

/**
 * The Account page's Change photo, Change banner and Remove banner (desktop's own pictures): a
 * picked picture is staged, framed in the image editor, then cut, scaled and uploaded by the SDK
 * (`updateAvatarFromImage` / `updateBannerFromImage`). Staging holds the page through [onBusy] and
 * reports a pick that can't be used through [onError]; saving shows its progress and failure in the
 * editor. Remove banner is the page's own call, [onRemoveBanner].
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun AccountPictures(
    scope: AccountScope,
    enabled: Boolean,
    busy: Boolean,
    onBusy: (Boolean) -> Unit,
    onError: (String) -> Unit,
    feedback: (String) -> Unit,
    onRemoveBanner: () -> Unit,
) {
    val me = scope.account.userId
    val context = LocalContext.current
    val coroutines = rememberCoroutineScope()
    var use by remember { mutableStateOf(ImageUse.Avatar) }
    var picture by remember { mutableStateOf<EditorPicture?>(null) }
    val picker =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri == null || busy) return@rememberLauncherForActivityResult
            onBusy(true)
            onError("")
            coroutines.launch {
                try {
                    picture = scope.stagePicture(context, uri)
                } catch (cancellation: CancellationException) {
                    throw cancellation
                } catch (_: AnimatedPictureException) {
                    onError(ui(R.string.picture_animated_unsupported))
                } catch (_: Exception) {
                    onError(ui(R.string.couldn_t_open_this_image))
                } finally {
                    onBusy(false)
                }
            }
        }
    picture?.let { chosen ->
        val framing = use
        ImageEditor(
            chosen,
            framing,
            onDismiss = {
                picture = null
                chosen.staged.release()
            },
        ) { crop ->
            val operations = scope.session.operations()
            if (framing == ImageUse.Banner)
                operations.updateBannerFromImage(chosen.staged, 0u, crop)
            else operations.updateAvatarFromImage(chosen.staged, 0u, crop)
            scope.loadProfile(me)
            feedback(
                if (framing == ImageUse.Banner) ui(R.string.profile_banner_updated)
                else ui(R.string.profile_photo_updated)
            )
        }
    }
    fun pick(choice: ImageUse) {
        use = choice
        picker.launch(PICKABLE)
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(
            modifier = Modifier.then(settingTarget("avatar")),
            enabled = !busy && enabled,
            onClick = { pick(ImageUse.Avatar) },
        ) {
            Text(ui(R.string.change_photo))
        }
        OutlinedButton(
            modifier = Modifier.then(settingTarget("banner")),
            enabled = !busy && enabled,
            onClick = { pick(ImageUse.Banner) },
        ) {
            Text(ui(R.string.change_banner))
        }
        if (scope.profile(me)?.bannerMedia != null)
            TextButton(
                modifier = Modifier.then(settingTarget("remove-banner")),
                enabled = !busy,
                onClick = onRemoveBanner,
            ) {
                Text(ui(R.string.remove_banner))
            }
    }
}
