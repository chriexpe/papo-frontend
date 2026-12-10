@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.papo.sdk.generated.displayName

/** The conversation's original member sheet, fed by incremental shared roster and live presence. */
@Composable
internal fun SdkMembersSheet(
    owner: SdkSessionOwner,
    serverName: String,
    onDismiss: () -> Unit,
    onProfile: (String) -> Unit,
) {
    val members = rememberSdkMembers(owner)
    val list = rememberLazyListState()
    val visible by
        remember(list) {
            derivedStateOf { list.layoutInfo.visibleItemsInfo.mapNotNull { it.key as? String } }
        }
    val activity = rememberSdkPeopleActivity(owner, visible)
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Text(
            ui(R.string.people_in_1_s, serverName),
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.padding(horizontal = 24.dp, vertical = 12.dp),
        )
        LazyColumn(
            Modifier.navigationBarsPadding(),
            state = list,
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            items(members.items, key = { it.id }) { person ->
                val name = displayName(person.nickname, person.username) ?: person.id
                val personActivity = activity.firstOrNull { it.userId == person.id }
                ListItem(
                    headlineContent = {
                        Text(
                            name,
                            color = sdkNameColor(person, MaterialTheme.colorScheme.onSurface),
                            modifier = Modifier.testTag("member-name-${person.id}"),
                        )
                    },
                    supportingContent = { Text(sdkPresenceLabel(personActivity?.presence)) },
                    leadingContent = { SdkUserAvatar(owner, person.id, name) },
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
