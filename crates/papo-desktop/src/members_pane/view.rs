//! Draws the members pane and its sheet (`docs/design.md` §10, Members pane): one virtual list
//! of blocks, each group's header sticking to the top while its rows scroll, and inside each
//! open group a virtual list of 40 pt rows, so a server of thousands builds only the rows on
//! screen. Pure: reads the shell.
//!
//! A header folds and unfolds its group (press, Enter or Space); a row opens the person's card
//! beside it. The rows are one list the arrows move through, with one Tab stop.

use std::borrow::Cow;

use papo_sdk_ui::{ListedMember, PresenceMark, display_name};
use rune::{Color, El, GrowthSpec, ScrollSpec, Transition, col, el, icon, row, text};

use super::Block;
use crate::avatar_photos::AvatarPhoto;
use crate::design::{
    AVATAR_ROW, FOCUS_RING_PT, Look, MEMBER_HEADER_PT, MEMBER_ROW_PT, MEMBERS_WIDTH_PT,
    RADIUS_CONTROL, RADIUS_PILL, SPACE_LG, SPACE_MD, SPACE_SM, Surfaces, TYPE_BODY, TYPE_CAPTION,
    TYPE_CAPTION_MEDIUM, role_ink,
};
use crate::icons::{CHEVRON_DOWN, CHEVRON_RIGHT};
use crate::member_folds::MemberGroup;
use crate::shell::Shell;
use crate::shell::call_keys::HearsCallKeys;
use crate::strings;

/// The element key of the docked pane.
pub(crate) const MEMBERS_PANE_KEY: &str = "members-pane";
/// The element key of the sheet.
pub(crate) const MEMBERS_SHEET_KEY: &str = "members-sheet";
/// The element key of the list's scroll viewport.
const MEMBERS_SCROLL_KEY: &str = "members-scroll";
/// The sheet's height at most, as a share of the conversation's.
const SHEET_HEIGHT_SHARE: f32 = 0.7;
/// Placeholder rows while the roster loads.
const LOADING_ROWS: usize = 3;
/// The icon at a header's end, in points.
const CHEVRON_PT: f32 = 14.0;

/// The element key of person `user`'s row.
pub(crate) fn member_row_key(user: papo_sdk::Uuid) -> String {
    format!("member-{user}")
}

/// The element key of `group`'s header.
pub(crate) fn group_key(group: MemberGroup) -> &'static str {
    match group {
        MemberGroup::Online => "members-online",
        MemberGroup::Offline => "members-offline",
    }
}

/// The docked pane, beside the conversation, while it shows.
pub(crate) fn docked(shell: &Shell, look: &Look) -> Option<El> {
    shell.members_server()?;
    if !shell.members().docked_shown() {
        return None;
    }
    Some(
        col()
            .key(MEMBERS_PANE_KEY)
            .w(MEMBERS_WIDTH_PT)
            .h_full()
            .px(look.space(SPACE_SM))
            .fill(look.palette.surface_sidebar)
            // A landmark, so F6 reaches it (`docs/design.md` §12).
            .role("complementary")
            .label(strings::members_title())
            .child(list(shell, look.palette.surface_sidebar, look)),
    )
}

/// The sheet grown from the actions pill on a narrower window, one gap under it, while open.
/// `height_pt` is the conversation's height.
pub(crate) fn sheet(shell: &Shell, height_pt: f32, look: &Look) -> Option<El> {
    shell.members_server()?;
    if !shell.members().sheet_shown() {
        return None;
    }
    let top =
        look.space(SPACE_LG) + look.space(crate::design::HEADER_PILL_HEIGHT) + look.space(SPACE_MD);
    let height = (height_pt * SHEET_HEIGHT_SHARE).min(height_pt - top - look.space(SPACE_LG));
    let sheet = col()
        .key(MEMBERS_SHEET_KEY)
        .w(MEMBERS_WIDTH_PT)
        .h(height.max(0.0))
        .padding(look.space(SPACE_SM))
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .role("dialog")
        .label(strings::members_title())
        // As the settings panel: what is behind takes no hover or press while it shows, and
        // Escape or a press outside closes it. A card opened from a row is a menu over it.
        .modal_tx(true, Shell::close_members_sheet)
        .hearing_call_keys()
        .child(list(shell, look.palette.surface_pill, look));
    // The holder stays out of the default opacity transition, so it never isolates the glass
    // sheet into an offscreen layer (as the settings panel's does).
    Some(
        row()
            .pin(None, Some(top), Some(look.space(SPACE_LG)), None)
            .transition(Transition::identity())
            .child(sheet),
    )
}

/// The list: one virtual row per block, scrolling in the pane. `surface` is what the rows sit on.
fn list(shell: &Shell, surface: Color, look: &Look) -> El {
    let blocks = shell.member_blocks();
    let draw = Draw {
        look: *look,
        surface,
        version: shell.members().version(),
    };
    let build = draw.clone();
    let rows = col()
        .key("members-list")
        .w_full()
        .role("listbox")
        .label(strings::members_list(
            shell.members_server_name().unwrap_or_default(),
        ))
        .focus_group()
        .growth(GrowthSpec::default())
        .virtual_rows(
            blocks.len(),
            MEMBER_HEADER_PT + 8.0 * MEMBER_ROW_PT,
            move |shell: &Shell, index| {
                let block = shell.member_blocks().get(index).copied();
                Cow::Owned(block_key(block))
            },
            move |shell: &Shell, index| match shell.member_blocks().get(index).copied() {
                Some(block) => block_view(block, &build),
                None => el(),
            },
        )
        .virtual_rows_version(shell.members().version());
    col()
        .key(MEMBERS_SCROLL_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pt(look.space(SPACE_SM))
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(rows)
}

/// What every row reads.
#[derive(Clone)]
struct Draw {
    look: Look,
    surface: Color,
    /// What the rows are built for (`MembersPane::version`).
    version: u64,
}

fn block_key(block: Option<Block>) -> String {
    match block {
        Some(Block::Group { group, .. }) => format!("block-{}", group_key(group)),
        Some(Block::Everyone { .. }) => "block-everyone".to_owned(),
        Some(Block::Loading) | None => "block-loading".to_owned(),
    }
}

/// One block: a group's header and its rows, everyone's rows, or the placeholders.
fn block_view(block: Block, draw: &Draw) -> El {
    let look = &draw.look;
    match block {
        Block::Loading => col()
            .w_full()
            .a11y_hidden()
            .children((0..LOADING_ROWS).map(|_| placeholder(look))),
        Block::Everyone { count } => col().w_full().child(members(block, count, None, draw)),
        Block::Group {
            group,
            count,
            folded,
        } => col()
            .w_full()
            .role("group")
            .label(group_title(group, count))
            .child(header(group, count, folded, draw))
            .children((!folded).then(|| members(block, count, Some(group), draw))),
    }
}

/// "Online — 3"
fn group_title(group: MemberGroup, count: usize) -> String {
    match group {
        MemberGroup::Online => strings::members_online(count),
        MemberGroup::Offline => strings::members_offline(count),
    }
}

/// A group's header: caption-sized, upper case, `text.muted`, its chevron at the end; it holds
/// to the list's top while its rows scroll under it.
fn header(group: MemberGroup, count: usize, folded: bool, draw: &Draw) -> El {
    let look = &draw.look;
    let title = group_title(group, count);
    let chevron = if folded {
        &CHEVRON_RIGHT
    } else {
        &CHEVRON_DOWN
    };
    let hint = if folded {
        strings::members_expand(&title)
    } else {
        strings::members_collapse(&title)
    };
    row()
        .key(group_key(group))
        .w_full()
        .h(MEMBER_HEADER_PT)
        .px(look.space(SPACE_SM))
        .center_y()
        .justify_between()
        .radius(look.radius(RADIUS_CONTROL))
        .fill(draw.surface)
        .hover(look.palette.surface_hover)
        .sticky_top(0.0)
        .role("button")
        .label(title.as_str())
        .help(hint)
        .expanded(!folded)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press_tx(move |shell: &mut Shell, tx| shell.member_group_pressed(group, tx))
        .child(
            text(title.to_uppercase())
                .font(look.font(TYPE_CAPTION_MEDIUM))
                .color(look.palette.text_muted)
                .max_lines(1)
                .a11y_hidden(),
        )
        .child(icon(chevron, CHEVRON_PT).color(look.palette.text_muted))
}

/// A block's `count` rows, themselves virtual.
fn members(block: Block, count: usize, group: Option<MemberGroup>, draw: &Draw) -> El {
    let row_draw = draw.clone();
    let rows_key = group.map_or("members-everyone", group_key);
    col()
        .key(format!("{rows_key}-rows"))
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            MEMBER_ROW_PT,
            move |shell: &Shell, index| {
                let key = shell
                    .member_rows(block)
                    .and_then(|rows| rows.get(index))
                    .map_or_else(
                        || format!("{rows_key}-gone-{index}"),
                        |member| member_row_key(member.member.id),
                    );
                Cow::Owned(key)
            },
            move |shell: &Shell, index| {
                let member = shell.member_rows(block).and_then(|rows| rows.get(index));
                match member {
                    Some(member) => {
                        let photo = shell.members_account().and_then(|account| {
                            shell
                                .avatar_photos()
                                .user(account, member.member.id)
                                .cloned()
                        });
                        member_row(member, photo.as_ref(), &row_draw)
                    }
                    None => el(),
                }
            },
        )
        // Rows are built again only when what they draw changes, never on unrelated commits.
        .virtual_rows_version(draw.version)
        .on_visible_rows(move |shell: &mut Shell, range| shell.member_rows_shown(block, range))
}

/// One person: avatar 32 with presence, the name in its role colour (muted while offline), and
/// the status line under it when there is one.
fn member_row(member: &ListedMember, photo: Option<&AvatarPhoto>, draw: &Draw) -> El {
    let look = &draw.look;
    let person = &member.member;
    let name = display_name(person.nickname.as_deref(), person.username.as_deref())
        .unwrap_or(strings::someone())
        .to_owned();
    let offline = member.presence == Some(PresenceMark::Offline);
    let ink = if offline {
        look.palette.text_muted
    } else {
        person
            .name_colour()
            .map_or(look.palette.text_primary, |colour| {
                role_ink(colour, &look.palette)
            })
    };
    let spoken = match member.presence {
        Some(mark) => strings::person_with_presence(&name, mark),
        None => name.clone(),
    };
    let avatar = crate::person_avatar::person_avatar(
        &name,
        photo,
        AVATAR_ROW,
        member.presence,
        draw.surface,
        look,
    );
    let avatar = if offline { avatar.opacity(0.5) } else { avatar };
    let user = person.id;
    let mut line = row()
        .key(member_row_key(user))
        .w_full()
        .h(MEMBER_ROW_PT)
        .px(look.space(SPACE_SM))
        .gap(look.space(SPACE_MD))
        .center_y()
        .radius(look.radius(RADIUS_CONTROL))
        .hover(look.palette.surface_hover)
        .role("option")
        .label(spoken)
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press_tx(move |shell: &mut Shell, tx| shell.member_pressed(user, tx))
        .child(avatar);
    if let Some(status) = &member.status_message {
        line = line.description(status.as_str());
    }
    line.child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .a11y_hidden()
            .child(
                text(name)
                    .font(look.font(TYPE_BODY))
                    .color(ink)
                    .max_lines(1),
            )
            .children(member.status_message.as_ref().map(|status| {
                text(status.as_str())
                    .font(look.font(TYPE_CAPTION))
                    .color(look.palette.text_muted)
                    .max_lines(1)
            })),
    )
}

/// A row standing in while the roster loads: a tile and a bar on `surface.hover`.
fn placeholder(look: &Look) -> El {
    row()
        .w_full()
        .h(MEMBER_ROW_PT)
        .px(look.space(SPACE_SM))
        .gap(look.space(SPACE_MD))
        .center_y()
        .child(
            el().size(AVATAR_ROW.side_pt, AVATAR_ROW.side_pt)
                .radius(look.radius(AVATAR_ROW.radius))
                .fill(look.palette.surface_hover),
        )
        .child(
            el().w(MEMBERS_WIDTH_PT * 0.35)
                .h(10.0)
                .radius(look.radius(crate::design::RADIUS_INDICATOR))
                .fill(look.palette.surface_hover),
        )
}
