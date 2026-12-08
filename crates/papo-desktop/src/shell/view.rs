//! Draws the shell: nothing while starting, why the app cannot work, the
//! server and account screens filling the window, or the app with its popup
//! and the "Connected to" pill. Pure: reads the shell and the system's light
//! or dark preference.

use rune::{Cx, El, HelpLook, Transition, col, el, icon, row, text};

use super::outgoing::resend_confirm;
use super::{Shell, Stage};
use crate::design::{
    COMPOSER_HEIGHT, FOCUS_RING_PT, HEADER_PILL_HEIGHT, HINT_DELAY_S, HINT_GAP_PT,
    HINT_MAX_WIDTH_PT, HINT_PAD_PT, HINT_RADIUS, Look, PANE_EDGE_PT, PILL_ICON_PT, PILL_OUTLINE_PT,
    RADIUS_PILL, SPACE_LG, SPACE_SM, SPACE_XL, Surfaces, TYPE_BODY, TYPE_HINT,
};
use crate::first_run::Step;
use crate::sdk_bridge::OpenFailure;
use crate::sign_in::{self, Host};
use crate::strings;
use crate::{composer, direct_pane, links, menu, notice, remove_server, timeline};

/// The window's root element, whose size the grain is tiled to.
pub(super) const ROOT_KEY: &str = "shell-root";

/// Draws the shell. Pure: it reads state and the system's light or dark
/// preference, and changes nothing but the system's reduced-motion
/// preference the shell remembers (`Shell::system_reduced_motion`).
pub(crate) fn view(shell: &Shell, cx: &mut Cx<Shell>) -> El {
    shell.system_reduced_motion.set(cx.system_reduced_motion());
    let look = shell.look(cx.system_dark());
    let grain = shell.grain.as_ref().and_then(|tiles| {
        crate::grain::overlay(
            tiles,
            shell.shown_appearance().grain,
            look.theme().is_dark(),
            cx.layout_size(ROOT_KEY),
            cx.env().scale,
        )
    });
    // The grain lies over everything (`docs/design.md` §4), taking no
    // input.
    col()
        .key(ROOT_KEY)
        .w_full()
        .h_full()
        // Whether the sidebar and the members pane dock, and how much of the first run's
        // showroom shows, follow the window's width (§3, §7).
        .on_layout_tx(|shell: &mut Shell, rect, tx| {
            let sidebar = shell.sidebar_measured(rect[2], tx);
            let members = shell.window_measured(rect[2]);
            let showroom = shell.first_run_measured(rect[2]);
            if !sidebar && !members && !showroom {
                tx.live_only();
            }
        })
        // Any press ends a control's tooltip, as Rune's own.
        .on_any_press(|shell: &mut Shell, _button, _press, tx| {
            crate::tooltip::TooltipHost::tooltip_dismissed(shell, tx);
        })
        .child(body(shell, &look, cx))
        .children(shell.tooltip_view(&look, cx))
        .children(grain)
}

/// The shell itself: nothing while starting, why the app cannot work, the
/// first-run screens, or the app with its overlays.
fn body(shell: &Shell, look: &Look, cx: &mut Cx<Shell>) -> El {
    let look = *look;
    cx.help_look(hint_look(&look, look.theme().is_dark()));
    let surface = col().w_full().h_full().fill(look.palette.surface_content);
    match &shell.stage {
        Stage::Starting => surface,
        Stage::Unavailable(failure) => {
            let words = match failure {
                OpenFailure::ProfileInUse => strings::startup_profile_in_use(),
                OpenFailure::Failed => strings::startup_open_failed(),
            };
            surface.center().child(
                text(words)
                    .key("unavailable")
                    .font(look.font(TYPE_BODY))
                    .color(look.palette.text_primary)
                    .role("alert"),
            )
        }
        Stage::Running {
            flow, connected, ..
        } => match flow {
            // The first run's Appearance step (§7), its rows' menus over it.
            _ if matches!(shell.first_run_step(), Step::Appearance { .. }) => {
                super::first_run_view::view(shell, &look, cx).children(open_menu(shell, &look, cx))
            }
            Some(flow) if flow.host() == Host::Window => {
                let screen = surface
                    .center()
                    .padding(look.space(SPACE_LG))
                    .child(sign_in::screen(flow, &shell.fields, &look));
                // On first run the server step can go back to Appearance.
                if matches!(shell.first_run_step(), Step::Server { .. }) {
                    screen.child(crate::first_run::view::back_to_appearance(&look))
                } else {
                    screen
                }
            }
            _ => {
                let mut app = app(shell, &look, cx);
                if let Some(server) = connected {
                    app = app.child(connected_pill(server, &look));
                }
                // The floating video, over the conversation and under every overlay (the
                // pickers, Settings, the viewers, the call card) (§17.4).
                app = app.children(shell.floating_video_view(cx, &look));
                // The sidebar open over the dimmed conversation (§3), under every popup: what
                // grows from it opens over it.
                app = app.children(super::sidebar_view::open(shell, &look));
                if let Some(((key, _), picker)) =
                    shell.composer.shown().zip(shell.composer.picker())
                {
                    let rows = shell.suggestion_rows(key.account);
                    app = app.child(composer::picker::view(
                        picker,
                        composer::COMPOSER_PILL_KEY,
                        &rows,
                        (key.account, &shell.avatar_photos()),
                        &look,
                        cx,
                    ));
                }
                if let Some(picker) = &shell.picker {
                    app = app.child(super::picker::view(shell, picker, &look, cx));
                }
                // Under the menu: a choice's menu opens over the panel.
                app = app.child(settings_panel(
                    shell,
                    &look,
                    cx.system_dark(),
                    cx.system_reduced_motion(),
                ));
                // Above settings so call notices stay visible while settings are open.
                if let Some(notice) = &shell.notice {
                    app = app.child(notice::view(notice, shell.notice_at(notice), &look));
                }
                // The provider viewer takes its player over the window; its menu opens above.
                if let Some(viewer) = super::player_viewer::view(shell, cx) {
                    app = app.child(viewer);
                }
                // The call card, under any menu: a person's menu opens over it.
                app = app.children(shell.call_card_view(cx, &look));
                // The call viewer, under the menu: its layout's dropdown opens over it.
                app = app.children(shell.call_viewer_view(cx));
                // An editor's own dropdowns open over its dialog (`with_dialogs`).
                app = app.children(open_menu(shell, &look, cx));
                if let Some(viewer) = super::viewer_view::view(shell, cx) {
                    app = app.child(viewer);
                }
                with_dialogs(app, shell, flow.as_deref(), &look, cx)
            }
        },
    }
}

/// The open menu (a choice's, a list, a card, a person's) and its point, unless an editor
/// draws its own.
fn open_menu(shell: &Shell, look: &Look, cx: &mut Cx<Shell>) -> Vec<El> {
    let Some(menu) = shell
        .nav
        .menu
        .as_ref()
        .filter(|_| !shell.editor_menu_open())
    else {
        return Vec::new();
    };
    let mut shown: Vec<El> = menu::pointer_point(menu).into_iter().collect();
    let body = if menu.description.is_some() {
        super::description::body(shell, look)
    } else if menu.call_person.is_some() {
        shell.call_person_body(look)
    } else if menu.call_people.is_some() {
        shell.call_people_body(look)
    } else if menu.people {
        direct_pane::new_message::body(shell, look)
    } else if menu.card.is_some() {
        super::profile_card::body(shell, look)
    } else {
        super::reactions_list::body(shell, look)
    };
    // A list or card whose conversation went away draws nothing; the next poll closes it.
    let bodiless = menu.reactions.is_none()
        && menu.card.is_none()
        && !menu.people
        && menu.description.is_none()
        && menu.call_person.is_none()
        && menu.call_people.is_none();
    if body.is_some() || bodiless {
        let images = shell.emoji_looks();
        shown.push(menu::view(menu, body, &images, look, cx));
    }
    shown
}

/// `app` with what may stand over it: the confirmations, the jump field,
/// the shortcuts sheet, the sign-in popup, "Quit while uploading?" and the
/// drop card.
fn with_dialogs(
    mut app: El,
    shell: &Shell,
    flow: Option<&sign_in::SignIn>,
    look: &Look,
    cx: &Cx<Shell>,
) -> El {
    let reduced_motion = cx.system_reduced_motion();
    let look = *look;
    let removing = shell
        .nav
        .removing
        .and_then(|id| shell.nav.servers().get(id));
    if let Some(server) = removing {
        app = app.child(remove_server::confirm(&server.name, &look));
    }
    app = app.child(super::jump_view::view(shell, &look));
    if shell.shortcuts_open {
        app = app.child(crate::shortcuts_sheet::view(&look));
    }
    if let Some(prompt) = &shell.content.link {
        app = app.child(links::confirm(prompt, &look));
    }
    if let Some(resend) = resend_confirm(shell, &look) {
        app = app.child(resend);
    }
    let style = timeline_style(shell, &look, [0.0, 0.0], reduced_motion);
    if let Some(delete) = super::deleting::delete_confirm(shell, &style) {
        app = app.child(delete);
    }
    if let Some(flow) = flow {
        app = app.child(sign_in::popup(flow, &shell.fields, &look));
    }
    if let Some(open) = &shell.editor {
        let shown = crate::image_editor::view::Shown {
            editor: &open.editor,
            picture: open.picture.as_ref(),
            kind: open.kind.clone(),
            name: &open.name,
            held: shell.editor_held(),
            size_bytes: open.size_bytes,
            waveform: open.media.waveform.as_ref(),
            preview: open.media.preview.as_ref(),
            thumbnails: &open.media.thumbnails,
        };
        app = app.child(crate::image_editor::view::dialog(&shown, &look));
        // Its Size and Fit dropdowns, over it.
        if let Some(menu) = shell.nav.menu.as_ref().filter(|_| shell.editor_menu_open()) {
            let images = shell.emoji_looks();
            app = app.child(menu::view(menu, None, &images, &look, cx));
        }
    }
    if shell.leaving_call.is_some() {
        let (channel, server) = shell.call_place_names();
        app = app.child(crate::quit_ask::call_view(channel, server, &look));
    } else if shell.leaving.is_some() {
        app = app.child(crate::quit_ask::view(&look));
    }
    if let Some(target) = shell.drop_target() {
        app = app
            .child(crate::drop_card::dim())
            .child(crate::drop_card::card(
                &target,
                shell.conversation_rect,
                &look,
            ));
    }
    app
}

/// The pill of Rune's tooltips (`docs/design.md` §9, Links): a link's full
/// address, and when a message was edited, both in the address's mono. A
/// control's own tooltip is `tooltip`'s.
fn hint_look(look: &Look, dark: bool) -> HelpLook {
    let (vertical, horizontal) = HINT_PAD_PT;
    HelpLook::system(dark)
        .fill(look.palette.surface_pill)
        .ink(look.palette.text_secondary)
        .ring(PILL_OUTLINE_PT, look.palette.line_pill)
        .radius(look.radius(HINT_RADIUS))
        .padding(horizontal, vertical)
        .font(look.font(TYPE_HINT))
        .max_width(Some(HINT_MAX_WIDTH_PT))
        .gap(HINT_GAP_PT)
        .delay(HINT_DELAY_S)
}

/// The settings panel's holder, with the panel in it while it is open.
fn settings_panel(shell: &Shell, look: &Look, system_dark: bool, reduced_motion: bool) -> El {
    let Some(panel) = shell.settings.as_ref() else {
        // Closed: the panel fades out in the place it was drawn in.
        return crate::settings::holder(None, shell.settings_held_for_server.get(), look);
    };
    let server = shell.server_facts();
    let server_pictures = shell.server_settings_pictures();
    let diagnostics = shell.diagnostics_facts();
    let account = shell.account_facts();
    let preview = shell.page_preview(panel.page(), look, reduced_motion);
    let view = crate::settings::view::PanelView {
        panel,
        saved: shell.appearance.appearance(),
        conversations: shell.conversations.settings(),
        general: shell.general.settings(),
        trusted: shell.content.trusted.hosts(),
        players: shell.players.settings.settings(),
        sites_with_data: &shell.players.sites_with_data,
        diagnostics: &diagnostics,
        account: account.as_ref(),
        system_dark,
        system_font_known: shell.system_font.is_some(),
        reduced_motion,
        grain: shell
            .grain
            .as_ref()
            .map(|tiles| tiles.pixels(look.theme().is_dark())),
        pictures: server_pictures.as_ref().or_else(|| {
            shell
                .subject_account()
                .and_then(|account| shell.pictures.get(account, account.user()))
        }),
        system: crate::settings::rows::SystemFacts {
            tray_shown: shell.tray_shown(),
            start_at_login: shell.start_at_login(),
            at_login_note: shell.start_at_login_note(),
        },
        voice: shell.voice_facts(),
        server: server.as_ref(),
    };
    let server_settings = view.server.is_some();
    shell.settings_held_for_server.set(server_settings);
    crate::settings::holder(
        Some(crate::settings::view(&view, preview, look)),
        server_settings,
        look,
    )
}

fn timeline_style(
    shell: &Shell,
    look: &Look,
    insets_pt: [f32; 2],
    reduced_motion: bool,
) -> timeline::Style {
    let selected = shell
        .composer
        .shown()
        .and_then(|(_, draft)| draft.mode.target());
    timeline::Style {
        layout: shell.message_layout(),
        look: *look,
        time: shell.local_time.clone(),
        today: shell.today,
        hourglass: shell.conversations.settings().unread_hourglass,
        selected,
        reacting: shell.reacting(),
        insets_pt,
        unsent: shell.unsent.clone(),
        media: shell.media_style(look, reduced_motion),
        // While the viewer is open, the pill shows over it instead.
        saved_pill: shell
            .saves
            .pill()
            .filter(|_| shell.viewer.is_none())
            .map(|pill| pill.name.clone()),
        emoji: shell.emoji_looks(),
        pointed: shell.pointed_messages(),
        avatars: shell.avatar_photos(),
    }
}

/// The header row's and the composer area's keys: they float over the
/// rows, which keep their heights as room at their ends.
const HEADER_KEY: &str = "conversation-header";
const FOOT_KEY: &str = "conversation-foot";

/// How far the header pills and the composer area reach over the
/// conversation, from the last frame's layout; before the first, their
/// heights at rest.
fn floating_insets(cx: &Cx<Shell>, look: &Look) -> [f32; 2] {
    let header = cx.layout_size(HEADER_KEY).map_or_else(
        || look.space(SPACE_LG) + look.space(HEADER_PILL_HEIGHT),
        |[_, height]| height,
    );
    let foot = cx.layout_size(FOOT_KEY).map_or_else(
        || look.space(SPACE_LG) * 2.0 + look.space(COMPOSER_HEIGHT),
        |[_, height]| height,
    );
    [header, foot]
}

/// The docked sidebar (the rail and the channel pane, `sidebar_view`) and the
/// conversation with the composer pill at its foot.
fn app(shell: &Shell, look: &Look, cx: &Cx<Shell>) -> El {
    let title = shell.title();
    let placeholder = title.placeholder();
    let shown = shell.composer.shown();
    let open = shown.and_then(|(key, _)| shell.tabs.shown().filter(|open| open.key == key));
    let original = shown.and_then(|(_, draft)| {
        let reply = draft.mode.reply()?;
        timeline::replies::reply_text(open, reply.id, reply.original.as_ref())
    });
    let context = shell.pill_context(&placeholder, original.as_ref(), cx);
    let state = shell.picked_dm_access().zip(shell.nav.picked_dm());
    let composer = match (state, &title) {
        (Some((access, picked)), super::title::Title::Direct { name, .. }) => {
            super::direct::state_pill(access, name, picked, look)
        }
        _ => composer::pill(&shell.composer, &context, look),
    };
    let style = timeline_style(
        shell,
        look,
        floating_insets(cx, look),
        cx.system_reduced_motion(),
    );
    let header = super::header::header(shell, &title, look, cx);
    let panel = header_panel(shell, &title, &style, cx);
    // The rows fill the conversation and scroll under the header pills and
    // the composer, which float over them (`docs/design.md` §5, Glass).
    let foot = col()
        .key(FOOT_KEY)
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .transition(Transition::identity())
        // A taller composer, a reply bar or the typing line covers more rows.
        .on_layout_tx(|shell: &mut Shell, rect, tx| {
            shell.floating_moved(super::reading::Floating::Foot, rect[3]);
            shell.scale = tx.scale();
            tx.live_only();
        })
        .padding(look.space(SPACE_LG))
        .child(composer)
        // The typing line shares the notice's strip, so it steps aside
        // while a notice shows (`docs/design.md` §14.1).
        .children(
            shell
                .notice
                .is_none()
                .then(|| typing_line(shell, look))
                .flatten(),
        );
    let header = header.map(|header| {
        header
            .pin(Some(0.0), Some(0.0), Some(0.0), None)
            .on_layout_tx(|shell: &mut Shell, rect, tx| {
                shell.floating_moved(super::reading::Floating::Header, rect[3]);
                tx.live_only();
            })
    });
    let conversation = col()
        .key("conversation")
        // Where the drop card centres while files are dragged in.
        .on_drawn_layout_tx(|shell: &mut Shell, rect, tx| {
            shell.conversation_rect = rect;
            tx.live_only();
        })
        // A landmark, so F6 reaches it (`docs/design.md` §12).
        .role("main")
        .label(title.name())
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(look.palette.surface_content);
    // Hide chat (§17.2): the call's video stage takes the conversation, the composer goes too.
    let conversation = if shell.call_chat_hidden_here() {
        // The header's search and pins still open their panels.
        conversation.children(header).children(panel)
    } else {
        conversation
            .child(timeline::view(shell, style))
            .children(header)
            .child(foot)
            .children(panel)
    };
    let edge = || el().w(PANE_EDGE_PT).h_full().fill(look.palette.line_subtle);
    // The conversation keeps its place in the row whether the sidebar docks or not, so its
    // rows, scroll and field are the same elements either way.
    row()
        .w_full()
        .h_full()
        .fill(look.palette.surface_content)
        // A press anywhere no control takes: work outside a header panel.
        .on_background_press(|shell: &mut Shell| {
            shell.worked_outside();
        })
        // Files dropped anywhere go to the shown conversation (§14.1).
        .on_drop_files(|shell: &mut Shell, files: &[std::path::PathBuf], _tx| {
            shell.files_dropped(files);
        })
        .accepts_drag(|shell: &Shell, _files| shell.takes_drags())
        .on_drop_hover(|shell: &mut Shell, over, _tx| shell.drop_hovered(over))
        .children(super::sidebar_view::docked(shell, look))
        .child(conversation)
        .children(
            end_pane(shell, look)
                .into_iter()
                .flat_map(|pane| [edge(), pane]),
        )
}

/// The pane after the conversation, past the same hairline as the channel pane: a DM's
/// profile pane, or a channel's members pane.
fn end_pane(shell: &Shell, look: &Look) -> Option<El> {
    super::profile_pane::pane(shell, look)
        .or_else(|| crate::members_pane::view::docked(shell, look))
}

/// What grows from the actions pill over the conversation: the pins panel, the search, or
/// the members sheet on a narrower window.
fn header_panel(
    shell: &Shell,
    title: &super::title::Title<'_>,
    style: &timeline::Style,
    cx: &Cx<Shell>,
) -> Option<El> {
    super::pins_panel::panel(shell, style, cx)
        .or_else(|| super::search_panel::panel(shell, title, style, cx))
        .or_else(|| {
            let height_pt = cx.layout_size("conversation").map_or(0.0, |size| size[1]);
            crate::members_pane::view::sheet(shell, height_pt, &style.look)
        })
}

/// "Connected to {server}", floating at the top until dismissed.
fn connected_pill(server: &str, look: &Look) -> El {
    let dismiss = row()
        .key("connected-dismiss")
        .size(
            look.space(HEADER_PILL_HEIGHT) - 2.0 * look.space(SPACE_SM),
            look.space(HEADER_PILL_HEIGHT) - 2.0 * look.space(SPACE_SM),
        )
        .center()
        // Concentric with the pill, whose edge is one `space.sm` out.
        .radius(Look::nested_radius(
            look.radius(RADIUS_PILL),
            look.space(SPACE_SM),
        ))
        .role("button")
        .label(strings::dismiss())
        .focusable(true)
        .focus_ring(FOCUS_RING_PT.0, FOCUS_RING_PT.1, look.palette.focus_ring)
        .on_press(Shell::dismiss_connected)
        .child(icon(&crate::icons::X, PILL_ICON_PT).color(look.palette.text_secondary));
    let pill = row()
        .key("connected")
        .h(look.space(HEADER_PILL_HEIGHT))
        .pl(look.space(SPACE_XL))
        .pr(look.space(SPACE_SM))
        .gap(look.space(SPACE_SM))
        .center_y()
        .radius(look.radius(RADIUS_PILL))
        .pill_surface(look)
        .role("status")
        .live_region(rune::LiveRegion::Polite)
        .child(
            text(strings::connected_to(server))
                .font(look.font(TYPE_BODY))
                .color(look.palette.text_primary),
        )
        .child(dismiss);
    row()
        .pin(Some(0.0), Some(look.space(SPACE_XL)), Some(0.0), None)
        .justify_center()
        .transition(Transition::identity())
        .child(pill)
}

/// Who else is typing in the shown conversation, over its composer.
fn typing_line(shell: &Shell, look: &Look) -> Option<El> {
    let open = shell.tabs.shown()?;
    let people = shell.people(open.key.account)?;
    crate::typing_line::view(
        people.typing_in(open.key.channel),
        open.resources.as_deref(),
        look,
    )
}
