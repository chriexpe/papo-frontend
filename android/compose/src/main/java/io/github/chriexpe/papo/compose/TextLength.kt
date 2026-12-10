package io.github.chriexpe.papo.compose

/** The native editor character counter uses Unicode code points. */
internal fun String.codePointsCount() = codePointCount(0, length)
