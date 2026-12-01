//! The system tray's icon (`docs/design.md` §8, D9 additions): Papo's icon
//! with the unread badge (`tray_icon`), its tooltip, and a menu of Open
//! Papo (Hide Papo while the window shows), a separator and Quit. In a call
//! (§17.8) the menu starts with "In {channel} · {server}", Turn off (on)
//! microphone and Leave call, and the tooltip says so. A primary click
//! shows the window, or hides it when it shows and has the keyboard.
//!
//! Owns making the `rune::Tray` and its icon's pixels. Rune runs it on its
//! own thread (`StatusNotifierItem` and dbusmenu on Linux), so it answers while
//! the window is hidden; what a click or a pick does is the shell's
//! (`shell/system_tray`). Whether a tray shows it at all is
//! `lifecycle::tray_host`'s.

use std::sync::LazyLock;

use rune::{AppHandle, Color, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

use crate::design::{Accent, Background, MENTION_HIGHLIGHT_HUE_DEGREES, Palette, Theme};
use crate::shell::Shell;
use crate::strings;
use crate::tray_icon::{self, ICON_PX, Mark};
use crate::window::APP_ID;

/// The menu items' ids.
pub(crate) const OPEN_ID: &str = "open";
pub(crate) const HIDE_ID: &str = "hide";
pub(crate) const QUIT_ID: &str = "quit";
/// The call's items: its place (a label), its microphone and Leave call.
pub(crate) const CALL_PLACE_ID: &str = "call-place";
pub(crate) const CALL_MIC_ID: &str = "call-mic";
pub(crate) const CALL_LEAVE_ID: &str = "call-leave";

/// The call as the tray's menu shows it: the one its items act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TrayCall {
    pub(crate) account: papo_sdk::AccountId,
    pub(crate) attempt: papo_sdk::CallAttemptId,
    pub(crate) channel: papo_sdk::Uuid,
    /// "In {channel} · {server}".
    pub(crate) place: String,
    pub(crate) mic_on: bool,
}

/// Papo's icon at [`ICON_PX`], straight RGBA; none when it can't be read.
static ICON: LazyLock<Option<Vec<u8>>> = LazyLock::new(|| {
    let decoded = image::load_from_memory_with_format(
        include_bytes!("../../../assets/icon.png"),
        image::ImageFormat::Png,
    );
    match decoded {
        Ok(icon) => {
            let pixels = icon
                .resize_exact(ICON_PX, ICON_PX, image::imageops::FilterType::Lanczos3)
                .to_rgba8();
            Some(pixels.into_raw())
        }
        Err(error) => {
            log::warn!("the tray icon was not read: {error}");
            None
        }
    }
});

/// The icon with `mark` on it, in the rail's mention red (Graphite's: the
/// panel's colours are not the app's); none when the icon can't be read.
pub(crate) fn icon(mark: &Mark) -> Option<TrayIcon> {
    let base = ICON.as_ref()?;
    let red = Palette::with(
        Theme::Graphite,
        Accent::default(),
        &Background::default(),
        MENTION_HIGHLIGHT_HUE_DEGREES,
    )
    .mention;
    let pixels = tray_icon::badged(base, mark, red, Color::WHITE);
    Some(TrayIcon::rgba(ICON_PX, ICON_PX, pixels))
}

/// The tooltip for `mark`: "Papo", or with the count; in a call, "Papo · In a call" (the icon
/// keeps its badge).
pub(crate) fn tooltip(mark: &Mark, in_call: bool) -> String {
    if in_call {
        return strings::tray_tooltip_call().to_owned();
    }
    match mark {
        Mark::Nothing => strings::tray_tooltip().to_owned(),
        Mark::Dot => strings::tray_tooltip_unread().to_owned(),
        // "1" is an exact one: a lower bound reads "1+".
        Mark::Count(count) if count == "1" => strings::tray_tooltip_one().to_owned(),
        Mark::Count(count) => strings::tray_tooltip_count(count),
    }
}

/// The menu: in a call, its place, its microphone and Leave call first; then Open Papo while
/// the window is hidden, Hide Papo while it shows; then Quit.
pub(crate) fn menu(window_shown: bool, call: Option<&TrayCall>) -> Vec<TrayItem> {
    let mut items = Vec::new();
    if let Some(call) = call {
        items.push(TrayItem::action(CALL_PLACE_ID, call.place.clone()).enabled(false));
        // The attempt rides in the ids: a menu still open from an earlier call acts on nothing.
        let attempt = call.attempt.raw();
        items.push(TrayItem::action(
            format!("{CALL_MIC_ID}:{attempt}"),
            strings::call_mic(call.mic_on),
        ));
        items.push(TrayItem::action(
            format!("{CALL_LEAVE_ID}:{attempt}"),
            strings::call_leave(),
        ));
        items.push(TrayItem::Separator);
    }
    items.push(if window_shown {
        TrayItem::action(HIDE_ID, strings::tray_hide())
    } else {
        TrayItem::action(OPEN_ID, strings::tray_open())
    });
    items.push(TrayItem::Separator);
    items.push(TrayItem::action(QUIT_ID, strings::shortcuts_quit()));
    items
}

/// Papo's tray icon, its events handed to the shell through `app`; none
/// where the platform has no tray or the icon can't be read. Its menu is
/// set for a shown window; the shell sets it right when it takes the icon.
pub(crate) fn start(app: &AppHandle<Shell>) -> Option<Tray> {
    let icon = icon(&Mark::Nothing)?;
    let spec = TraySpec::new(APP_ID, strings::window_title(), icon)
        .tooltip(tooltip(&Mark::Nothing, false))
        .menu(menu(true, None));
    let handle = app.clone();
    let made = Tray::new(spec, move |event| {
        let app = handle.clone();
        handle.update_if(move |shell: &mut Shell, tx: &mut rune::Tx| {
            shell.tray_event(&event, &app, tx)
        });
    });
    made.inspect_err(|error| log::warn!("no tray icon: {error}"))
        .ok()
}

/// What a tray event asks of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The primary click, with the host's activation token.
    Toggle(Option<String>),
    Open,
    Hide,
    Quit,
    /// The call's Turn off (on) microphone, from the menu made for this attempt.
    CallMic(papo_sdk::CallAttemptId),
    /// The call's Leave call, from the menu made for this attempt.
    CallLeave(papo_sdk::CallAttemptId),
    /// A menu item this app does not have.
    Nothing,
}

/// What `event` asks.
pub(crate) fn asked(event: &TrayEvent) -> Asked {
    match event {
        TrayEvent::Activate { token } => Asked::Toggle(token.clone()),
        TrayEvent::Menu(id) if id == OPEN_ID => Asked::Open,
        TrayEvent::Menu(id) if id == HIDE_ID => Asked::Hide,
        TrayEvent::Menu(id) if id == QUIT_ID => Asked::Quit,
        TrayEvent::Menu(id) => call_item(id).unwrap_or(Asked::Nothing),
        _ => Asked::Nothing,
    }
}

/// A call item's id, `{item}:{attempt}`, as what it asks.
fn call_item(id: &str) -> Option<Asked> {
    let (item, attempt) = id.split_once(':')?;
    let attempt = papo_sdk::CallAttemptId::from_raw(attempt.parse().ok()?);
    match item {
        CALL_MIC_ID => Some(Asked::CallMic(attempt)),
        CALL_LEAVE_ID => Some(Asked::CallLeave(attempt)),
        _ => None,
    }
}
