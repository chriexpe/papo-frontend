package io.github.chriexpe.papo.compose

import android.app.Activity
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import dev.chrisbanes.haze.HazeState

/** The exact original Compose palette, glass, typography and system-bar presentation. */
@Composable
internal fun SdkNativeAppTheme(
    appearance: ClientPreferences,
    updates: AppUpdates,
    content: @Composable () -> Unit,
) {
    val theme = appearance.theme
    val glass = appearance.glass
    val messageAppearance = MessageAppearance()
    val dark =
        when (theme) {
            "Dark" -> true
            "Light" -> false
            else -> isSystemInDarkTheme()
        }
    val view = LocalView.current
    SideEffect {
        (view.context as? Activity)?.window?.let { window ->
            WindowCompat.getInsetsController(window, view).apply {
                isAppearanceLightStatusBars = !dark
                isAppearanceLightNavigationBars = !dark
            }
        }
    }
    val colors =
        if (dark)
            darkColorScheme(
                primary = Color(0xFF6BB1FF),
                onPrimary = Color(0xFF001D36),
                primaryContainer = Color(0xFF123A62),
                secondaryContainer = Color(0xFF123A62),
                onSecondaryContainer = Color(0xFFBEDDFF),
                background = Color(0xFF161618),
                surface = Color(0xFF1F1F22),
                surfaceContainer = Color(0xFF29292E),
                surfaceContainerLow = Color(0xFF1F1F22),
                surfaceContainerHigh = Color(0xFF2C2C30),
                surfaceContainerHighest = Color(0xFF323236),
                outline = Color(0xFF85858F),
                outlineVariant = Color(0xFF3C3C44),
                onBackground = Color(0xFFF4F4F7),
                onSurface = Color(0xFFF4F4F7),
                onSurfaceVariant = Color(0xFFB9BBC4),
            )
        else
            lightColorScheme(
                primary = Color(0xFF0060C5),
                primaryContainer = Color(0xFFD9E9FF),
                secondaryContainer = Color(0xFFD9E9FF),
                onSecondaryContainer = Color(0xFF00325A),
                background = Color(0xFFF9FAFC),
                surface = Color(0xFFF4F4F7),
                surfaceContainer = Color(0xFFECEEF3),
                surfaceContainerLow = Color(0xFFF4F4F7),
                surfaceContainerHigh = Color(0xFFE6E8ED),
                surfaceContainerHighest = Color(0xFFDEE1E7),
                outline = Color(0xFF777C85),
                outlineVariant = Color(0xFFD9DCE3),
                onBackground = Color(0xFF191B21),
                onSurface = Color(0xFF191B21),
                onSurfaceVariant = Color(0xFF555D69),
            )
    MaterialTheme(
        colorScheme = colors,
        typography = remember(messageAppearance.font) { messageTypography(messageAppearance.font) },
    ) {
        val haze = remember { HazeState() }
        CompositionLocalProvider(
            LocalHaze provides haze,
            LocalAppUpdates provides updates,
            LocalClientPreferences provides appearance,
            LocalUiDimensions provides UiDimensions(appearance.uiDensity),
            LocalMessageAppearance provides messageAppearance,
            LocalGlass provides glass,
            LocalContentColor provides colors.onSurface,
        ) {
            Box(Modifier.fillMaxSize().background(colors.background)) { content() }
        }
    }
}

/** Native per-account layout choices keep their original presentation scope. */
@Composable
internal fun SdkAccountPresentation(owner: SdkSessionOwner?, content: @Composable () -> Unit) {
    val appearance =
        owner?.let { LocalClientPreferences.current.messageAppearance(it.account) }
            ?: MessageAppearance()
    MaterialTheme(typography = remember(appearance.font) { messageTypography(appearance.font) }) {
        CompositionLocalProvider(LocalMessageAppearance provides appearance) { content() }
    }
}
