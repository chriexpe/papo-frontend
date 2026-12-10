package io.github.chriexpe.papo.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiEmbedInput
import com.papo.sdk.generated.parseMessageContent

/**
 * The original custom-card text/field layout over authored input; it grants no prospective media.
 */
@Composable
internal fun SdkOutgoingEmbedText(embed: FfiEmbedInput) {
    val handler = LocalUriHandler.current
    val page =
        remember(embed.url) {
            embed.url?.let { url ->
                parseMessageContent(url).use {
                    sdkMessageLinks(it.blocks()).firstOrNull { link -> link == url }
                }
            }
        }
    val accent =
        remember(embed.color) {
            embed.color?.let {
                runCatching { Color(android.graphics.Color.parseColor(it)) }.getOrNull()
            }
        }
    Column(
        Modifier.fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(MaterialTheme.colorScheme.surface)
            .padding(start = 3.dp)
            .then(if (accent != null) Modifier.background(accent.copy(alpha = .08f)) else Modifier)
    ) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            embed.siteName
                ?.takeIf { it.isNotBlank() }
                ?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            embed.author
                ?.name
                ?.takeIf { it.isNotBlank() }
                ?.let { author ->
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(author, style = MaterialTheme.typography.labelMedium)
                    }
                }
            (embed.title?.takeIf { it.isNotBlank() } ?: page)?.let { title ->
                Text(
                    title,
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.primary,
                    modifier =
                        if (page != null)
                            Modifier.clickable { runCatching { handler.openUri(page) } }
                        else Modifier,
                )
            }
            embed.description
                ?.takeIf { it.isNotBlank() }
                ?.let { Text(it, style = MaterialTheme.typography.bodyMedium) }
            if (!embed.fields.isNullOrEmpty())
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    embed.fields.orEmpty().forEach { field ->
                        Column(
                            if (field.inline == true) Modifier.widthIn(min = 100.dp, max = 200.dp)
                            else Modifier.fillMaxWidth()
                        ) {
                            Text(field.name, style = MaterialTheme.typography.labelLarge)
                            Text(field.value, style = MaterialTheme.typography.bodyMedium)
                        }
                    }
                }
        }
        embed.footer
            ?.text
            ?.takeIf { it.isNotBlank() }
            ?.let {
                Text(
                    it,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(14.dp),
                )
            }
    }
}
