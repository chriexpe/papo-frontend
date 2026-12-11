package io.github.chriexpe.papo.compose

import android.content.SharedPreferences
import androidx.compose.runtime.*

/** Device preferences have one observable source; account data stays in core. */
@Stable
internal class ClientPreferences(private val storage: SharedPreferences? = null) {
    private var values by mutableStateOf(storage?.all.orEmpty().toMap())
    private val listener = SharedPreferences.OnSharedPreferenceChangeListener { _, _ ->
        values = storage?.all.orEmpty().toMap()
    }

    init {
        storage?.registerOnSharedPreferenceChangeListener(listener)
    }

    fun close() {
        storage?.unregisterOnSharedPreferenceChangeListener(listener)
    }

    fun boolean(key: String, default: Boolean = true) = values[key] as? Boolean ?: default

    fun string(key: String, default: String = "") = values[key] as? String ?: default

    fun set(key: String, value: Boolean) {
        storage?.edit()?.putBoolean(key, value)?.apply()
        values = values + (key to value)
    }

    fun set(key: String, value: String) {
        storage?.edit()?.putString(key, value)?.apply()
        values = values + (key to value)
    }

    fun highlightColor(key: String, fallback: String): androidx.compose.ui.graphics.Color =
        runCatching {
            androidx.compose.ui.graphics.Color(
                android.graphics.Color.parseColor(string(key, fallback))
            )
        }
        .getOrElse {
            androidx.compose.ui.graphics.Color(android.graphics.Color.parseColor(fallback))
        }

    val theme
        get() = string("theme", "System")

    val glass
        get() = boolean("glass")

    val avatars
        get() = boolean("avatars")

    val timestamps
        get() = boolean("timestamps")

    val animations
        get() = boolean("animations")

    val compact
        get() = boolean("compact", false)

    val uiDensity
        get() =
            UiDensity.entries.firstOrNull { it.value == string("ui-density", "normal") }
                ?: UiDensity.Normal

    /**
     * Message text size, spacing, grouping and stacking: this device's, one value for every
     * account, as desktop keeps them (the backend cannot save one display field alone).
     */
    val messageAppearance: MessageAppearance
        get() =
            MessageAppearance(
                font = AccountFontSize.from(string("message-font", AccountFontSize.Normal.value)),
                density = MessageDensity.from(string("message-density")),
                stacked = boolean("message-stacked", true),
                grouped = boolean("message-grouped", true),
            )

    fun setMessageFont(font: AccountFontSize) = set("message-font", font.value)

    fun setMessageDensity(density: MessageDensity) = set("message-density", density.value)

    fun setMessageStacked(enabled: Boolean) = set("message-stacked", enabled)

    fun setMessageGrouping(enabled: Boolean) = set("message-grouped", enabled)

    val replyNotifications
        get() = boolean("reply-notifications")

    val enterToSend
        get() = boolean("enter-to-send", false)

    val catchUpHourglass
        get() = boolean("catch-up-hourglass")

    val openNewest
        get() = boolean("open-newest")

    val showDescription
        get() = boolean("description", false)

    val trustedDomains
        get() = runCatching {
            val items = org.json.JSONArray(string("trusted-domains", "[]"))
            (0 until items.length()).mapNotNull { trustedDomain(items.getString(it)) }.toSet()
        }
            .getOrDefault(emptySet())

    fun trust(host: String) {
        trustedDomain(host)?.let {
            set("trusted-domains", org.json.JSONArray((trustedDomains + it).sorted()).toString())
        }
    }

    fun untrust(host: String) {
        set("trusted-domains", org.json.JSONArray((trustedDomains - host).sorted()).toString())
    }
}

internal val LocalClientPreferences = compositionLocalOf { ClientPreferences() }
