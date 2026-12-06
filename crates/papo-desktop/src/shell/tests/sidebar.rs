//! The sidebar folding and opening over the conversation, headless (`docs/design.md` §3,
//! Narrow windows): the window's width and the person's Ctrl+\ fold it, its pill opens it,
//! and picking, Escape or the dimmed conversation close it.

use rune::{Key, KeyEvent, Mods, Runtime};

use super::call_pill::{in_call_elsewhere, place_pill};
use super::composer::{channel_id, field};
use super::direct::dm;
use super::navigation::{click, entry, focused, named};
use super::replying::{conversation, lia};
use super::{FRAME_S, Shell, press, tree};
use crate::call::Control;
use crate::call::control::Command;
use crate::call_card::CALL_CARD_KEY;
use crate::call_pill::CALL_PILL_KEY;
use crate::call_pill::account::ACCOUNT_CALL_KEY;
use crate::channel_pane::{SERVER_BODY_KEY, channel_key};
use crate::composer::COMPOSER_KEY;
use crate::rail::{DIRECT_KEY, tile_key};
use crate::server_list::ServerList;
use crate::shell::sidebar_view::{OPENER_KEY, SIDEBAR_KEY, SIDEBAR_OPEN_KEY};
use crate::sidebar::Shown;
use crate::voice_settings::CallControls;

const HEIGHT_PT: f32 = 700.0;

/// The window `width_pt` wide, laid out and done moving (the conversation slides into the
/// room the sidebar leaves).
fn resize(rt: &mut Runtime<Shell>, width_pt: f32) {
    rt.set_viewport((width_pt, HEIGHT_PT), 1.0);
    for _ in 0..60 {
        rt.frame(FRAME_S);
    }
}

fn shows(rt: &Runtime<Shell>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

fn rect(rt: &Runtime<Shell>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .unwrap_or_else(|| panic!("no {key}"))
        .rect
}

fn ctrl_backslash(rt: &mut Runtime<Shell>) {
    rt.key(KeyEvent {
        key: Key::Command('\\'),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    rt.frame(FRAME_S);
}

/// A press of the pointer at `(x, y)`.
fn tap(rt: &mut Runtime<Shell>, (x, y): (f32, f32)) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME_S);
}

/// Lumen's #general with Mirante beside it in the rail, `width_pt` wide.
fn general(width_pt: f32) -> Runtime<Shell> {
    let mut rt = conversation("");
    rt.update(|shell, tx| {
        let mut servers = shell.nav.servers().servers.clone();
        servers.push(entry("Mirante", &["avisos"]));
        shell.servers_changed(
            ServerList {
                servers,
                direct: crate::badges::Badge::default(),
                account_badges: std::collections::BTreeMap::new(),
            },
            tx,
        );
    });
    rt.frame(FRAME_S);
    resize(&mut rt, width_pt);
    rt
}

/// [`general`] on a narrow window with the sidebar open from its pill.
fn opened(width_pt: f32) -> Runtime<Shell> {
    let mut rt = general(width_pt);
    click(&mut rt, OPENER_KEY);
    assert_eq!(rt.state.sidebar_shown(), Shown::Open);
    rt
}

#[test]
fn a_narrow_window_folds_the_sidebar_into_the_header_and_a_wide_one_docks_it_again() {
    let mut rt = general(1000.0);
    assert!(shows(&rt, SIDEBAR_KEY) && !shows(&rt, OPENER_KEY));
    let docked = rect(&rt, "conversation");
    assert!(docked[0] > 290.0, "beside the rail and the pane");
    resize(&mut rt, 699.0);
    assert!(!shows(&rt, SIDEBAR_KEY), "folded");
    assert!(shows(&rt, OPENER_KEY));
    let folded = rect(&rt, "conversation");
    assert_eq!((folded[0], folded[2]), (0.0, 699.0), "the whole width");
    // The pill leads the header, before the title.
    let opener = rect(&rt, OPENER_KEY);
    let title = rect(&rt, crate::shell::title::TITLE_PILL_KEY);
    assert!(opener[0] + opener[2] < title[0]);
    assert!(tree(&rt).contains("Lumen, servers and channels"));
    resize(&mut rt, 700.0);
    assert!(
        shows(&rt, SIDEBAR_KEY) && !shows(&rt, OPENER_KEY),
        "docked at 700"
    );
}

#[test]
fn under_520_the_pill_shows_only_its_picture_and_keeps_its_name() {
    let mut rt = general(520.0);
    let named_width = rect(&rt, OPENER_KEY)[2];
    resize(&mut rt, 519.0);
    let [_, _, width, height] = rect(&rt, OPENER_KEY);
    assert!(width < named_width, "the name went");
    assert!(
        (width - height).abs() < 0.5,
        "a round pill: {width} × {height}"
    );
    assert!(tree(&rt).contains("Lumen, servers and channels"));
    // At the smallest window the header still holds the pill, the title and the actions.
    resize(&mut rt, crate::window::MIN_SIZE_PT.0);
    let opener = rect(&rt, OPENER_KEY);
    let actions = rect(&rt, crate::shell::header::ACTIONS_PILL_KEY);
    let title = rect(&rt, crate::shell::title::TITLE_PILL_KEY);
    assert!(opener[0] + opener[2] < title[0]);
    assert!(title[0] + title[2] < actions[0], "nothing overlaps");
    assert!(actions[0] + actions[2] <= crate::window::MIN_SIZE_PT.0);
}

#[test]
fn folding_and_docking_keep_the_conversation_its_draft_and_the_keyboard() {
    let mut rt = general(1000.0);
    rt.accessibility_action(COMPOSER_KEY, rune::accesskit::Action::Focus, None);
    rt.frame(FRAME_S);
    super::type_text(&mut rt, "half a thought");
    let key = rt.state.tabs.shown().map(|open| open.key);
    resize(&mut rt, 600.0);
    resize(&mut rt, 1000.0);
    ctrl_backslash(&mut rt);
    ctrl_backslash(&mut rt);
    assert_eq!(field(&rt), "half a thought");
    assert_eq!(rt.state.tabs.shown().map(|open| open.key), key);
    assert_eq!(focused(&rt).as_deref(), Some(COMPOSER_KEY), "still typing");
}

#[test]
fn ctrl_backslash_folds_by_choice_and_resizing_keeps_the_choice() {
    let mut rt = general(1000.0);
    ctrl_backslash(&mut rt);
    assert_eq!(rt.state.sidebar_shown(), Shown::Folded);
    assert!(rt.state.layout.sidebar_folded(), "remembered");
    resize(&mut rt, 600.0);
    resize(&mut rt, 1100.0);
    assert_eq!(rt.state.sidebar_shown(), Shown::Folded, "still folded");
    ctrl_backslash(&mut rt);
    assert_eq!(rt.state.sidebar_shown(), Shown::Docked);
    assert!(!rt.state.layout.sidebar_folded());
    // A narrow window folds it without touching the choice, which docks it again.
    resize(&mut rt, 600.0);
    assert_eq!(rt.state.sidebar_shown(), Shown::Folded);
    assert!(!rt.state.layout.sidebar_folded());
    resize(&mut rt, 1100.0);
    assert_eq!(rt.state.sidebar_shown(), Shown::Docked);
}

#[test]
fn on_a_narrow_window_ctrl_backslash_opens_and_closes_it_without_choosing() {
    let mut rt = general(600.0);
    ctrl_backslash(&mut rt);
    assert_eq!(rt.state.sidebar_shown(), Shown::Open);
    assert!(shows(&rt, SIDEBAR_OPEN_KEY));
    // The app's key reaches past the modal sidebar.
    ctrl_backslash(&mut rt);
    assert_eq!(rt.state.sidebar_shown(), Shown::Folded);
    assert!(!rt.state.layout.sidebar_folded());
}

#[test]
fn picking_a_server_keeps_it_open_and_picking_a_channel_closes_it() {
    let mut rt = opened(600.0);
    assert!(shows(&rt, SIDEBAR_OPEN_KEY));
    click(&mut rt, &tile_key(named("Mirante")));
    assert_eq!(
        rt.state.sidebar_shown(),
        Shown::Open,
        "a server keeps it open"
    );
    assert_eq!(
        rt.state.nav.selected().map(|server| server.id),
        Some(named("Mirante"))
    );
    click(&mut rt, &tile_key(named("Lumen")));
    // Ctrl+Tab moves between the servers it shows, too.
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    rt.frame(FRAME_S);
    assert_eq!(rt.state.sidebar_shown(), Shown::Open);
    assert_eq!(
        rt.state.nav.selected().map(|server| server.id),
        Some(named("Mirante")),
        "the next server"
    );
    click(&mut rt, &tile_key(named("Lumen")));
    click(&mut rt, &channel_key(&channel_id(2)));
    assert_eq!(
        rt.state.sidebar_shown(),
        Shown::Folded,
        "a channel closes it"
    );
    assert_eq!(
        rt.state.nav.selected_channel(),
        Some(channel_id(2).as_str())
    );
    // Once #media's draft is read, its field has the keyboard.
    super::composer::load(&mut rt, "");
    assert_eq!(
        focused(&rt).as_deref(),
        Some(COMPOSER_KEY),
        "the conversation takes the keyboard"
    );
    // The selected channel again closes it too.
    click(&mut rt, OPENER_KEY);
    click(&mut rt, &channel_key(&channel_id(2)));
    assert_eq!(rt.state.sidebar_shown(), Shown::Folded);
}

#[test]
fn direct_keeps_it_open_and_picking_a_conversation_closes_it() {
    let mut rt = opened(600.0);
    let row = dm(1, lia(), "Lia", "Lumen");
    let listed = std::sync::Arc::clone(&row);
    rt.update(move |shell, tx| {
        shell.direct_posted([listed].into_iter().collect(), tx);
    });
    rt.frame(FRAME_S);
    click(&mut rt, DIRECT_KEY);
    assert_eq!(rt.state.sidebar_shown(), Shown::Open);
    assert!(rt.state.nav.direct_shown());
    click(&mut rt, &crate::direct_pane::dm_row_key(&row));
    assert_eq!(rt.state.sidebar_shown(), Shown::Folded);
    assert!(rt.state.nav.picked_dm().is_some());
    // The pill now says what the sidebar shows; the header is read again once it closed.
    assert!(tree(&rt).contains("Direct messages, servers and channels"));
}

#[test]
fn escape_and_the_dimmed_conversation_close_it_and_the_pill_gets_the_keyboard_back() {
    let mut rt = general(600.0);
    rt.accessibility_action(OPENER_KEY, rune::accesskit::Action::Focus, None);
    rt.frame(FRAME_S);
    press(&mut rt, Key::Text(" ".to_owned()));
    assert_eq!(rt.state.sidebar_shown(), Shown::Open);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(channel_key(&channel_id(1)).as_str()),
        "on the shown channel's row"
    );
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.sidebar_shown(), Shown::Folded);
    assert_eq!(focused(&rt).as_deref(), Some(OPENER_KEY));
    // A press on the dimmed conversation, right of the sidebar.
    press(&mut rt, Key::Text(" ".to_owned()));
    assert_eq!(rt.state.sidebar_shown(), Shown::Open);
    tap(&mut rt, (500.0, 400.0));
    assert_eq!(rt.state.sidebar_shown(), Shown::Folded);
    assert_eq!(focused(&rt).as_deref(), Some(OPENER_KEY));
}

#[test]
fn what_grows_inside_the_open_sidebar_closes_first_on_escape() {
    let mut rt = opened(600.0);
    // The server card, grown from the server pill.
    click(&mut rt, SERVER_BODY_KEY);
    assert!(rt.state.nav.card_open());
    // Ctrl+\ waits while the card holds the keyboard.
    ctrl_backslash(&mut rt);
    assert_eq!(rt.state.sidebar_shown(), Shown::Open);
    press(&mut rt, Key::Escape);
    assert!(!rt.state.nav.card_open());
    assert_eq!(
        rt.state.sidebar_shown(),
        Shown::Open,
        "only the card closed"
    );
    // A tile's menu.
    rt.accessibility_action(
        &tile_key(named("Mirante")),
        rune::accesskit::Action::Focus,
        None,
    );
    rt.frame(FRAME_S);
    press(&mut rt, Key::ContextMenu);
    assert!(rt.state.nav.menu.is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.state.nav.menu.is_none());
    assert_eq!(rt.state.sidebar_shown(), Shown::Open);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(tile_key(named("Mirante")).as_str()),
        "back on its tile"
    );
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.sidebar_shown(), Shown::Folded);
}

#[test]
fn the_open_sidebar_counts_as_a_popup_over_the_conversation() {
    let mut rt = opened(600.0);
    assert!(rt.state.popup_shown(), "covered");
    press(&mut rt, Key::Escape);
    assert!(!rt.state.popup_shown());
}

#[test]
fn with_no_conversation_shown_the_pill_still_opens_the_sidebar() {
    let mut rt = general(600.0);
    // Direct with nothing picked: no title, no composer (no SDK here: the shell lets go of
    // the timeline itself).
    rt.update(|shell, tx| {
        shell.select_direct(tx);
        shell.tabs.show(None, false);
    });
    rt.frame(FRAME_S);
    assert!(rt.state.tabs.shown().is_none());
    assert!(shows(&rt, OPENER_KEY));
    assert!(tree(&rt).contains("Direct messages, servers and channels"));
    click(&mut rt, OPENER_KEY);
    assert_eq!(rt.state.sidebar_shown(), Shown::Open);
    assert!(shows(&rt, DIRECT_KEY));
}

#[test]
fn with_no_server_yet_the_pill_says_servers_and_opens_the_rail() {
    let mut rt = super::app();
    resize(&mut rt, 600.0);
    assert!(rt.state.nav.selected().is_none());
    assert!(tree(&rt).contains("Servers and channels"));
    click(&mut rt, OPENER_KEY);
    assert!(
        shows(&rt, crate::rail::ADD_KEY),
        "the rail's + is reachable"
    );
}

#[test]
fn the_shortcuts_sheet_lists_ctrl_backslash() {
    let mut rt = general(1000.0);
    rt.update(Shell::toggle_shortcuts);
    rt.frame(FRAME_S);
    assert!(tree(&rt).contains("Fold or dock the sidebar"));
}

#[test]
fn a_settled_folded_window_asks_for_no_more_frames() {
    let mut rt = general(600.0);
    assert!(super::settles(&mut rt));
    click(&mut rt, OPENER_KEY);
    assert!(super::settles(&mut rt), "open, too");
}

#[test]
fn the_server_pill_body_in_the_open_sidebar_is_the_real_one() {
    let rt = opened(600.0);
    assert!(shows(&rt, SERVER_BODY_KEY));
    assert!(shows(&rt, &channel_key(&channel_id(1))));
    let sidebar = rect(&rt, SIDEBAR_OPEN_KEY);
    assert_eq!(sidebar[0], 0.0);
    assert_eq!(sidebar[3], HEIGHT_PT, "the window's height");
}

/// Whether a control keyed `…-{suffix}` shows on a call pill or the card.
fn call_control_shows(rt: &Runtime<Shell>, suffix: &str) -> bool {
    rt.elements().into_iter().any(|element| {
        !element.exiting
            && element.key.as_deref().is_some_and(|key| {
                key.ends_with(suffix)
                    && (key.starts_with("call-pill")
                        || key.starts_with("call-account")
                        || key.starts_with("call-card"))
            })
    })
}

/// Joins, leaves and their cancels the call was sent, as opposed to its videos' interest.
fn membership_sent(inbox: &mut tokio::sync::mpsc::UnboundedReceiver<Command>) -> usize {
    super::calls::sent(inbox)
        .into_iter()
        .filter(|command| {
            matches!(
                command,
                Command::Join { .. }
                    | Command::CancelJoin { .. }
                    | Command::Control {
                        control: Control::Leave,
                        ..
                    }
            )
        })
        .count()
}

#[test]
fn above_your_account_the_controls_float_while_the_sidebar_folds_and_come_back_when_it_docks() {
    let (mut rt, mut inbox) = in_call_elsewhere();
    resize(&mut rt, 1000.0);
    place_pill(&mut rt, CallControls::AboveAccount);
    assert!(shows(&rt, ACCOUNT_CALL_KEY) && !shows(&rt, CALL_PILL_KEY));
    // The card grows from the account pill, and follows the controls as they move.
    click(&mut rt, "call-account-body");
    assert!(shows(&rt, CALL_CARD_KEY));
    membership_sent(&mut inbox);
    for width in [600.0, 400.0] {
        resize(&mut rt, width);
        assert!(!shows(&rt, ACCOUNT_CALL_KEY), "no account pill folded");
        assert!(
            shows(&rt, CALL_PILL_KEY),
            "floating in the header at {width}"
        );
        // The card hangs under the floating pill, not from the account pill that went.
        let card = rect(&rt, CALL_CARD_KEY);
        let pill = rect(&rt, CALL_PILL_KEY);
        assert!(card[1] >= pill[1], "the card hangs from it at {width}");
        assert!(
            card[1] < pill[1] + pill[3] + 40.0,
            "right under it at {width}"
        );
        assert!(call_control_shows(&rt, "-mic") && call_control_shows(&rt, "-leave"));
        // The pill keeps its gap from the folded sidebar's pill and the actions pill.
        let pill = rect(&rt, CALL_PILL_KEY);
        let opener = rect(&rt, OPENER_KEY);
        assert!(opener[0] + opener[2] < pill[0]);
        assert!(pill[0] + pill[2] <= width);
    }
    // Opening the sidebar over the conversation shows no second pill in it.
    press(&mut rt, Key::Escape);
    assert!(!shows(&rt, CALL_CARD_KEY), "the card folded first");
    click(&mut rt, OPENER_KEY);
    assert_eq!(rt.state.sidebar_shown(), Shown::Open);
    assert!(!shows(&rt, ACCOUNT_CALL_KEY));
    press(&mut rt, Key::Escape);
    resize(&mut rt, 1000.0);
    assert!(
        shows(&rt, ACCOUNT_CALL_KEY) && !shows(&rt, CALL_PILL_KEY),
        "back above it"
    );
    // Folded by choice on a wide window, they float too; the setting stays as saved.
    ctrl_backslash(&mut rt);
    assert!(shows(&rt, CALL_PILL_KEY) && !shows(&rt, ACCOUNT_CALL_KEY));
    assert!(call_control_shows(&rt, "-mic") && call_control_shows(&rt, "-leave"));
    assert_eq!(
        rt.state.voice_settings().controls,
        CallControls::AboveAccount
    );
    ctrl_backslash(&mut rt);
    assert!(shows(&rt, ACCOUNT_CALL_KEY));
    assert_eq!(
        membership_sent(&mut inbox),
        0,
        "still in the call, never rejoined"
    );
    assert!(rt.state.call.active().is_some());
}

/// Whether `inner` lies inside `outer`, both `[x, y, w, h]`, to half a point.
fn within(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

#[test]
fn at_the_largest_text_and_spacing_the_header_and_composer_fit_at_360_and_700() {
    let (mut rt, _inbox) = in_call_elsewhere();
    // #general's rows, so the header has its title and actions; a long channel name.
    rt.update(|shell, tx| {
        let key = shell.composer.shown().unwrap().0;
        let items = (1..=3)
            .map(|n| super::replying::item(n, lia(), &format!("message {n}"), None))
            .collect();
        let mut open = crate::timeline::OpenTimeline::loaded(key, items);
        open.resources = Some(std::sync::Arc::new(super::replying::resources_owned_by(
            key,
            lia(),
        )));
        shell.tabs.show(Some(key), false);
        *shell.tabs.shown_mut().unwrap() = open;
        let mut servers = shell.nav.servers().servers.clone();
        servers[0].channels[0].name = "anúncios-e-novidades-da-comunidade".to_owned();
        shell.servers_changed(
            ServerList {
                servers,
                direct: crate::badges::Badge::default(),
                account_badges: std::collections::BTreeMap::new(),
            },
            tx,
        );
        let mut appearance = *shell.appearance.appearance();
        appearance.shape = appearance
            .shape
            .with(crate::appearance::ShapeValue::TextSize, 16.0)
            .with(crate::appearance::ShapeValue::Spacing, 1.25);
        shell.set_appearance(appearance, tx);
    });
    rt.frame(FRAME_S);
    for width in [crate::window::MIN_SIZE_PT.0, 699.0, 700.0] {
        resize(&mut rt, width);
        let conversation = rect(&rt, "conversation");
        let actions = rect(&rt, crate::shell::header::ACTIONS_PILL_KEY);
        let title = rect(&rt, crate::shell::title::TITLE_PILL_KEY);
        let pill = rect(&rt, CALL_PILL_KEY);
        assert!(within(actions, conversation), "actions at {width}");
        assert!(
            title[0] + title[2] < pill[0],
            "title before the call pill at {width}"
        );
        assert!(
            pill[0] + pill[2] < actions[0],
            "call pill before the actions at {width}"
        );
        if shows(&rt, OPENER_KEY) {
            let opener = rect(&rt, OPENER_KEY);
            assert!(opener[0] + opener[2] < title[0], "opener first at {width}");
        }
        for key in [COMPOSER_KEY, crate::composer::COMPOSER_PILL_KEY] {
            assert!(within(rect(&rt, key), conversation), "{key} at {width}");
        }
    }
}

#[test]
fn opening_and_docking_the_sidebar_never_isolates_its_glass_pills() {
    let mut rt = general(600.0);
    rt.track_marks = true;
    rt.frame(FRAME_S);
    rt.update(Shell::sidebar_pill_pressed);
    // Every frame of the opening: an isolated glass pill draws black until it settles.
    for frame in 0..30 {
        rt.frame(FRAME_S);
        let (glass, isolated, _) = crate::glass::tests::glass_isolation(&rt);
        assert!(
            glass >= 2,
            "the server and account pills are glass (frame {frame})"
        );
        assert_eq!(isolated, 0, "no glass pill in a layer on frame {frame}");
    }
    // Docked again by a wider window: the same pills, beside the conversation.
    rt.set_viewport((1000.0, HEIGHT_PT), 1.0);
    for frame in 0..30 {
        rt.frame(FRAME_S);
        let (_, isolated, _) = crate::glass::tests::glass_isolation(&rt);
        assert_eq!(
            isolated, 0,
            "no glass pill in a layer on frame {frame} docking"
        );
    }
}

#[test]
fn folding_closes_what_grew_from_the_pills_so_the_keys_still_work() {
    let mut rt = general(1000.0);
    rt.update(Shell::toggle_accounts);
    rt.frame(FRAME_S);
    assert!(rt.state.nav.accounts_open());
    resize(&mut rt, 600.0);
    assert!(
        !rt.state.nav.accounts_open(),
        "gone with the pane it grew in"
    );
    ctrl_backslash(&mut rt);
    assert_eq!(rt.state.sidebar_shown(), Shown::Open, "Ctrl+\\ still heard");
}

#[test]
fn the_keyboard_follows_the_sidebar_as_the_window_folds_and_docks_it() {
    let mut rt = general(1000.0);
    let row = channel_key(&channel_id(1));
    rt.accessibility_action(&row, rune::accesskit::Action::Focus, None);
    rt.frame(FRAME_S);
    assert_eq!(focused(&rt).as_deref(), Some(row.as_str()));
    // Folded under the keyboard: it goes to the pill, not nowhere.
    resize(&mut rt, 600.0);
    assert_eq!(focused(&rt).as_deref(), Some(OPENER_KEY));
    // Open, then wide again: it stays in the sidebar, now docked.
    press(&mut rt, Key::Text(" ".to_owned()));
    assert_eq!(rt.state.sidebar_shown(), Shown::Open);
    resize(&mut rt, 1000.0);
    assert_eq!(rt.state.sidebar_shown(), Shown::Docked);
    assert_eq!(focused(&rt).as_deref(), Some(row.as_str()));
    // Folded while typing: the keyboard stays in the field.
    rt.accessibility_action(COMPOSER_KEY, rune::accesskit::Action::Focus, None);
    rt.frame(FRAME_S);
    resize(&mut rt, 600.0);
    assert_eq!(focused(&rt).as_deref(), Some(COMPOSER_KEY));
}

#[test]
fn ctrl_backslash_waits_under_settings() {
    let mut rt = general(600.0);
    rt.update(Shell::toggle_settings);
    rt.frame(FRAME_S);
    ctrl_backslash(&mut rt);
    assert_eq!(rt.state.sidebar_shown(), Shown::Folded);
}
