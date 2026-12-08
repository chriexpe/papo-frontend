//! The settings panel's look (`docs/design.md` §8, The panel): grown from
//! the account pill, its bottom edge one gap above the pill and its other
//! edges one margin (the pill's own inset) from the window, its width
//! capped and centred on a wide window; the nav with the search field and
//! the pages; a page's head (← on a sub-page, the title, its scope, ✕); and
//! its body, or the search's results grouped by page.
//!
//! Owns the panel's layout. The rows are `rows`' and `controls`'.

use std::collections::BTreeSet;

use rune::{El, ScrollSpec, Transition, col, el, icon, row, text};

use super::controls::Ctx;
use super::rows::account::AccountFacts;
use super::rows::{self, Context, DiagnosticsFacts, page_title};
use super::search::results;
use super::tile;
use super::{PageId, SETTINGS_KEY, SettingsPanel};
use crate::appearance::Appearance;
use crate::conversation_settings::ConversationSettings;
use crate::design::settings::{
    BODY_PADDING_PT, GROUP_GAP, HEAD_BUTTON_PT, HEAD_MIN_HEIGHT_PT, HEAD_PADDING_PT,
    PANEL_MAX_WIDTH_PT, PANEL_RADIUS,
};
use crate::design::{
    FOCUS_RING_PT, Look, PANE_PILL_HEIGHT, RAIL_WIDTH_PT, ROW_ICON_PT, SPACE_MD, SPACE_SM,
    Surfaces, TYPE_CAPTION, TYPE_SMALL, TYPE_TITLE,
};
use crate::general_settings::GeneralSettings;
use crate::icons::{ARROW_LEFT, X};
use crate::shell::Shell;
use crate::strings;

/// What the panel is drawn from.
pub(crate) struct PanelView<'a> {
    pub(crate) panel: &'a SettingsPanel,
    /// The saved settings (the draft is the panel's own).
    pub(crate) saved: &'a Appearance,
    pub(crate) conversations: &'a ConversationSettings,
    pub(crate) general: &'a GeneralSettings,
    pub(crate) trusted: &'a BTreeSet<String>,
    /// Embedded players' switch and allowed sites.
    pub(crate) players: &'a crate::embedded_players::PlayerSettings,
    /// The player sites with data stored.
    pub(crate) sites_with_data: &'a BTreeSet<papo_sdk_ui::PlayerProvider>,
    pub(crate) diagnostics: &'a DiagnosticsFacts,
    /// The panel's account; none when no account is signed in.
    pub(crate) account: Option<&'a AccountFacts>,
    pub(crate) system_dark: bool,
    pub(crate) system_font_known: bool,
    pub(crate) reduced_motion: bool,
    /// The grain's tile for the theme drawn, for Grain's slider.
    pub(crate) grain: Option<&'a rune::Pixels>,
    /// The panel's account's own photo and banner, once fetched.
    pub(crate) pictures: Option<&'a crate::shell::Pictures>,
    /// General › System's facts from outside the settings files.
    pub(crate) system: rows::SystemFacts,
    /// Voice and video's settings and facts.
    pub(crate) voice: rows::VoiceFacts<'a>,
    /// Server settings' server, while the panel shows server settings.
    pub(crate) server: Option<&'a rows::server::ServerFacts>,
}

/// The key of the room under a page's head: its pinned preview and its scrolling rows.
pub(crate) const PAGE_ROOM_KEY: &str = "settings-page-room";

/// What a page opens with over its rows (§8: an optional preview).
pub(crate) struct PagePreview {
    pub(crate) el: El,
    /// Kept above the rows while they scroll (a sub-page whose control changes it), rather than
    /// leading the page and scrolling with it.
    pub(crate) pinned: bool,
}

/// The panel over the app, with `preview` over the shown page's rows; the search's results
/// show none. Escape closes a menu or an edit first (its own), then the search, then the panel
/// (`Shell::settings_key`).
/// The element key of the panel's [`holder`].
const HOLDER_KEY: &str = "settings-holder";

/// The panel: its nav and its page on a glass or solid surface, a modal while it is open.
/// It sits in [`holder`], and comes and goes on its own, fading with its own lens.
pub(crate) fn view(panel: &PanelView<'_>, preview: Option<PagePreview>, look: &Look) -> El {
    let context = context_of(panel);
    let label = if panel.server.is_some() {
        strings::server_settings_title()
    } else {
        strings::settings_title()
    };
    let body = main(
        panel.panel,
        &context,
        panel.grain,
        preview,
        Host::Panel,
        look,
    );
    row()
        .key(SETTINGS_KEY)
        .w_full()
        .max_w(PANEL_MAX_WIDTH_PT)
        .h_full()
        .radius(look.radius(PANEL_RADIUS))
        .panel_surface(look)
        .role("dialog")
        .label(label)
        .modal_tx(true, Shell::dismiss_settings)
        .on_key(|shell: &mut Shell, key: &rune::KeyEvent, tx| shell.settings_key(key, tx))
        .child(super::nav::view(panel.panel, &context, look))
        .child(body)
}

/// Where the panel opens, with `panel` in it while it is open: one margin from the window on
/// three sides, the pill's own inset; the edge facing its pill one gap from it, above the
/// account pill, or under the server pill for server settings (`server`). It spans the margins
/// and centres the panel in them, so a wide window caps it and a narrow one keeps it at the
/// margin.
///
/// It stays, open or closed, and never fades: a fading ancestor would put the glass panel in
/// a layer of its own, away from the window behind it. So the panel is what leaves, and its
/// exit fade plays (a removed holder would hold it still, then drop it). Empty, it draws
/// nothing, takes no pointer and is not read.
pub(crate) fn holder(panel: Option<El>, server: bool, look: &Look) -> El {
    let margin = RAIL_WIDTH_PT + look.space(SPACE_MD);
    let pill_side = look.space(SPACE_MD) * 2.0 + look.space(PANE_PILL_HEIGHT);
    let (top, bottom) = if server {
        (pill_side, margin)
    } else {
        (margin, pill_side)
    };
    let holder = row()
        .key(HOLDER_KEY)
        .pin(Some(margin), Some(top), Some(margin), Some(bottom))
        .justify_center()
        // It never fades, even when the stage it is on goes.
        .transition(Transition::identity());
    match panel {
        Some(panel) => holder.child(panel),
        None => holder.a11y_hidden(),
    }
}

/// The first-run Appearance step's column (`docs/design.md` §7): the panel's Appearance page,
/// Language first, and its sub-pages, with the same rows and saving as Settings; no nav, no
/// search and no ✕ (Continue is the step's own way on).
pub(crate) fn first_run_column(panel: &PanelView<'_>, look: &Look) -> El {
    let context = context_of(panel);
    main(
        panel.panel,
        &context,
        panel.grain,
        None,
        Host::FirstRun,
        look,
    )
}

/// What the rows read, from what the panel is drawn from: the draft while a drag runs.
fn context_of<'a>(panel: &'a PanelView<'a>) -> Context<'a> {
    Context {
        appearance: panel.panel.draft().unwrap_or(panel.saved),
        conversations: panel.conversations,
        general: panel.general,
        trusted: panel.trusted,
        players: panel.players,
        sites_with_data: panel.sites_with_data,
        diagnostics: panel.diagnostics,
        account: panel.account,
        system_dark: panel.system_dark,
        system_font_known: panel.system_font_known,
        reduced_motion: panel.reduced_motion,
        pictures: panel.pictures,
        system: panel.system,
        voice: panel.voice.clone(),
        server: panel.server,
    }
}

/// Where a page is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Host {
    /// The panel over the app, with its search and ✕.
    Panel,
    /// The first-run step's column.
    FirstRun,
}

/// The page or the search results, under their head.
fn main(
    panel: &SettingsPanel,
    context: &Context<'_>,
    grain: Option<&rune::Pixels>,
    preview: Option<PagePreview>,
    host: Host,
    look: &Look,
) -> El {
    let cx = Ctx {
        look,
        appearance: context.appearance,
        failed: panel.failed_row(),
        colour: panel.colour,
        grain,
        domain: &panel.domain,
        domain_refused: panel.domain_refused,
        editing: panel.editing.as_ref().map(|(row, edit)| (*row, edit)),
        waiting: panel.waiting,
        password: &panel.password,
        pictures: context.pictures,
        at_login_note: context.system.at_login_note,
        server: context.server.is_some(),
        list_search: &panel.list_search,
        emoji_draft: &panel.emoji_draft,
    };
    // The first run has no search.
    let query = match host {
        Host::Panel => panel.query(),
        Host::FirstRun => "",
    };
    // A pinned preview stays over the rows; another leads them. The search shows none.
    let (pinned, leading) = match preview.filter(|_| query.is_empty()) {
        Some(PagePreview { el, pinned: true }) => (Some(el), None),
        Some(PagePreview { el, pinned: false }) => (None, Some(el)),
        None => (None, None),
    };
    let (title, scope, back, blocks) = if query.is_empty() {
        let page = panel.page();
        let groups = match host {
            Host::Panel => rows::page(page, context),
            Host::FirstRun => rows::first_run_page(page, context),
        };
        let blocks: Vec<El> = leading
            .into_iter()
            .chain(groups.into_iter().map(|group| tile::group(group, &cx)))
            .collect();
        let scope = match (context.account, context.server) {
            (_, Some(server)) => server.name.clone(),
            (Some(account), None) if page.of_account() => {
                strings::settings_scope_account(&account.server)
            }
            _ => strings::settings_scope_device().to_owned(),
        };
        let title = page_name(page, context.server);
        (title, scope, page.parent(), blocks)
    } else {
        (
            strings::settings_search().to_owned(),
            format!("“{query}”"),
            None,
            search_blocks(query, context, &cx),
        )
    };
    col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(head(&title, &scope, back, host == Host::Panel, look))
        .child(room(pinned, blocks, host, look))
}

/// The room under a page's head: its pinned preview, if any, over its scrolling `blocks`. The
/// panel's reports its height whatever its preview, so a preview is kept above the rows only
/// while they keep room of their own (`Shell::page_preview`).
fn room(pinned: Option<El>, blocks: Vec<El>, host: Host, look: &Look) -> El {
    let (top, sides, bottom) = BODY_PADDING_PT;
    let room = col().w_full().grow(1.0).min_h(0.0);
    let room = match host {
        Host::Panel => room
            .key(PAGE_ROOM_KEY)
            .on_layout_tx(|shell: &mut Shell, rect, tx| {
                if !shell.settings_room_measured(rect[3]) {
                    tx.live_only();
                }
            }),
        Host::FirstRun => room,
    };
    room.children(pinned.map(|preview| {
        col()
            .key("settings-pinned-preview")
            .w_full()
            .pt(top)
            .px(sides)
            .child(preview)
    }))
    .child(
        col()
            .key("settings-body")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            // A leading preview plays only what of it this body shows.
            .on_layout_tx(|shell: &mut Shell, rect, tx| {
                if !shell.sample_clip_moved(rect[1], rect[3]) {
                    tx.live_only();
                }
            })
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(
                col()
                    .w_full()
                    .pt(top)
                    .px(sides)
                    .pb(bottom)
                    .gap(look.space(GROUP_GAP))
                    .children(blocks),
            ),
    )
}

/// The search's results: each matching row as it works on its page, under
/// "Page › Row"; "No settings found" when nothing matches.
fn search_blocks(query: &str, context: &Context<'_>, cx: &Ctx<'_>) -> Vec<El> {
    let look = cx.look;
    let found = results(query, context);
    if found.is_empty() {
        return vec![
            text(strings::settings_no_results())
                .font(look.font(TYPE_SMALL))
                .color(look.palette.text_muted)
                .role("status"),
        ];
    }
    found
        .into_iter()
        .flat_map(|(page, rows)| {
            rows.into_iter().map(move |row| {
                let path =
                    strings::settings_result_path(&page_name(page, context.server), &row.title);
                col()
                    .w_full()
                    .gap(look.space(SPACE_SM))
                    .child(
                        el().px(look.space(SPACE_SM)).child(
                            text(path)
                                .font(look.font(TYPE_CAPTION))
                                .color(look.palette.text_secondary),
                        ),
                    )
                    .child(tile::tile(row, true, true, cx))
            })
        })
        .collect()
}

/// What a page is called: a channel's, role's or webhook's page by its name, others by their
/// title.
fn page_name(page: PageId, server: Option<&rows::server::ServerFacts>) -> String {
    let named = server.and_then(|server| match page {
        PageId::ServerChannel(id) => server.channel(id).map(|channel| channel.name.clone()),
        PageId::ServerRole(id) => server.role(id).map(|role| role.name.clone()),
        PageId::ServerWebhook(id) => server
            .webhook(id)
            .map(|webhook| webhook.shown_name().to_owned()),
        _ => None,
    });
    named.unwrap_or_else(|| page_title(page).to_owned())
}

/// A page's head: ← on a sub-page, its title and scope, and ✕ when `close` (the panel's).
fn head(title: &str, scope: &str, back: Option<PageId>, close: bool, look: &Look) -> El {
    let [top, right, bottom, left] = HEAD_PADDING_PT;
    let button = |key: &'static str, shape: &'static rune::Icon, label: &'static str| {
        el().key(key)
            .size(HEAD_BUTTON_PT, HEAD_BUTTON_PT)
            .radius(HEAD_BUTTON_PT / 2.0)
            .center()
            .fill(look.palette.surface_tile)
            .role("button")
            .label(label)
            .focusable(true)
            .focus_highlight(look.palette.surface_hover)
            .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
            .child(icon(shape, ROW_ICON_PT).color(look.palette.text_secondary))
    };
    let mut line = row()
        .w_full()
        .min_h(HEAD_MIN_HEIGHT_PT)
        .pt(top)
        .pr(right)
        .pb(bottom)
        .pl(if back.is_some() {
            left - SPACE_MD.0
        } else {
            left
        })
        .gap(look.space(SPACE_MD))
        .center_y();
    if let Some(parent) = back {
        line = line.child(
            button("settings-back", &ARROW_LEFT, strings::settings_back())
                .on_press_tx(move |shell: &mut Shell, tx| shell.settings_page(parent, tx)),
        );
    }
    line.child(
        text(title.to_owned())
            .font(look.font(TYPE_TITLE))
            .color(look.palette.text_primary)
            .role("heading")
            .level(2),
    )
    .child(
        text(scope.to_owned())
            .font(look.font(TYPE_SMALL))
            .color(look.palette.text_muted)
            .grow(1.0)
            .min_w(0.0)
            .max_lines(1),
    )
    .children(close.then(|| {
        button("settings-close", &X, strings::settings_close()).on_press(|shell: &mut Shell| {
            if shell.settings_held() {
                return;
            }
            shell.close_settings();
        })
    }))
}
