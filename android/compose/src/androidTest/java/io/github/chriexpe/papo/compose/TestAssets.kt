package io.github.chriexpe.papo.compose

import androidx.test.platform.app.InstrumentationRegistry
import java.io.File

/** Reads a sample file the test APK carries under `assets/` (the app carries none). */
internal fun testAsset(path: String): ByteArray =
    InstrumentationRegistry.getInstrumentation().context.assets.open(path).use { it.readBytes() }

/** Copies a test APK sample into the app's cache, for code that plays from a file. */
internal fun testAssetFile(path: String): File {
    val target = InstrumentationRegistry.getInstrumentation().targetContext
    return File.createTempFile("asset-", "-" + path.substringAfterLast('/'), target.cacheDir)
        .apply { writeBytes(testAsset(path)) }
}
