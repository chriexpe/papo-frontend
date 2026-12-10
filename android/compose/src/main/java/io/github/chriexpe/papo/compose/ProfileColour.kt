package io.github.chriexpe.papo.compose

import androidx.compose.ui.graphics.Color

/** Draw the supplied role colour, falling back only for native presentation. */
internal fun roleColor(raw: String, fallback: Color): Color = runCatching {
    Color(android.graphics.Color.parseColor(raw))
}
    .getOrDefault(fallback)
