//! A control's own tooltip in the window, headless: it shows once the pointer rests on the
//! control for the hint's delay, beside it (under it, or over it with no room), in the tooltip's look with the control's shortcut as
//! keycaps; it goes on a press, a key, a wheel over the control or the pointer leaving; it never
//! opens on keyboard focus; one whose control went draws nothing.

use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::composer::{in_general_from, load};
use super::{FRAME_S, Shell, app_with_window_keys};
use crate::composer::squircles::ATTACH_KEY;
use crate::design::HINT_DELAY_S;
use crate::tooltip::{TOOLTIP_KEY, Tip, TooltipHost};

/// #general, with the window's own key wiring and its poll, as in the window.
fn general() -> Runtime<Shell> {
    let mut rt = in_general_from(app_with_window_keys());
    load(&mut rt, "");
    rt.poll = Some(Shell::poll);
    rt
}

fn element(rt: &Runtime<Shell>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
}

fn middle(rt: &Runtime<Shell>, key: &str) -> (f32, f32) {
    let [x, y, width, height] = element(rt, key).expect("drawn").rect;
    (x + width / 2.0, y + height / 2.0)
}

/// The pointer comes to rest on the element keyed `key`, and stays past the hint's delay.
fn rest_on(rt: &mut Runtime<Shell>, key: &str) {
    let (x, y) = middle(rt, key);
    rt.pointer_move(x, y);
    rt.frame(FRAME_S);
    rt.frame(HINT_DELAY_S);
    rt.frame(FRAME_S);
}

/// The pointer comes to rest on the paperclip, and stays past the hint's delay.
fn rest_on_attach(rt: &mut Runtime<Shell>) {
    rest_on(rt, ATTACH_KEY);
}

/// Something that dismisses the tooltip.
type Dismissal = fn(&mut Runtime<Shell>);

fn tooltip(rt: &Runtime<Shell>) -> Option<ElementInfo> {
    element(rt, TOOLTIP_KEY)
}

#[test]
fn a_control_s_tooltip_shows_beside_it_after_the_delay_with_its_shortcut() {
    let mut rt = general();
    let (x, y) = middle(&rt, ATTACH_KEY);
    rt.pointer_move(x, y);
    rt.frame(FRAME_S);
    rt.frame(HINT_DELAY_S / 2.0);
    assert!(tooltip(&rt).is_none(), "not before the delay");
    rt.frame(HINT_DELAY_S);
    rt.frame(FRAME_S);
    let shown = tooltip(&rt).expect("the tooltip shows");
    // The composer is at the window's foot, so it opens over the paperclip.
    let [_, button_y, _, _] = element(&rt, ATTACH_KEY).unwrap().rect;
    let [_, tip_y, _, tip_height] = shown.rect;
    assert!(tip_y + tip_height <= button_y, "over the control");
    let tree = super::tree(&rt);
    assert!(tree.contains("\"tooltip\""), "{tree}");
    assert!(tree.contains(crate::strings::attach_button()), "{tree}");
    assert!(
        tree.contains(crate::strings::shortcut_attach()),
        "its keycap: {tree}"
    );
    assert!(rt.help_tooltip().is_none(), "Rune draws none of its own");
}

#[test]
fn it_goes_on_a_press_a_key_a_wheel_or_the_pointer_leaving_and_stays_gone() {
    let dismissals: [(&str, Dismissal); 4] = [
        ("press", |rt| {
            let (x, y) = middle(rt, "conversation");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        }),
        ("key", |rt| {
            rt.key(KeyEvent {
                key: Key::Function(9),
                mods: Mods::default(),
            });
        }),
        ("wheel", |rt| {
            let (x, y) = middle(rt, ATTACH_KEY);
            rt.wheel_event(rune::WheelEvent::new(0.0, 40.0).at(x, y));
        }),
        ("leaving", |rt| rt.pointer_move(1.0, 1.0)),
    ];
    for (what, dismiss) in dismissals {
        let mut rt = general();
        rest_on_attach(&mut rt);
        assert!(tooltip(&rt).is_some(), "{what}: shown first");
        dismiss(&mut rt);
        // A key nothing takes is drawn gone at the next frame's poll.
        rt.frame(FRAME_S);
        rt.frame(FRAME_S);
        assert!(tooltip(&rt).is_none(), "{what}: gone");
        rt.frame(HINT_DELAY_S * 2.0);
        rt.frame(FRAME_S);
        assert!(tooltip(&rt).is_none(), "{what}: not back");
    }
}

#[test]
fn keyboard_focus_never_opens_a_tooltip() {
    let mut rt = general();
    rt.update(|_, tx| tx.focus(ATTACH_KEY, true));
    rt.frame(FRAME_S);
    rt.frame(HINT_DELAY_S * 2.0);
    rt.frame(FRAME_S);
    assert!(tooltip(&rt).is_none());
}

#[test]
fn a_tooltip_whose_control_is_not_drawn_draws_nothing() {
    let mut rt = general();
    rt.update(|shell, tx| {
        shell.tooltip_hovered(Tip::said("gone-control", "Words", &[]), true, tx);
    });
    rt.frame(HINT_DELAY_S * 2.0);
    rt.frame(FRAME_S);
    assert!(rt.state.tooltips.shown().is_some(), "it would show");
    assert!(tooltip(&rt).is_none(), "but has nothing to hang from");
}

#[test]
fn a_tooltip_shows_and_goes_inside_a_dialog() {
    let mut rt = super::replying::conversation("");
    rt.poll = Some(Shell::poll);
    rt.key(KeyEvent {
        key: Key::Command('e'),
        mods: Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        },
    });
    // The picker grows from its pill.
    for _ in 0..30 {
        rt.frame(FRAME_S);
    }
    let section = rt
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .find(|key| key.starts_with("emoji-jump-"))
        .expect("the picker's sections");
    rest_on(&mut rt, &section);
    assert!(tooltip(&rt).is_some(), "shown over the picker");
    let (x, y) = middle(&rt, crate::emoji_picker::view::EMOJI_SEARCH_KEY);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME_S);
    rt.frame(FRAME_S);
    assert!(tooltip(&rt).is_none(), "a press in the picker ends it");
}

#[test]
fn a_bar_button_s_tooltip_hangs_from_its_own_message_s_bar() {
    let mut rt = super::replying::conversation("");
    rt.poll = Some(Shell::poll);
    let id = super::replying::message_id(4);
    let row = format!("message-{id}");
    let (x, y) = middle(&rt, &row);
    rt.pointer_move(x, y);
    for _ in 0..30 {
        rt.frame(FRAME_S);
    }
    for key in [
        crate::timeline::hover_bar::more_key(id),
        format!("bar-reply-{id}"),
    ] {
        rest_on(&mut rt, &key);
        let shown = tooltip(&rt).unwrap_or_else(|| panic!("{key}'s tooltip shows"));
        let [button_x, _, button_width, _] = element(&rt, &key).unwrap().rect;
        let [tip_x, _, tip_width, _] = shown.rect;
        let (button_middle, tip_middle) = (button_x + button_width / 2.0, tip_x + tip_width / 2.0);
        assert!(
            (button_middle - tip_middle).abs() < 1.0 || tip_x + tip_width > 999.0 - 8.0,
            "{key}: centred on its button {button_middle} (tooltip {tip_middle})"
        );
    }
}

#[test]
fn pressing_the_control_itself_ends_its_tooltip_for_good() {
    let mut rt = general();
    rest_on_attach(&mut rt);
    assert!(tooltip(&rt).is_some());
    let (x, y) = middle(&rt, ATTACH_KEY);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME_S);
    rt.frame(FRAME_S);
    assert!(tooltip(&rt).is_none(), "a press on it ends it");
    rt.frame(HINT_DELAY_S * 2.0);
    rt.frame(FRAME_S);
    assert!(
        tooltip(&rt).is_none(),
        "resting on after the press brings nothing back"
    );
}

#[test]
fn pressing_a_dialog_s_control_ends_its_tooltip() {
    let mut rt = super::replying::conversation("");
    rt.poll = Some(Shell::poll);
    rt.key(KeyEvent {
        key: Key::Command('e'),
        mods: Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        },
    });
    for _ in 0..30 {
        rt.frame(FRAME_S);
    }
    let section = rt
        .elements()
        .into_iter()
        .filter_map(|element| element.key)
        .filter(|key| key.starts_with("emoji-jump-"))
        .nth(1)
        .expect("the picker's sections");
    rest_on(&mut rt, &section);
    assert!(tooltip(&rt).is_some());
    let (x, y) = middle(&rt, &section);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME_S);
    rt.frame(FRAME_S);
    assert!(
        tooltip(&rt).is_none(),
        "a press on it ends it, inside the dialog too"
    );
}
