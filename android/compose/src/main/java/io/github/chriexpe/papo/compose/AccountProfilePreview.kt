@file:OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/** The Account page's card: banner, photo, name, username and status as they will show. */
@Composable
internal fun AccountProfilePreview(
    scope: AccountScope,
    displayName: String,
    username: String,
    statusMessage: String,
) {
    val me = scope.account.userId
    SettingsCard {
        Box(Modifier.fillMaxWidth()) {
            PersonBanner(
                scope,
                scope.profile(me)?.bannerMedia,
                Modifier.fillMaxWidth().height(120.dp),
            )
            UserAvatar(
                me,
                displayName,
                Modifier.padding(start = 20.dp, top = 84.dp).size(80.dp),
            )
        }
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                displayName,
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.SemiBold,
            )
            Text("@$username", color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (statusMessage.isNotBlank())
                Text(
                    statusMessage,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 3,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                )
        }
    }
}
