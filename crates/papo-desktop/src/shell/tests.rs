//! Headless tests of the shell view: the production view in Rune's
//! `Runtime`, with no window, display or GPU. They prove behaviour, not
//! pixels or the platform's input method. No SDK client is open: requests the
//! screens send are dropped, and the tests post the SDK's answers themselves.

use papo_sdk::{AccountId, ServerAddress, ServerId, Uuid};
use rune::{AppSpec, Env, Key, KeyEvent, Mods, Runtime};

use super::{Shell, view};
use crate::account_watch::{Accounts, Credentials, SignedOut};
use crate::composer::COMPOSER_KEY;
use crate::sign_in::{AlreadyAdded, Discovery, Event, Probe, SavedAccounts};

mod accounts;
mod app_keys;
mod audio;
mod avatars;
mod call_camera;
mod call_floating_wakes;
mod call_growth;
mod call_key_delivery;
mod call_keys;
mod call_people;
mod call_pill;
mod call_quit;
mod call_scale;
mod call_screen;
mod call_shapes;
mod call_share_sound;
mod call_stage;
mod call_video_interest;
mod call_viewer;
mod calls;
mod channel_keys;
mod composer;
mod description;
mod direct;
mod direct_accounts;
mod direct_lists;
mod editing;
mod emoji_picker;
mod emoji_suggestions;
mod first_run;
mod gif_favorites;
mod gif_picker;
mod last_place;
mod links;
mod media;
mod members_pane;
mod message_menu;
mod navigation;
mod new_message;
mod notified;
mod outgoing;
mod overlay_exposure;
mod picture_sessions;
mod pins;
pub(super) mod players;
mod profile_card;
mod quit_ask;
mod recording;
mod replying;
mod search;
mod send_admission;
mod server_audit;
mod server_card;
mod server_emoji;
mod server_roles;
mod server_settings;
mod server_webhooks;
mod settings;
mod settings_account;
mod settings_colours;
mod settings_conversations;
mod settings_diagnostics;
mod settings_general;
mod settings_notifications;
mod settings_previews;
mod shortcuts_anywhere;
mod sidebar;
mod system_tray;
mod timeline;
mod tooltips;
mod tracks;
mod tray;
mod trimming;
mod typing;
mod unsent_audio;
mod video;
mod voice;
mod writing;

const SIZE_PT: (f32, f32) = (1000.0, 700.0);
const FRAME_S: f64 = 1.0 / 60.0;

/// The shell once the SDK said which accounts are saved.
fn runtime_with(accounts: Accounts) -> Runtime<Shell> {
    runtime_sized(accounts, SIZE_PT)
}

/// `runtime_with` in a window `size_pt` big.
fn runtime_sized(accounts: Accounts, size_pt: (f32, f32)) -> Runtime<Shell> {
    let mut rt = Runtime::with_text(
        test_shell(accounts),
        view,
        size_pt,
        test_env(),
        crate::fonts::text_system(),
    );
    // The window's keys, as `window::spec` hands them to Rune.
    rt.on_key = Some(Shell::on_key);
    rt.frame(0.0);
    rt
}

/// A shell with `accounts` saved and the same identity for every send.
fn test_shell(accounts: Accounts) -> Shell {
    let mut shell = Shell {
        // No randomness in tests: every send takes the same identity.
        local_ids: || Uuid::from_u128(1),
        ..Shell::default()
    };
    shell.accounts_changed(accounts);
    shell
}

fn test_env() -> Env {
    Env {
        system_dark: true,
        scale: 1.0,
    }
}

/// [`app`] built as the window's `App` builds it, so the call's keys reach the shell through
/// Rune's window-wide capture (`hear_call_keys`), which only an `App` can install. Like the
/// window, it lets motion play only in commits input caused; it has no `setup` or `poll`.
pub(super) fn app_with_window_keys() -> Runtime<Shell> {
    let shell = test_shell(Accounts {
        saved: 1,
        signed_out: Vec::new(),
    });
    let spec = AppSpec {
        on_key: Some(Shell::on_key),
        fonts: crate::fonts::FONTS,
        families: crate::fonts::FAMILIES,
        ..AppSpec::new("Papo", SIZE_PT, Shell::default, view)
    };
    let app = super::call_keys::hear_call_keys(rune::App::new(spec).init(move || shell));
    let mut rt = app.headless_runtime(SIZE_PT, test_env());
    rt.frame(0.0);
    rt
}

/// The app with one account signed in.
fn app() -> Runtime<Shell> {
    runtime_with(Accounts {
        saved: 1,
        signed_out: Vec::new(),
    })
}

/// First run, on the server step: no account saved, and Continue pressed on the Appearance
/// step (`first_run_appearance`).
fn first_run() -> Runtime<Shell> {
    let mut rt = first_run_appearance();
    rt.update(|shell, _tx| shell.first_run_continue());
    rt.frame(FRAME_S);
    rt
}

/// First run, on the Appearance step: no account saved on a device that never had one.
fn first_run_appearance() -> Runtime<Shell> {
    runtime_with(Accounts::default())
}

fn server_id() -> ServerId {
    ServerAddress::parse("https://papo.example.invalid")
        .unwrap()
        .id()
}

/// A saved account whose session expired.
fn expired() -> SignedOut {
    SignedOut {
        id: AccountId::new(server_id(), Uuid::nil()),
        credentials: Credentials::Kept,
        address: "https://papo.example.invalid".to_owned(),
        username: "ana".to_owned(),
        signing_in: false,
    }
}

/// The summary with one working account and `expired` signed out.
fn one_expired(rt: &mut Runtime<Shell>) {
    rt.update(|shell, _tx| {
        shell.accounts_changed(Accounts {
            saved: 2,
            signed_out: vec![expired()],
        });
    });
    rt.frame(FRAME_S);
}

fn press(rt: &mut Runtime<Shell>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(FRAME_S);
}

fn type_text(rt: &mut Runtime<Shell>, text: &str) {
    press(rt, Key::Text(text.to_owned()));
}

fn post(rt: &mut Runtime<Shell>, event: Event) {
    rt.update(|shell, _tx| {
        shell.sign_in_event(event);
    });
    rt.frame(FRAME_S);
}

fn tree(rt: &Runtime<Shell>) -> String {
    rt.accessibility_json().to_string()
}

fn settles(rt: &mut Runtime<Shell>) -> bool {
    for _ in 0..120 {
        rt.frame(FRAME_S);
    }
    !rt.frame(FRAME_S) && rt.wake_deadline().is_none()
}

/// Probes an address on the first-run screen and answers that it is a new
/// public server named Lumen.
fn signed_in_screen() -> Runtime<Shell> {
    let mut rt = first_run();
    type_text(&mut rt, "papo.example.invalid");
    press(&mut rt, Key::Enter);
    let probe = Probe::Added {
        id: server_id(),
        discovery: Discovery {
            name: Some("Lumen".to_owned()),
            public: true,
            icon: None,
        },
    };
    post(&mut rt, Event::Probed(probe));
    rt
}

#[test]
fn nothing_shows_before_the_sdk_says_which_accounts_are_saved() {
    let env = Env {
        system_dark: false,
        scale: 1.0,
    };
    let mut rt = Runtime::with_text(
        Shell::default(),
        view,
        SIZE_PT,
        env,
        crate::fonts::text_system(),
    );
    rt.frame(0.0);
    assert!(rt.find(COMPOSER_KEY).is_none());
    assert!(rt.find("sign-in").is_none());
}

#[test]
fn first_run_fills_the_window_with_the_server_step() {
    let mut rt = first_run();
    assert!(rt.find("sign-in").is_some());
    assert!(rt.find("sign-in-popup").is_none(), "no popup on first run");
    assert!(rt.find(COMPOSER_KEY).is_none());
    type_text(&mut rt, "papo");
    assert_eq!(
        rt.state.fields.address.text, "papo",
        "the address has focus"
    );
    let tree = tree(&rt);
    for name in ["Add a server", "Address", "Connect"] {
        assert!(tree.contains(&format!("\"{name}\"")), "{name}: {tree}");
    }
}

#[test]
fn return_connects_and_the_button_says_so_while_it_waits() {
    let mut rt = first_run();
    type_text(&mut rt, "papo.example.invalid");
    press(&mut rt, Key::Enter);
    assert!(
        tree(&rt).contains("\"Connecting…\""),
        "the busy label: {}",
        tree(&rt)
    );
    assert!(
        rt.wake_deadline().is_some() || rt.frame(FRAME_S),
        "the spinner turns while it waits"
    );
}

#[test]
fn an_address_problem_shows_when_the_field_loses_focus() {
    let mut rt = first_run();
    type_text(&mut rt, "ftp://papo.example.invalid");
    assert!(!tree(&rt).contains("Use http:// or https://."));
    press(&mut rt, Key::Tab);
    assert!(
        tree(&rt).contains("Use http:// or https://."),
        "{}",
        tree(&rt)
    );
}

#[test]
fn a_new_public_server_asks_for_the_account_and_names_itself() {
    let mut rt = signed_in_screen();
    let tree = tree(&rt);
    for name in ["Lumen", "Username", "Password", "Sign in", "Create account"] {
        assert!(tree.contains(&format!("\"{name}\"")), "{name}: {tree}");
    }
    type_text(&mut rt, "ana");
    assert_eq!(
        rt.state.fields.username.text, "ana",
        "the username has focus"
    );
    assert!(settles(&mut rt), "the account step settles once answered");
}

#[test]
fn signing_in_closes_the_screen_and_names_the_server() {
    let mut rt = signed_in_screen();
    post(&mut rt, Event::SignedIn(Ok(())));
    assert!(rt.find("sign-in").is_none());
    assert!(tree(&rt).contains("Connected to Lumen"), "{}", tree(&rt));
    rt.accessibility_action("connected-dismiss", rune::accesskit::Action::Click, None);
    rt.frame(FRAME_S);
    assert!(rt.find("connected").is_none());
}

#[test]
fn the_popup_closes_on_escape_and_forgets_what_was_typed() {
    let mut rt = app();
    rt.update(|shell, _tx| shell.add_server());
    rt.frame(FRAME_S);
    assert!(rt.find("sign-in-popup").is_some());
    assert!(
        tree(&rt).contains("\"Close\""),
        "the close button is named: {}",
        tree(&rt)
    );
    type_text(&mut rt, "papo.example.invalid");
    press(&mut rt, Key::Escape);
    assert!(rt.find("sign-in-popup").is_none());
    assert_eq!(rt.state.fields.address.text, "");
}

#[test]
fn an_expired_session_asks_to_sign_in_again_as_the_same_person() {
    let account = expired();
    let rt = runtime_with(Accounts {
        saved: 1,
        signed_out: vec![account],
    });
    assert!(rt.find("sign-in-popup").is_none(), "nothing else to show");
    assert_eq!(rt.state.fields.username.text, "ana");
    let tree = tree(&rt);
    assert!(tree.contains("Session expired. Sign in again."), "{tree}");
    assert!(!tree.contains("\"Create account\""), "{tree}");
    assert!(!tree.contains("\"Change server\""), "{tree}");
}

#[test]
fn a_session_that_expires_while_another_account_works_opens_in_the_popup() {
    let mut rt = app();
    one_expired(&mut rt);
    assert!(rt.find("sign-in-popup").is_some());
}

#[test]
fn an_account_whose_sign_in_is_running_is_not_offered_until_it_ends() {
    let mut rt = app();
    let summary = |signing_in| Accounts {
        saved: 2,
        signed_out: vec![SignedOut {
            signing_in,
            ..expired()
        }],
    };
    // The summary posted while an Add account sign-in runs.
    rt.update(|shell, _tx| {
        shell.accounts_changed(summary(true));
    });
    rt.frame(FRAME_S);
    assert!(
        rt.find("sign-in-popup").is_none(),
        "a working account offered"
    );
    // The attempt failed: the account is offered now.
    rt.update(|shell, _tx| {
        shell.accounts_changed(summary(false));
    });
    rt.frame(FRAME_S);
    assert!(rt.find("sign-in-popup").is_some());
}

#[test]
fn a_settled_server_step_asks_for_no_more_frames() {
    let mut rt = first_run();
    assert!(settles(&mut rt), "an idle server step keeps drawing");
}

#[test]
fn a_closed_sign_in_again_stays_closed_while_the_account_stays_signed_out() {
    let mut rt = app();
    one_expired(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(rt.find("sign-in-popup").is_none());
    one_expired(&mut rt);
    assert!(rt.find("sign-in-popup").is_none(), "it came straight back");
}

#[test]
fn a_session_that_expires_behind_another_screen_is_offered_once_it_closes() {
    let mut rt = app();
    rt.update(|shell, _tx| shell.add_server());
    rt.frame(FRAME_S);
    one_expired(&mut rt);
    assert!(
        !tree(&rt).contains("Session expired"),
        "the open screen stays"
    );
    press(&mut rt, Key::Escape);
    assert!(
        tree(&rt).contains("Session expired. Sign in again."),
        "{}",
        tree(&rt)
    );
}

#[test]
fn open_on_an_already_added_server_signs_its_signed_out_account_in_again() {
    let mut rt = app();
    rt.update(|shell, _tx| shell.add_server());
    rt.frame(FRAME_S);
    type_text(&mut rt, "papo.example.invalid");
    press(&mut rt, Key::Enter);
    let already = AlreadyAdded {
        id: server_id(),
        name: "Lumen".to_owned(),
        address: "papo.example.invalid".to_owned(),
        saved: SavedAccounts::SignedOut(expired()),
        public: true,
        icon: None,
    };
    post(&mut rt, Event::Probed(Probe::AlreadyAdded(already)));
    assert!(
        tree(&rt).contains("You already added Lumen."),
        "{}",
        tree(&rt)
    );
    rt.accessibility_action("feedback-open", rune::accesskit::Action::Click, None);
    rt.frame(FRAME_S);
    let tree = tree(&rt);
    assert!(rt.find("sign-in-popup").is_some(), "still in the popup");
    assert!(tree.contains("Session expired. Sign in again."), "{tree}");
    assert!(!tree.contains("\"Change server\""), "{tree}");
    assert_eq!(rt.state.fields.username.text, "ana");
}

/// An emoji count that ranks `quick` in its order, most used first.
pub(crate) fn ranked(quick: &[String]) -> Vec<(String, u64)> {
    quick
        .iter()
        .zip((1..=100).rev())
        .map(|(emoji, count)| (emoji.clone(), count))
        .collect()
}
