package io.github.chriexpe.papo.compose

import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class MessageLinksTest {
    @Test
    fun downloadsPublishTheExactBytes() = runBlocking {
        val context = downloadTestContext()
        val file = context.cacheDir.resolve("download-${System.nanoTime()}.gif")
        file.writeBytes(context.assets.open("demo/animation.gif").use { it.readBytes() })
        try {
            val uri =
                saveMediaDownload(context, "Papo download fixture.gif", "image/gif") { output ->
                    file.inputStream().use { it.copyTo(output) }
                }
            try {
                assertArrayEquals(
                    file.readBytes(),
                    context.contentResolver.openInputStream(uri)!!.use { it.readBytes() },
                )
                context.contentResolver
                    .query(
                        uri,
                        arrayOf(
                            android.provider.MediaStore.MediaColumns.IS_PENDING,
                            android.provider.MediaStore.MediaColumns.MIME_TYPE,
                        ),
                        null,
                        null,
                        null,
                    )!!
                    .use { cursor ->
                        assertTrue(cursor.moveToFirst())
                        assertEquals(0, cursor.getInt(0))
                        assertEquals("image/gif", cursor.getString(1))
                    }
            } finally {
                context.contentResolver.delete(uri, null, null)
            }
        } finally {
            file.delete()
        }
    }

    private fun downloadTestContext(): android.content.Context {
        val base = InstrumentationRegistry.getInstrumentation().targetContext
        return object : android.content.ContextWrapper(base) {
                override fun getSharedPreferences(name: String, mode: Int) =
                    super.getSharedPreferences(
                        if (name == SDK_NATIVE_PREFERENCES) "download-test-fixture" else name,
                        mode,
                    )
            }
            .also { it.getSharedPreferences(SDK_NATIVE_PREFERENCES, 0).edit().clear().commit() }
    }

    @Test
    fun interruptedSourceNeverPublishesAPartialDownload() = runBlocking {
        val context = downloadTestContext()
        for (failure in
            listOf(
                java.io.IOException("truncated source"),
                kotlinx.coroutines.CancellationException("cancelled save"),
            )) {
            val name = "Papo-unfinished-${System.nanoTime()}.bin"
            val caught =
                try {
                    saveMediaDownload(context, name, "application/octet-stream") { output ->
                        output.write(byteArrayOf(1, 2, 3))
                        throw failure
                    }
                    null
                } catch (error: Exception) {
                    error
                }
            assertEquals(
                "The original source failure is retained",
                failure.javaClass,
                caught?.javaClass,
            )
            assertEquals(failure.message, caught?.message)
            context.contentResolver
                .query(
                    android.provider.MediaStore.Downloads.EXTERNAL_CONTENT_URI,
                    arrayOf(android.provider.MediaStore.MediaColumns._ID),
                    "${android.provider.MediaStore.MediaColumns.DISPLAY_NAME} = ?",
                    arrayOf(name),
                    null,
                )!!
                .use { cursor ->
                    assertEquals("No partial or pending download should remain", 0, cursor.count)
                }
        }
    }

    @Test
    fun chosenDocumentFolderReceivesExactBytesAndRevokedFoldersFailClearly() = runBlocking {
        val context = downloadTestContext()
        val preferences = context.getSharedPreferences(SDK_NATIVE_PREFERENCES, 0)
        val tree =
            android.provider.DocumentsContract.buildTreeDocumentUri(
                InstrumentationRegistry.getInstrumentation().context.packageName + ".documents",
                "root",
            )
        val file =
            context.cacheDir.resolve("document-download-${System.nanoTime()}.gif").apply {
                writeBytes(context.assets.open("demo/animation.gif").use { it.readBytes() })
            }
        try {
            preferences
                .edit()
                .putString("download-tree", tree.toString())
                .putString("download-label", "Papo test folder")
                .commit()
            assertEquals("Papo test folder", downloadLocation(context))
            InstrumentationRegistry.getInstrumentation()
                .uiAutomation
                .adoptShellPermissionIdentity("android.permission.MANAGE_DOCUMENTS")
            val uri =
                saveMediaDownload(context, "fixture.gif", "image/gif") { output ->
                    file.inputStream().use { it.copyTo(output) }
                }
            try {
                assertArrayEquals(
                    file.readBytes(),
                    context.contentResolver.openInputStream(uri)!!.use { it.readBytes() },
                )
            } finally {
                android.provider.DocumentsContract.deleteDocument(context.contentResolver, uri)
            }
            preferences
                .edit()
                .putString("download-tree", "content://missing.papo.fixture/tree/root")
                .commit()
            var failed = false
            try {
                saveMediaDownload(context, "fixture.gif", "image/gif") { output ->
                    file.inputStream().use { it.copyTo(output) }
                }
            } catch (_: Exception) {
                failed = true
            }
            assertTrue(
                "An unavailable folder must fail instead of silently saving somewhere else",
                failed,
            )
        } finally {
            InstrumentationRegistry.getInstrumentation().uiAutomation.dropShellPermissionIdentity()
            preferences.edit().clear().commit()
            file.delete()
        }
    }
}
