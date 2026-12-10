package io.github.chriexpe.papo.compose

/** Values shown by the original single-person sheet, never a canonical people snapshot. */
internal data class NativeProfilePerson(
    val name: String,
    val username: String,
    val presence: String,
)

internal data class NativeProfileRole(val name: String, val color: String)

internal data class NativeProfileDetails(
    val loaded: Boolean,
    val statusMessage: String,
    val description: String,
    val createdAt: String,
    val roles: List<NativeProfileRole>,
)

internal data class NativeProfileDisplay(
    val account: Any,
    val me: String,
    val person: NativeProfilePerson?,
    val profile: NativeProfileDetails?,
    val blocked: Boolean?,
    val connection: String,
    val canResetPasswords: Boolean,
    val isDemo: Boolean = false,
)
