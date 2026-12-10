@file:OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)

package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.animation.*
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/**
 * Original attachment pill/menu; the caller owns each real admission or explicit unavailable
 * action.
 */
@Composable
internal fun NativeAttachmentActions(
    enabled: Boolean,
    onGallery: () -> Unit,
    onFiles: () -> Unit,
    onCamera: () -> Unit,
    onRecord: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var expanded by remember { mutableStateOf(false) }
    BackHandler(expanded) { expanded = false }
    Box(modifier.size(LocalUiDimensions.current.attachmentSize)) {
        Column(
            Modifier.align(Alignment.BottomStart)
                .offset(y = (-72).dp)
                .wrapContentSize(Alignment.BottomStart, unbounded = true)
        ) {
            AnimatedVisibility(
                expanded && enabled,
                enter = expandVertically(expandFrom = Alignment.Bottom) + fadeIn(),
                exit = shrinkVertically(shrinkTowards = Alignment.Bottom) + fadeOut(),
            ) {
                Column(Modifier.width(184.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    AttachmentAction(ui(R.string.record_audio), Icons.Outlined.Mic) {
                        expanded = false
                        onRecord()
                    }
                    AttachmentAction(ui(R.string.choose_files), Icons.Outlined.AttachFile) {
                        expanded = false
                        onFiles()
                    }
                    AttachmentAction(ui(R.string.sdk_camera), Icons.Outlined.PhotoCamera) {
                        expanded = false
                        onCamera()
                    }
                }
            }
        }
        GlassPill(Modifier.fillMaxSize(), radius = 20) {
            Box(
                Modifier.fillMaxSize()
                    .clip(RoundedCornerShape(20.dp))
                    .combinedClickable(
                        enabled = enabled,
                        role = Role.Button,
                        onClickLabel = ui(R.string.open_gallery),
                        onLongClickLabel = ui(R.string.more_attachment_options),
                        onClick = {
                            expanded = false
                            onGallery()
                        },
                        onLongClick = { expanded = !expanded },
                    )
                    .semantics { contentDescription = ui(R.string.open_gallery) },
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    Icons.Outlined.PhotoLibrary,
                    null,
                    tint =
                        MaterialTheme.colorScheme.onSurface.copy(alpha = if (enabled) 1f else .38f),
                )
            }
        }
    }
}
