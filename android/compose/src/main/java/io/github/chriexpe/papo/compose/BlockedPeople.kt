package io.github.chriexpe.papo.compose

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.launch

/**
 * Settings › Blocked people: the SDK's block list for this account, read again from the server when
 * the page opens; Unblock acts at once, and the list follows the SDK.
 */
@Composable
internal fun BlockedPeopleSettings(scope: AccountScope, serverName: String) {
    var loading by remember(scope.account) { mutableStateOf(true) }
    var error by remember(scope.account) { mutableStateOf("") }
    var retry by remember(scope.account) { mutableIntStateOf(0) }
    var pending by remember(scope.account) { mutableStateOf<Set<String>>(emptySet()) }
    val coroutines = rememberCoroutineScope()
    val people = scope.blockedPeople
    LaunchedEffect(scope.account, retry) {
        loading = true
        error = ""
        try {
            scope.session.operations().blockedUsers()
        } catch (cancellation: CancellationException) {
            throw cancellation
        } catch (_: Exception) {
            error = ui(R.string.social_request_failed)
        } finally {
            loading = false
        }
    }
    LazyColumn(
        Modifier.fillMaxSize().testTag("blocked-people"),
        contentPadding = PaddingValues(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item {
            Text(
                ui(R.string.blocked_people_on_server, serverName),
                style = MaterialTheme.typography.bodyMedium,
            )
        }
        item {
            Text(
                ui(R.string.blocked_people_summary),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (loading && people.isEmpty()) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
        if (error.isNotBlank()) item { SettingsError(error) { retry++ } }
        if (!loading && error.isBlank() && people.isEmpty())
            item { Text(ui(R.string.no_blocked_people)) }
        items(people, key = { it.id }) { person ->
            SettingsCard {
                ListItem(
                    headlineContent = {
                        Text(person.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    },
                    supportingContent = {
                        person.username?.let {
                            Text("@$it", maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    },
                    leadingContent = { UserAvatar(person.id, person.name) },
                )
                TextButton(
                    enabled = person.id !in pending,
                    modifier = Modifier.testTag("unblock-${person.id}"),
                    onClick = {
                        pending = pending + person.id
                        error = ""
                        coroutines.launch {
                            try {
                                scope.session.operations().unblockUser(person.id)
                            } catch (cancellation: CancellationException) {
                                throw cancellation
                            } catch (_: Exception) {
                                error = ui(R.string.social_request_failed)
                            } finally {
                                pending = pending - person.id
                            }
                        }
                    },
                ) {
                    Text(ui(R.string.unblock_person))
                }
            }
        }
    }
}
