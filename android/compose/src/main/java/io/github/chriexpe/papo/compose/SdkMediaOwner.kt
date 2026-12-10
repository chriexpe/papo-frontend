package io.github.chriexpe.papo.compose

import androidx.compose.runtime.Composable
import com.papo.sdk.generated.FfiSession

/** Every native decoder captures the concrete owner installed around its original account UI. */
@Composable
internal fun requireSdkMediaOwner(session: FfiSession): SdkSessionOwner {
    val owner = checkNotNull(LocalSdkSessionOwner.current)
    check(owner.session === session)
    return owner
}
