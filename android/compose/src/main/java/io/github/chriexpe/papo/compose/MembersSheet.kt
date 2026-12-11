@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.FfiPresenceMark

/** A presence as the member list words it, as before. */
internal fun FfiPresenceMark?.label(): String =
    when (this) {
        FfiPresenceMark.AVAILABLE -> uiLabel("Online")
        FfiPresenceMark.AWAY -> uiLabel("Away")
        FfiPresenceMark.BUSY -> uiLabel("Busy")
        else -> uiLabel("Offline")
    }

/**
 * The server's people, in the SDK's groups (online first), each with their presence; a press opens
 * their profile.
 */
@Composable
internal fun MembersSheet(
    scope: AccountScope,
    serverName: String,
    onDismiss: () -> Unit,
    onProfile: (String) -> Unit,
) {
    val people = scope.members.everyone
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Text(
            ui(R.string.people_in_1_s, serverName),
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.padding(horizontal = 24.dp, vertical = 12.dp),
        )
        LazyColumn(
            Modifier.navigationBarsPadding(),
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            items(people, key = { it.member.id }) { listed ->
                val person = listed.member
                ListItem(
                    headlineContent = {
                        Text(
                            person.name,
                            color = userNameColor(person.id),
                            modifier = Modifier.testTag("member-name-${person.id}"),
                        )
                    },
                    supportingContent = {
                        Text(
                            listed.statusMessage?.takeIf { it.isNotBlank() }
                                ?: listed.presence.label()
                        )
                    },
                    leadingContent = { UserAvatar(person.id, person.name) },
                    modifier =
                        Modifier.clickable {
                            onDismiss()
                            onProfile(person.id)
                        },
                )
            }
        }
    }
}
