//! A framed example of the app (`docs/design.md` §8, a page's preview; §7, the showroom's
//! conversation): sample rows under a floating title pill and over a floating composer pill, on
//! the conversation's surface alone. So a preview shows what the Appearance settings change
//! beyond the rows themselves: the background colour and its gradient, glass and shadows on the
//! pills, the grain over all.
//!
//! The rows are inert (a preview takes no press and holds no focus) inside a viewport that
//! scrolls and starts at its newest row; the viewport reports where it is, so the rows' GIFs and
//! videos play by how much of them shows there. Presentation only: which rows, and their look,
//! are the caller's.

use rune::{El, Image, ScrollSpec, Transition, col, el, icon, row, text};

use crate::design::settings::TILE_OUTER_RADIUS;
use crate::design::{
    COMPOSER_HEIGHT, HEADER_PILL_HEIGHT, Look, PANE_EDGE_PT, RADIUS_AVATAR, RADIUS_COMPOSER,
    RADIUS_CONTROL, RADIUS_PILL, ROW_ICON_PT, SPACE_LG, SPACE_MD, SPACE_SM, Surfaces,
    TIMELINE_INSET, TYPE_BODY, TYPE_BODY_MEDIUM, TYPE_BODY_STRONG, TYPE_CAPTION,
    TYPE_CAPTION_MEDIUM, TYPE_SMALL,
};
use crate::icons::HASH;
use crate::shell::Shell;
use crate::strings;

/// The key of a preview's frame.
pub(crate) const SAMPLE_FRAME_KEY: &str = "sample-frame";
/// The key of the role example's name, drawn in the role's colour.
pub(crate) const ROLE_EXAMPLE_NAME_KEY: &str = "role-example-name";
/// The key of the role example's chip, filled with the role's colour.
pub(crate) const ROLE_EXAMPLE_CHIP_KEY: &str = "role-example-chip";

/// What a frame shows.
pub(crate) struct Sample<'a> {
    /// The sample channel's name, for the title pill and the composer.
    pub(crate) channel: &'a str,
    /// The sample rows, drawn by the conversation's renderer.
    pub(crate) rows: El,
    /// The frame's height in points.
    pub(crate) height_pt: f32,
}

/// `sample` framed as the app shows a conversation, at `look`.
pub(crate) fn framed(sample: Sample<'_>, look: &Look) -> El {
    let header_pt = look.space(SPACE_MD) * 2.0 + look.space(HEADER_PILL_HEIGHT);
    let foot_pt = look.space(SPACE_MD) * 2.0 + look.space(COMPOSER_HEIGHT);
    let radius = look.radius(TILE_OUTER_RADIUS);
    let viewport = col()
        .key("sample-rows")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        // The rows round off at the frame's corners; the pills over them stay outside the clip,
        // so their glass is never isolated in its layer.
        .clip_corners([radius; 4])
        .on_layout_tx(|shell: &mut Shell, rect, tx| {
            if !shell.sample_viewport_moved(rect[1], rect[3]) {
                tx.live_only();
            }
        })
        .child(
            col()
                .w_full()
                .px(look.space(TIMELINE_INSET))
                .pt(header_pt)
                .pb(foot_pt)
                // An example: the pointer and the keyboard pass through to the viewport.
                .inert()
                .child(sample.rows),
        );
    let conversation = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .radius(radius)
        .fill(look.palette.surface_content)
        .child(viewport)
        .child(header(sample.channel, look))
        .child(composer(sample.channel, look));
    row()
        .key(SAMPLE_FRAME_KEY)
        .w_full()
        .h(sample.height_pt)
        // Shown with its page at once, as the page's rows are: no fade layer over its pills'
        // glass.
        .transition(Transition::identity())
        .radius(radius)
        .border(PANE_EDGE_PT, look.palette.line_subtle)
        .role("group")
        .label(strings::showroom_example_label())
        .child(conversation)
}

/// The title pill over the rows, and the example's tag at the other end.
fn header(channel: &str, look: &Look) -> El {
    let tag = row()
        .h(look.space(HEADER_PILL_HEIGHT))
        .px(look.space(SPACE_LG))
        .center_y()
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .child(
            text(strings::showroom_example_tag())
                .font(look.font(TYPE_CAPTION_MEDIUM))
                .color(look.palette.text_secondary),
        );
    row()
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .padding(look.space(SPACE_MD))
        .gap(look.space(SPACE_MD))
        .center_y()
        .justify_between()
        .transition(Transition::identity())
        .a11y_hidden()
        .child(title_pill(channel, look))
        .child(tag)
}

/// A channel's title pill (§3), as an example: the channel's mark and name on a floating pill.
pub(crate) fn title_pill(channel: &str, look: &Look) -> El {
    row()
        .h(look.space(HEADER_PILL_HEIGHT))
        .px(look.space(SPACE_LG))
        .gap(look.space(SPACE_SM))
        .center_y()
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .child(icon(&HASH, ROW_ICON_PT).color(look.palette.text_muted))
        .child(
            text(channel.to_owned())
                .font(look.font(TYPE_BODY_MEDIUM))
                .color(look.palette.text_primary)
                .max_lines(1),
        )
}

/// The composer pill under the rows.
fn composer(channel: &str, look: &Look) -> El {
    el().pin(Some(0.0), None, Some(0.0), Some(0.0))
        .padding(look.space(SPACE_MD))
        .transition(Transition::identity())
        .a11y_hidden()
        .child(composer_pill(channel, look))
}

/// The composer pill (§3) with its placeholder, as an example: drawn, never typed into.
pub(crate) fn composer_pill(channel: &str, look: &Look) -> El {
    row()
        .w_full()
        .h(look.space(COMPOSER_HEIGHT))
        .px(look.space(SPACE_LG))
        .center_y()
        .radius(look.radius(RADIUS_COMPOSER))
        .pill_surface(look)
        .child(
            text(strings::composer_placeholder(channel))
                .font(look.font(TYPE_BODY))
                .color(look.palette.text_muted)
                .max_lines(1),
        )
}

/// Notifications' example: a notification's title and body as the notifier words them, beside
/// the app's icon, on a floating card tagged as an example, with a line saying the system draws
/// the real one. Never posted.
pub(crate) fn notification(title: &str, body: &str, icon_image: Option<&Image>, look: &Look) -> El {
    let icon_tile = match icon_image {
        Some(image) => el()
            .size(NOTIFICATION_ICON_PT, NOTIFICATION_ICON_PT)
            .radius(look.radius(RADIUS_CONTROL))
            .pixels(image.pixels()),
        None => el()
            .size(NOTIFICATION_ICON_PT, NOTIFICATION_ICON_PT)
            .radius(look.radius(RADIUS_CONTROL))
            .fill(look.palette.surface_hover),
    };
    let card = row()
        .w_full()
        .padding(look.space(SPACE_LG))
        .gap(look.space(SPACE_LG))
        .items_start()
        .radius(look.radius(TILE_OUTER_RADIUS))
        .pill_surface(look)
        .child(icon_tile.a11y_hidden())
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(look.space(SPACE_SM) / 2.0)
                .child(
                    text(title.to_owned())
                        .font(look.font(TYPE_BODY_STRONG))
                        .color(look.palette.text_primary)
                        .max_lines(1),
                )
                .child(
                    text(body.to_owned())
                        .font(look.font(TYPE_SMALL))
                        .color(look.palette.text_secondary)
                        .max_lines(2),
                ),
        )
        .child(
            text(strings::showroom_example_tag())
                .font(look.font(TYPE_CAPTION_MEDIUM))
                .color(look.palette.text_muted)
                .a11y_hidden(),
        );
    col()
        .key("notification-example")
        .w_full()
        .gap(look.space(SPACE_SM))
        .role("group")
        .label(strings::showroom_notification_label())
        .child(card)
        .child(
            el().px(look.space(SPACE_SM)).child(
                text(strings::showroom_notification_note())
                    .font(look.font(TYPE_CAPTION))
                    .color(look.palette.text_muted),
            ),
        )
}

/// A role's example: a sample author's name in the role's colour as messages draw it, a line of
/// text, and the role's chip as cards draw it; neutral without a colour.
pub(crate) fn role_example(role: &str, rgb: Option<[u8; 3]>, look: &Look) -> El {
    let author = crate::showroom::name_of(crate::showroom::BIA).map_or("", |(name, _)| name);
    let name_colour = rgb.map_or(look.palette.text_primary, |rgb| {
        crate::design::role_ink(rgb, &look.palette)
    });
    let (chip_fill, chip_edge) = rgb.map_or(
        (look.palette.surface_content, look.palette.line_subtle),
        |rgb| {
            let fill = crate::design::role_chip_fill(rgb, &look.palette);
            (fill, fill)
        },
    );
    let chip = el()
        .key(ROLE_EXAMPLE_CHIP_KEY)
        .px(look.space(SPACE_SM))
        .py(look.space(SPACE_SM) / 2.0)
        .radius(look.radius(RADIUS_CONTROL))
        .fill(chip_fill)
        .border(1.0, chip_edge)
        .child(
            text(role.to_owned())
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_secondary),
        );
    row()
        .key("role-example")
        .w_full()
        .padding(look.space(SPACE_LG))
        .gap(look.space(SPACE_LG))
        .items_start()
        .radius(look.radius(TILE_OUTER_RADIUS))
        .fill(look.palette.surface_content)
        .border(PANE_EDGE_PT, look.palette.line_subtle)
        .role("group")
        .label(strings::showroom_example_label())
        .child(
            el().size(ROLE_AVATAR_PT, ROLE_AVATAR_PT)
                .center()
                .radius(look.radius(RADIUS_AVATAR))
                .fill(look.palette.surface_hover)
                .a11y_hidden()
                .child(
                    text(crate::rail::initial(author))
                        .font(look.font(TYPE_CAPTION_MEDIUM))
                        .color(look.palette.text_secondary),
                ),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(look.space(SPACE_SM) / 2.0)
                .child(
                    text(author.to_owned())
                        .key(ROLE_EXAMPLE_NAME_KEY)
                        .font(look.font(TYPE_BODY_STRONG))
                        .color(name_colour),
                )
                .child(
                    text(strings::showroom_role_example())
                        .font(look.font(TYPE_BODY))
                        .color(look.palette.text_primary),
                ),
        )
        .child(chip)
}

/// The notification example's icon, in points.
const NOTIFICATION_ICON_PT: f32 = 36.0;
/// The role example's avatar, in points (Normal's).
const ROLE_AVATAR_PT: f32 = 34.0;
