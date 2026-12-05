//! The rows that act rather than set (`docs/design.md` §8, Rows): a
//! destructive row ("Asks inside the row": its title in `danger`; pressed,
//! the row turns into its question with Cancel and the action in red;
//! confirmed, it waits while the action runs), and a list item's Remove.
//!
//! Owns those rows' buttons and what their presses ask for; the shell
//! carries them out (`Shell::settings_ask`, `settings_cancel_ask`,
//! `settings_action`, `settings_untrust`).

use rune::{El, col, el, row, text};

use super::RowId;
use super::chip::{Tone, chip, idle_chip};
use super::controls::pressable;
use super::rows::{Kind, PersonButton, Row};
use crate::design::settings::{ROW_INSET_PT, ROW_MIN_HEIGHT, ROW_PADDING};
use crate::design::{Look, SPACE_LG, TYPE_BODY_MEDIUM, TYPE_CAPTION};
use crate::shell::Shell;
use crate::strings;

/// The row: its title and summary, or, while it asks, its question with
/// Cancel and the confirmation.
pub(super) fn destructive(setting: Row, look: &Look) -> El {
    let Row {
        id,
        title,
        sub,
        kind,
    } = setting;
    let Kind::Destructive {
        question,
        confirm,
        asking,
        busy,
    } = kind
    else {
        return el();
    };
    let line = row()
        .key(id.key())
        .w_full()
        .min_h(look.space(ROW_MIN_HEIGHT))
        .py(look.space(ROW_PADDING))
        .px(ROW_INSET_PT)
        .gap(look.space(SPACE_LG))
        .center_y();
    if asking || busy {
        return line
            .role("group")
            .label(question.clone())
            .busy(busy)
            .child(
                text(question)
                    .grow(1.0)
                    .min_w(0.0)
                    .font(look.font(TYPE_BODY_MEDIUM))
                    .color(look.palette.text_primary)
                    .wrap_anywhere(),
            )
            .child(chip(
                format!("{}-cancel", id.key()),
                strings::button_cancel(),
                strings::button_cancel(),
                Tone::Plain,
                move |shell: &mut Shell, _tx| shell.settings_cancel_ask(),
                look,
            ))
            .child(chip(
                format!("{}-confirm", id.key()),
                &confirm,
                &confirm,
                Tone::Danger,
                move |shell: &mut Shell, tx| shell.settings_action(id, tx),
                look,
            ));
    }
    let mut words = col().grow(1.0).min_w(0.0).child(
        text(title.clone())
            .font(look.font(TYPE_BODY_MEDIUM))
            .color(look.palette.danger)
            .wrap_anywhere(),
    );
    if let Some(sub) = &sub {
        words = words.child(
            text(sub.clone())
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_muted)
                .wrap_anywhere(),
        );
    }
    let spoken = match &sub {
        Some(sub) => format!("{title}, {sub}"),
        None => title,
    };
    pressable(line, look)
        .role("button")
        .label(spoken)
        .on_press_tx(move |shell: &mut Shell, tx| shell.settings_ask(id, tx))
        .child(words)
}

/// A person's row (name and @username) or a custom emoji's (its image, then `:name:`), and its
/// button; a button that asks first (Ban, Delete) turns the row into its question with Cancel
/// and the action in red, then waits.
pub(super) fn person(setting: Row, look: &Look) -> El {
    let Row {
        id,
        title,
        sub,
        kind,
    } = setting;
    let Kind::Person(button) = kind else {
        return el();
    };
    let line = row()
        .key(id.key())
        .w_full()
        .min_h(look.space(ROW_MIN_HEIGHT))
        .py(look.space(ROW_PADDING))
        .px(ROW_INSET_PT)
        .gap(look.space(SPACE_LG))
        .center_y();
    if let Some(question) = button
        .question
        .clone()
        .filter(|_| button.asking || button.busy)
    {
        return asking(line, id, question, &button, look);
    }
    let mut words = col().grow(1.0).min_w(0.0).child(
        text(title.clone())
            .font(look.font(TYPE_BODY_MEDIUM))
            .color(look.palette.text_primary)
            .wrap_anywhere(),
    );
    if let Some(sub) = &sub {
        words = words.child(
            text(sub.clone())
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_muted)
                .wrap_anywhere(),
        );
    }
    let asks = button.question.is_some();
    let tone = if asks { Tone::Danger } else { Tone::Plain };
    let key = format!("{}-button", id.key());
    // Another call runs: the button waits, dimmed, rather than drop the press.
    let press = if button.usable {
        chip(
            key,
            &button.label,
            &button.spoken,
            tone,
            move |shell: &mut Shell, tx| {
                if asks {
                    shell.settings_ask(id, tx);
                } else {
                    shell.settings_action(id, tx);
                }
            },
            look,
        )
    } else {
        idle_chip(key, &button.label, &button.spoken, tone, look)
    };
    line.role("group").label(title).child(words).child(press)
}

/// A row asking its `question`, with Cancel and `button`'s action in red; it waits while that
/// runs.
fn asking(line: El, id: RowId, question: String, button: &PersonButton, look: &Look) -> El {
    line.role("group")
        .label(question.clone())
        .busy(button.busy)
        .child(
            text(question)
                .grow(1.0)
                .min_w(0.0)
                .font(look.font(TYPE_BODY_MEDIUM))
                .color(look.palette.text_primary)
                .wrap_anywhere(),
        )
        .child(chip(
            format!("{}-cancel", id.key()),
            strings::button_cancel(),
            strings::button_cancel(),
            Tone::Plain,
            move |shell: &mut Shell, _tx| shell.settings_cancel_ask(),
            look,
        ))
        .child(chip(
            format!("{}-confirm", id.key()),
            &button.label,
            &button.spoken,
            Tone::Danger,
            move |shell: &mut Shell, tx| shell.settings_action(id, tx),
            look,
        ))
}

/// A value to copy (a new webhook's address or token): its title, the value whole (it wraps) or
/// dots while a secret is hidden, its note, then Reveal or Hide for a secret, and Copy, which
/// puts the value on the clipboard either way.
pub(super) fn copyable(setting: Row, look: &Look) -> El {
    let Row {
        id,
        title,
        sub,
        kind,
    } = setting;
    let Kind::Copyable(value) = kind else {
        return el();
    };
    let mut words = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(title.clone())
                .font(look.font(TYPE_BODY_MEDIUM))
                .color(look.palette.text_primary)
                .wrap_anywhere(),
        )
        .child(
            text(value.shown)
                .font(look.font(crate::design::TYPE_CODE))
                .color(look.palette.text_secondary)
                .wrap_anywhere(),
        );
    if let Some(sub) = &sub {
        words = words.child(
            text(sub.clone())
                .font(look.font(TYPE_CAPTION))
                .color(look.palette.text_muted)
                .wrap_anywhere(),
        );
    }
    let what = title.to_lowercase();
    let reveal = value.revealed.map(|revealed| {
        let (word, spoken) = if revealed {
            (strings::server_hide(), strings::server_hide_spoken(&what))
        } else {
            (
                strings::server_reveal(),
                strings::server_reveal_spoken(&what),
            )
        };
        chip(
            format!("{}-reveal", id.key()),
            word,
            &spoken,
            Tone::Plain,
            |shell: &mut Shell, _tx| shell.toggle_webhook_token(),
            look,
        )
    });
    row()
        .key(id.key())
        .w_full()
        .min_h(look.space(ROW_MIN_HEIGHT))
        .py(look.space(ROW_PADDING))
        .px(ROW_INSET_PT)
        .gap(look.space(SPACE_LG))
        .center_y()
        .role("group")
        .label(title.clone())
        .child(words)
        .children(reveal)
        .child(chip(
            format!("{}-copy", id.key()),
            strings::server_copy(),
            &strings::server_copy_spoken(&what),
            Tone::Plain,
            move |shell: &mut Shell, tx| shell.settings_copy(id, tx),
            look,
        ))
}

/// A trusted domain's Remove.
pub(super) fn remove_button(id: RowId, host: &str, look: &Look) -> El {
    let host = host.to_owned();
    chip(
        format!("{}-remove", id.key()),
        strings::settings_trusted_remove(),
        &strings::settings_trusted_remove_spoken(&host),
        Tone::Plain,
        move |shell: &mut Shell, tx| shell.settings_untrust(&host, tx),
        look,
    )
}

/// A player site's Clear data (while it has data) and Remove (while it is allowed), each at
/// once.
pub(super) fn site_buttons(id: RowId, site: super::rows::SiteRow, look: &Look) -> El {
    let super::rows::SiteRow {
        provider,
        clear,
        remove,
    } = site;
    let mut buttons = row().gap(look.space(crate::design::SPACE_SM));
    if clear {
        buttons = buttons.child(chip(
            format!("{}-clear", id.key()),
            strings::settings_players_clear(),
            &strings::settings_players_clear_spoken(provider.name()),
            Tone::Plain,
            move |shell: &mut Shell, tx| shell.settings_players_clear(provider, tx),
            look,
        ));
    }
    if remove {
        buttons = buttons.child(chip(
            format!("{}-remove", id.key()),
            strings::settings_trusted_remove(),
            &strings::settings_players_remove_spoken(provider.name()),
            Tone::Plain,
            move |shell: &mut Shell, tx| shell.settings_players_remove(provider, tx),
            look,
        ));
    }
    buttons
}

/// A blocked person's Unblock, at once (§8: undone the same way).
pub(super) fn unblock_button(id: RowId, user: papo_sdk::Uuid, name: &str, look: &Look) -> El {
    chip(
        format!("{}-unblock", id.key()),
        strings::card_unblock(),
        &strings::direct_unblock(name),
        Tone::Plain,
        move |shell: &mut Shell, tx| shell.settings_unblock(user, tx),
        look,
    )
}
