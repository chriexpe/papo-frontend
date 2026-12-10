package io.github.chriexpe.papo.compose

/** Main's appearance controls read SDK values and their native form's current outcome. */
internal data class NativeAppearanceDisplay(
    val url: String,
    val me: String,
    val name: String,
    val appearance: MessageAppearance,
    val status: NativeAppearanceStatus,
    val selectedFont: AccountFontSize? = null,
    val selectedDensity: MessageDensity? = null,
    val isDemo: Boolean = false,
)

internal data class NativeAppearanceStatus(
    val busy: Boolean = false,
    val error: Int? = null,
)

internal class NativeAppearanceActions(
    val refresh: () -> Unit,
    val retry: () -> Unit,
    val font: (AccountFontSize) -> Unit,
    val density: (MessageDensity) -> Unit,
    val grouped: (Boolean) -> Unit,
    val stacked: (Boolean) -> Unit,
)
