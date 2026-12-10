package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiAccountId
import com.papo.sdk.generated.FfiDisplayPreferences

private fun FfiAccountId.nativeAppearanceKey() = "sdk-layout/$serverId/$userId/"

/**
 * Only native layout choices use preferences. Backend font/density/avatar/time fields are inputs.
 */
internal fun ClientPreferences.messageAppearance(
    account: FfiAccountId,
    display: FfiDisplayPreferences?,
) =
    MessageAppearance(
        font = AccountFontSize.from(display?.fontSize),
        density =
            if (boolean(account.nativeAppearanceKey() + "extra-compact", false))
                MessageDensity.ExtraCompact
            else MessageDensity.from(display?.messageDensity),
        stacked = boolean(account.nativeAppearanceKey() + "extra-compact-stack", true),
        grouped = boolean(account.nativeAppearanceKey() + "message-grouped", true),
    )

internal fun ClientPreferences.setExtraCompact(account: FfiAccountId, enabled: Boolean) =
    set(account.nativeAppearanceKey() + "extra-compact", enabled)

internal fun ClientPreferences.setExtraCompactStacked(account: FfiAccountId, enabled: Boolean) =
    set(account.nativeAppearanceKey() + "extra-compact-stack", enabled)

internal fun ClientPreferences.setMessageGrouping(account: FfiAccountId, enabled: Boolean) =
    set(account.nativeAppearanceKey() + "message-grouped", enabled)
