@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import io.github.chriexpe.papo.core.AccountChange
import io.github.chriexpe.papo.core.SessionView
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Temporary legacy caller of the unchanged native rows; removed at the SDK graph cutover. */
@Composable
internal fun SessionSettings(
    server: ServerState,
    model: PapoViewModel,
    feedback: (String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var sessions by remember { mutableStateOf<List<SessionView>?>(null) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    suspend fun load() {
        busy = true
        error = ""
        try {
            sessions = model.accountSessions(server)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = e.message ?: ui(R.string.couldn_t_load_sessions)
        } finally {
            busy = false
        }
    }
    LaunchedEffect(server.url, server.me) { load() }
    ConnectedSessionSettings(
        serverName = server.name,
        sessions = sessions?.map { ConnectedSessionRow(it.id, it.createdAt, it.expiresAt) },
        busy = busy,
        error = error,
        onReload = { scope.launch { load() } },
        onEnd = { id ->
            if (!busy) {
                busy = true
                scope.launch {
                    try {
                        model.accountChange(server, AccountChange.RevokeSession(id))
                        sessions = sessions.orEmpty().filterNot { it.id == id }
                        feedback(ui(R.string.session_ended))
                        load()
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (failure: Exception) {
                        error = failure.message ?: ui(R.string.couldn_t_end_session)
                    } finally {
                        busy = false
                    }
                }
            }
        },
    )
}
