package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.awaitCancellation

/** Original 104dp native tiles; every preview reads the source retained by the SDK draft. */
@Composable
internal fun SdkPendingAttachments(
    owner: SdkSessionOwner,
    files: List<ComposerAttachment>,
    enabled: Boolean,
    edit: (String) -> Unit,
    remove: (String) -> Unit,
) {
    if (files.isEmpty()) return
    Row(
        Modifier.fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        files.forEach { file ->
            key(file.key) {
                val source = rememberAttachmentPreview(file.input.payload)
                val size =
                    remember(source) { source?.let { runCatching { it.sizeBytes() }.getOrNull() } }
                Column(
                    Modifier.width(104.dp)
                        .clip(RoundedCornerShape(14.dp))
                        .background(MaterialTheme.colorScheme.surfaceContainer)
                        .clickable(enabled = enabled, role = Role.Button) { edit(file.key) }
                        .semantics {
                            contentDescription =
                                ui(R.string.attachment_options_named, file.input.filename)
                        }
                        .testTag("composer-attachment/${file.key}")
                        .padding(6.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Box(
                        Modifier.fillMaxWidth().height(72.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        if (source != null && !file.input.spoiler)
                            SdkAttachmentThumbnail(
                                owner,
                                source,
                                file.input,
                                Modifier.fillMaxSize(),
                            )
                        else if (file.problem != null)
                            Icon(Icons.Outlined.ErrorOutline, ui(file.problem))
                        else if (
                            file.input.payload is FfiAttachmentPayload.Pending ||
                                file.input.payload is FfiAttachmentPayload.Prepared
                        )
                            CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                        else
                            Icon(
                                if (file.input.spoiler) Icons.Outlined.VisibilityOff
                                else Icons.Outlined.AttachFile,
                                ui(R.string.attachment),
                            )
                        FilledTonalIconButton(
                            onClick = { remove(file.key) },
                            enabled = enabled,
                            shape = RoundedCornerShape(10.dp),
                            modifier = Modifier.align(Alignment.TopEnd).size(32.dp),
                        ) {
                            Icon(
                                Icons.Outlined.Close,
                                ui(R.string.remove_named, file.input.filename),
                                Modifier.size(18.dp),
                            )
                        }
                    }
                    Text(
                        file.input.filename,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.labelSmall,
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            size?.let {
                                attachmentSize(it.coerceAtMost(Long.MAX_VALUE.toULong()).toLong())
                            } ?: "",
                            Modifier.weight(1f),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        if (file.input.spoiler)
                            Icon(
                                Icons.Outlined.VisibilityOff,
                                ui(R.string.attachment_spoiler),
                                Modifier.size(12.dp),
                            )
                    }
                    file.problem?.let {
                        Text(
                            ui(it),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.error,
                        )
                    }
                }
            }
        }
    }
}

/** Snapshot/prepared results provide independent preview pins. Direct tile inputs stay borrowed. */
@Composable
internal fun rememberAttachmentPreview(payload: FfiAttachmentPayload): FfiStagedAttachment? {
    val staged by
        produceState<FfiStagedAttachment?>(null, payload) {
            var owned: FfiStagedAttachment? = null
            var pending: FfiPendingAttachment? = null
            try {
                value =
                    when (payload) {
                        is FfiAttachmentPayload.Staged -> payload.file
                        is FfiAttachmentPayload.Snapshot -> {
                            val original = payload.file.staged()
                            if (original != null) original.also { owned = it }
                            else {
                                pending = payload.file.pending()
                                pending?.wait()?.also { owned = it }
                            }
                        }
                        is FfiAttachmentPayload.Prepared -> payload.file.wait().also { owned = it }
                        else -> null
                    }
                awaitCancellation()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                value = null
            } finally {
                try {
                    owned?.release()
                } finally {
                    owned?.close()
                }
                try {
                    pending?.release()
                } finally {
                    pending?.close()
                }
            }
        }
    return staged
}
