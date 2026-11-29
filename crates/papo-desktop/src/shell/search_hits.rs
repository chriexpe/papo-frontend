//! Draws the search results (`docs/design.md` §10, Search): each a
//! message on its own from what the hit carries, under its channel's line
//! when that differs from the result above, the opened one on
//! `highlight.selected`; only the rows on screen are built and the next
//! page's skeleton stands at the end while it loads. Shrunk (`PanelPeek`),
//! the opened result in one line. Pure.

use std::borrow::Cow;
use std::sync::Arc;

use papo_sdk_ui::SearchResultItem;
use rune::{El, GrowthSpec, KeyEvent, ScrollSpec, col, el, memo, row, text};

use super::Shell;
use super::search::{Found, Paging, SEARCH_FIELD_KEY, Search, hit_row_key};
use crate::design::{
    FOCUS_RING_PT, Look, RADIUS_PILL, SPACE_LG, SPACE_MD, SPACE_SM, TYPE_CAPTION, TYPE_SMALL,
};
use crate::strings;
use crate::timeline::standalone::standalone_hit;
use crate::timeline::{OpenTimeline, Style};

/// A result's height before it is measured, in points.
const ESTIMATED_HIT_PT: f32 = 88.0;

/// The results, newest first; only the ones on screen are built. Past
/// the last, a skeleton row stands in for the next page while it loads,
/// or its Try again after it failed.
pub(super) fn hits(search: &Search, style: &Style, max_height_pt: f32) -> El {
    let Found::Ready(results) = &search.found else {
        return el();
    };
    let look = &style.look;
    let tail = usize::from(search.paging != Paging::Idle);
    let count = results.items().len() + tail;
    let row_style = style.clone();
    col()
        .key("search-results")
        .w_full()
        .max_h(max_height_pt)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .px(look.space(SPACE_SM))
        .pb(look.space(SPACE_SM))
        .child(
            col()
                .key("search-rows")
                .w_full()
                .role("list")
                .label(strings::search_results_list())
                .focus_group()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    ESTIMATED_HIT_PT,
                    |shell: &Shell, index| {
                        Cow::Owned(
                            shell
                                .shown_results()
                                .and_then(|results| results.items().get(index))
                                .map_or_else(
                                    || format!("search-more-{index}"),
                                    |item| hit_row_key(item.id()),
                                ),
                        )
                    },
                    move |shell: &Shell, index| hit_row(shell, index, &row_style),
                )
                .on_visible_rows(|shell: &mut Shell, range| shell.search_rows_visible(range)),
        )
}

/// Result `index`, under its channel's line when that differs from the
/// result above; past the last, the next page's skeleton.
fn hit_row(shell: &Shell, index: usize, style: &Style) -> El {
    let look = style.look;
    let (Some(open), Some(search), Some(results)) = (
        shell.tabs.shown(),
        shell.shown_search(),
        shell.shown_results(),
    ) else {
        return el();
    };
    let Some(item) = results.items().get(index) else {
        if search.paging == Paging::Failed {
            return page_failed(&look);
        }
        return el()
            .w_full()
            .h(ESTIMATED_HIT_PT - look.space(SPACE_SM))
            .my(look.space(SPACE_SM) / 2.0)
            // Concentric with the panel: the list's side padding, one
            // `space.sm`, is the smaller gap at its corners.
            .radius(Look::nested_radius(
                look.radius(RADIUS_PILL),
                look.space(SPACE_SM),
            ))
            .fill(look.palette.surface_hover)
            .busy(true)
            .label(strings::search_loading());
    };
    let above = index
        .checked_sub(1)
        .and_then(|above| results.items().get(above));
    let channel_line = (above.is_none_or(|above| above.channel != item.channel))
        .then(|| item.channel_name.clone())
        .flatten();
    let marked = search.opened == Some(item.id());
    let first = index == 0;
    let id = item.id();
    let (whole, media) = whole_message(search, item, open.key.account, style);
    let version = (
        style.look,
        style.layout,
        style.today,
        Arc::as_ptr(&item.content) as usize,
        open.resources
            .as_ref()
            .map(|resources| Arc::as_ptr(resources) as usize),
        marked,
        channel_line.is_some(),
        open.revealed(id),
        whole.as_ref().map(|message| Arc::as_ptr(message) as usize),
        media,
        style.emoji.of_content(open.key.account, &item.content),
        style
            .avatars
            .of_message(open.key.account, whole.as_deref().unwrap_or(&item.message))
            .cloned(),
    );
    memo(format!("hit-{id}"), version, || {
        let shown = standalone_hit::<Shell>(open, item, whole.as_deref(), style);
        let mut line = col()
            .key(hit_row_key(id))
            .w_full()
            .padding(look.space(SPACE_LG))
            // Concentric with the panel, whose edge is one `space.sm` out.
            .radius(Look::nested_radius(
                look.radius(RADIUS_PILL),
                look.space(SPACE_SM),
            ))
            .role("listitem")
            .label(strings::search_jump())
            .focusable(true)
            .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
            .on_press(move |shell: &mut Shell| shell.open_hit(id, false))
            .on_key(
                move |shell: &mut Shell, event: &KeyEvent, tx| match event.key {
                    rune::Key::Enter => {
                        shell.open_hit(id, true);
                        true
                    }
                    // ↑ on the first result goes back to the field.
                    rune::Key::Up if first => {
                        tx.focus(SEARCH_FIELD_KEY, true);
                        true
                    }
                    _ => false,
                },
            )
            .child(shown);
        line = if marked {
            line.fill(look.on_pill(look.palette.surface_pill_selected))
        } else {
            line.hover(look.on_pill(look.palette.surface_pill_hover))
        };
        col()
            .w_full()
            .children(channel_line.map(|name| {
                text(format!("#{name}"))
                    .font(look.font(TYPE_CAPTION))
                    .color(look.palette.text_muted)
                    .px(look.space(SPACE_LG))
                    .pt(look.space(SPACE_SM))
            }))
            .child(line)
    })
}

/// How the results draw: media and cards take the panel's box, 0.55 × its height (§10), as
/// pins' do, on their own surface.
pub(super) fn results_style(shell: &Shell, style: &Style, max_height_pt: f32) -> Style {
    let mut style = style.clone();
    let cap_pt = max_height_pt * papo_sdk_ui::HOST_HEIGHT_SHARE;
    let settings = shell.conversations.settings();
    style.media.bounds = papo_sdk_ui::MediaBounds::new(settings.image_size, f32::INFINITY, cap_pt);
    style.media.embed_bounds = papo_sdk_ui::MediaBounds::of_max_size(
        settings.embed_size.max_size_pt(),
        f32::INFINITY,
        cap_pt,
    );
    style.media.surface = crate::message_media::received::MediaSurface::Search;
    style
}

/// Result `item`'s whole message once hydrated, and what its media draw from, for its memo.
fn whole_message(
    search: &Search,
    item: &SearchResultItem,
    account: papo_sdk::AccountId,
    style: &Style,
) -> (
    Option<Arc<papo_sdk::Message>>,
    Option<crate::timeline::ReceivedSignature>,
) {
    let whole = search.hydrated.message(item.id()).cloned();
    let media = whole.as_ref().map(|message| {
        let at = crate::message_media::received::MediaAt {
            surface: style.media.surface,
            account,
            channel: item.channel,
            message: item.id(),
            index: 0,
        };
        crate::timeline::received_signature(at, message, &style.media)
    });
    (whole, media)
}

/// The opened result in one line, on `highlight.selected`.
pub(super) fn peek_line(
    open: &OpenTimeline,
    search: &Search,
    look: &Look,
    emoji: &crate::emoji_images::EmojiLooks,
) -> Option<El> {
    let id = search.opened?;
    let Found::Ready(results) = &search.found else {
        return None;
    };
    let item: &SearchResultItem = results.items().iter().find(|item| item.id() == id)?;
    let original = papo_sdk_ui::ReplyOriginal::Held {
        id,
        message: Arc::new(item.message.clone()),
        content: Arc::clone(&item.content),
    };
    super::pins_panel::peek_row(&original, open, look, emoji)
}

/// The next page failed: "Couldn't search. Try again" past the last result.
fn page_failed(look: &Look) -> El {
    row()
        .key("search-page-failed")
        .w_full()
        .px(look.space(SPACE_LG))
        .py(look.space(SPACE_MD))
        .gap(look.space(SPACE_SM))
        .center_y()
        .child(
            text(strings::search_failed())
                .font(look.font(TYPE_SMALL))
                .color(look.palette.danger)
                .role("alert"),
        )
        .child(
            row()
                .key("search-page-retry")
                .role("button")
                .label(strings::search_retry())
                .focusable(true)
                .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
                .on_press(|shell: &mut Shell| shell.search_page_retry())
                .child(
                    text(strings::search_retry())
                        .font(look.font(TYPE_SMALL))
                        .color(look.palette.link),
                ),
        )
}
