package io.github.chriexpe.papo.compose

import androidx.compose.runtime.*
import com.papo.sdk.generated.FfiAccountId

private fun FfiAccountId.layoutKey() = "sdk-layout/$serverId/$userId/"

/**
 * Only the original native layout choices are local. Unavailable account font/density is not
 * cached.
 */
internal fun ClientPreferences.messageAppearance(account: FfiAccountId): MessageAppearance {
    val key = account.layoutKey()
    return MessageAppearance(
        density =
            if (boolean(key + "extra-compact", false)) MessageDensity.ExtraCompact
            else MessageDensity.Normal,
        grouped = boolean(key + "message-grouped", true),
        stacked = boolean(key + "extra-compact-stack", true),
    )
}

/**
 * Preserve the original page and preview editors while stating the missing account-sync contract.
 */
@Composable
internal fun SdkAppearanceSettings(owner: SdkSessionOwner, serverName: String) {
    val preferences = LocalClientPreferences.current
    val account = remember(owner) { owner.session.account() }
    val appearance = preferences.messageAppearance(account)
    var error by
        remember(owner) { mutableStateOf<Int?>(R.string.sdk_account_appearance_unavailable) }
    val gap = { error = R.string.sdk_account_appearance_unavailable }
    NativeAppearanceSettings(
        NativeAppearanceDisplay(
            url = account.serverId,
            me = account.userId,
            name = serverName,
            appearance = appearance,
            status = NativeAppearanceStatus(error = error),
            selectedDensity = MessageDensity.ExtraCompact.takeIf { appearance.extraCompact },
        ),
        NativeAppearanceActions(
            refresh = gap,
            retry = gap,
            font = { gap() },
            density = {
                preferences.set(
                    account.layoutKey() + "extra-compact",
                    it == MessageDensity.ExtraCompact,
                )
                if (it != MessageDensity.ExtraCompact) gap()
            },
            grouped = { preferences.set(account.layoutKey() + "message-grouped", it) },
            stacked = { preferences.set(account.layoutKey() + "extra-compact-stack", it) },
        ),
    )
}
