package io.github.chriexpe.papo.compose

import android.content.Context
import android.net.Uri
import com.papo.sdk.generated.FfiAttachmentPayload
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.launch

/**
 * Adds picked files to the tray. Each is copied into the SDK's staging as it arrives; the tile
 * shows at once, and a file that cannot be read leaves the tray with a note.
 */
internal fun ConversationComposer.attach(
    context: Context,
    uris: List<Uri>,
    name: String? = null,
    ownedFile: java.io.File? = null,
) {
    uris.forEach { uri ->
        val picked = context.describe(uri).let { if (name != null) it.copy(name = name) else it }
        val input = runCatching { session.beginAttachmentInput() }.getOrNull() ?: return@forEach
        val key = UUID.randomUUID().toString()
        // The capture is also the tile's preview (and the image editor's source), so it stays
        // until the tile leaves the tray.
        ownedFile?.let { ownedFiles[key] = it }
        tiles =
            tiles +
                ComposerTile(
                    key,
                    picked.name,
                    picked.mime,
                    picked.sizeBytes,
                    uri,
                    FfiAttachmentPayload.Pending(input.pending()),
                    copying = true,
                )
        bodyChanged()
        copies[key] = work.launch {
            // Whether the file was still in the tray when its copy ended: one already
            // sent or removed leaves the draft as it is.
            var inTray = false
            try {
                input.copyFrom(context, uri)
                input.finish()
                inTray = tiles.any { it.key == key }
                // From here the tile holds the staged file itself, which is what a draft
                // saves and a send takes; the unfinished copy's handle is done with.
                val staged = input.pending().wait()
                tiles = tiles.map { tile ->
                    if (tile.key == key)
                        tile.copy(
                            copying = false,
                            payload = FfiAttachmentPayload.Staged(staged),
                        )
                    else tile
                }
                // Staging succeeded; an inspection that cannot run leaves the file unread.
                val reading = runCatching {
                    session.inspect(staged)
                }
                    .getOrDefault(TileReading(TileInspection.Unknown))
                tiles = tiles.map { tile ->
                    if (tile.key == key)
                        tile.copy(
                            inspection = reading.inspection,
                            picture = reading.picture,
                        )
                    else tile
                }
            } catch (cancellation: CancellationException) {
                input.cancel()
                throw cancellation
            } catch (_: Exception) {
                input.cancel()
                // A tile removed while it copied is no failure.
                inTray = tiles.any { it.key == key }
                if (inTray) {
                    tiles = tiles.filterNot { it.key == key }
                    problem = ui(R.string.couldn_t_attach_this_file)
                    sweepOwnedFiles()
                }
            } finally {
                copies.remove(key)
            }
            if (inTray) bodyChanged()
            sweepOwnedFiles()
            retireIfIdle()
        }
    }
}
