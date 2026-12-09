package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.awaitCancellation

@Composable
internal fun SdkPendingAttachments(
    session: FfiSession,
    files: List<ComposerAttachment>,
    edit: (String) -> Unit,
    remove: (String) -> Unit,
) {
    Row(
        Modifier.fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        files.forEach { file ->
            key(file.key) {
                val staged = rememberAttachmentPreview(file.input.payload)
                Surface(
                    Modifier.width(148.dp).testTag("composer-attachment/${file.key}"),
                    shape = RoundedCornerShape(16.dp),
                    color = MaterialTheme.colorScheme.surfaceContainer,
                ) {
                    Column {
                        Box(
                            Modifier.fillMaxWidth()
                                .height(96.dp)
                                .clip(RoundedCornerShape(topStart = 16.dp, topEnd = 16.dp))
                                .clickable { edit(file.key) },
                            contentAlignment = Alignment.Center,
                        ) {
                            if (staged != null && !file.input.spoiler)
                                MediaImage(
                                    SdkMediaInput.Staged(session, staged),
                                    file.input.filename,
                                )
                            else if (file.problem != null)
                                Icon(Icons.Outlined.ErrorOutline, ui(file.problem))
                            else if (file.input.payload is FfiAttachmentPayload.Pending)
                                CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                            else
                                Icon(
                                    if (file.input.spoiler) Icons.Outlined.VisibilityOff
                                    else Icons.Outlined.AttachFile,
                                    ui(R.string.attachment),
                                )
                            IconButton(
                                onClick = { remove(file.key) },
                                Modifier.align(Alignment.TopEnd),
                            ) {
                                Icon(
                                    Icons.Outlined.Close,
                                    ui(R.string.remove_named, file.input.filename),
                                )
                            }
                        }
                        Row(
                            Modifier.padding(start = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                file.input.filename,
                                Modifier.weight(1f),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.labelSmall,
                            )
                            IconButton(onClick = { edit(file.key) }) {
                                Icon(
                                    Icons.Outlined.MoreVert,
                                    ui(R.string.attachment_options_named, file.input.filename),
                                )
                            }
                        }
                        file.problem?.let {
                            Text(
                                ui(it),
                                Modifier.padding(8.dp),
                                color = MaterialTheme.colorScheme.error,
                                style = MaterialTheme.typography.labelSmall,
                            )
                        }
                    }
                }
            }
        }
    }
}

/** Snapshot access returns an independent pin. Direct staged tile inputs remain borrowed. */
@Composable
internal fun rememberAttachmentPreview(payload: FfiAttachmentPayload): FfiStagedAttachment? {
    val staged by
        produceState<FfiStagedAttachment?>(null, payload) {
            var owned: FfiStagedAttachment? = null
            try {
                value =
                    when (payload) {
                        is FfiAttachmentPayload.Staged -> payload.file
                        is FfiAttachmentPayload.Snapshot ->
                            payload.file.staged().also { owned = it }
                        else -> null
                    }
                awaitCancellation()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                value = null
            } finally {
                owned?.let {
                    it.release()
                    it.close()
                }
            }
        }
    return staged
}
