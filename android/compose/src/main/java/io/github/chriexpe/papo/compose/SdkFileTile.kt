package io.github.chriexpe.papo.compose

import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.InsertDriveFile
import androidx.compose.material.icons.outlined.OpenInNew
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** The original attachment card's Open action exports through SDK save and Android URI grants. */
@Composable
internal fun SdkFileTile(owner: SdkSessionOwner, item: SdkMessageMediaItem) =
    SdkFileTile(
        owner,
        SdkMediaInput.Source(owner, item.source),
        item.title,
        item.mime,
        item.sizeBytes,
    )

@Composable
internal fun SdkFileTile(
    owner: SdkSessionOwner,
    input: SdkMediaInput?,
    title: String,
    mime: String,
    sizeBytes: Long?,
) {
    val context = LocalContext.current
    val scope = rememberSdkSurfaceScope(owner)
    var loading by remember(input) { mutableStateOf(false) }
    var error by remember(input) { mutableStateOf("") }
    Column(
        Modifier.fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .padding(12.dp)
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.InsertDriveFile, null, Modifier.padding(end = 12.dp))
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.bodyMedium)
                sizeBytes?.let { bytes ->
                    Text(
                        if (bytes > 1024 * 1024) "${bytes / (1024 * 1024)} MB"
                        else "${bytes / 1024} KB",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            if (loading) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
            else
                IconButton(
                    enabled = input != null,
                    onClick = {
                        loading = true
                        error = ""
                        scope.launch {
                            try {
                                val uri = openSdkMediaFile(context, checkNotNull(input), title)
                                val intent =
                                    Intent(Intent.ACTION_VIEW)
                                        .setDataAndType(
                                            uri,
                                            mime.ifBlank { "application/octet-stream" },
                                        )
                                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                                context.startActivity(
                                    Intent.createChooser(intent, ui(R.string.open_named, title))
                                )
                            } catch (cancelled: CancellationException) {
                                throw cancelled
                            } catch (_: Exception) {
                                error = ui(R.string.couldn_t_open_this_file_try_again)
                            } finally {
                                loading = false
                            }
                        }
                    },
                ) {
                    Icon(Icons.Outlined.OpenInNew, ui(R.string.open_named, title))
                }
        }
        if (error.isNotBlank())
            Text(
                error,
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
    }
}
