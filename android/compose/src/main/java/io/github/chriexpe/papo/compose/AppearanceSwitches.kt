package io.github.chriexpe.papo.compose

/** Native appearance wording and defaults, independent of account storage. */
internal data class AppearanceSwitch(
    val key: String,
    val title: String,
    val summary: String,
    val default: Boolean = true,
)

internal val appearanceSwitches
    get() =
        listOf(
            AppearanceSwitch(
                "catch-up-hourglass",
                ui(R.string.catch_up_hourglass),
                ui(R.string.show_skipped_unread_blocks_and_their_navigation_controls),
            ),
            AppearanceSwitch(
                "open-newest",
                ui(R.string.open_at_newest_message),
                ui(R.string.turn_off_to_return_to_where_you_left_off),
            ),
            AppearanceSwitch(
                "avatars",
                ui(R.string.show_avatars),
                ui(R.string.keep_profile_pictures_beside_messages),
            ),
            AppearanceSwitch(
                "enter-to-send",
                ui(R.string.enter_to_send),
                ui(R.string.enter_to_send_description),
                false,
            ),
            AppearanceSwitch(
                "timestamps",
                ui(R.string.show_timestamps),
                ui(R.string.display_the_time_beside_each_author),
            ),
            AppearanceSwitch(
                "animations",
                ui(R.string.animate_gifs_and_stickers),
                ui(R.string.turn_off_motion_while_keeping_images_visible),
            ),
            AppearanceSwitch(
                "description",
                ui(R.string.show_channel_description_on_open),
                ui(R.string.expand_it_for_six_seconds_tap_to_keep_it_open),
                false,
            ),
        )
