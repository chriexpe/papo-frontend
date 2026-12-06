//! The first run's Appearance step as the window draws it (`docs/design.md` §7): the panel the
//! step owns, shown as a column on its Appearance page, beside the showroom in the look being
//! chosen. The layout is `first_run::view`'s; the step's state is `shell/first_run.rs`'s.

use rune::{Cx, El, el};

use super::Shell;
use crate::design::Look;
use crate::first_run::{Room, Step};

/// The first run's Appearance step: the Appearance page in a column (the panel the step owns)
/// beside the showroom.
pub(super) fn view(shell: &Shell, look: &Look, cx: &Cx<Shell>) -> El {
    let column = shell.settings.as_ref().map_or_else(el, |panel| {
        let diagnostics = shell.diagnostics_facts();
        let view = crate::settings::view::PanelView {
            panel,
            saved: shell.appearance.appearance(),
            conversations: shell.conversations.settings(),
            general: shell.general.settings(),
            trusted: shell.content.trusted.hosts(),
            players: shell.players.settings.settings(),
            sites_with_data: &shell.players.sites_with_data,
            diagnostics: &diagnostics,
            account: None,
            system_dark: cx.system_dark(),
            system_font_known: shell.system_font.is_some(),
            reduced_motion: cx.system_reduced_motion(),
            grain: shell
                .grain
                .as_ref()
                .map(|tiles| tiles.pixels(look.theme().is_dark())),
            pictures: None,
            system: crate::settings::rows::SystemFacts {
                tray_shown: shell.tray_shown(),
                start_at_login: shell.start_at_login(),
                at_login_note: shell.start_at_login_note(),
            },
            voice: shell.voice_facts(),
            server: None,
        };
        crate::settings::view::first_run_column(&view, look)
    });
    // The showroom steps back as the window narrows.
    let room = shell.first_run_room();
    let showroom = match (
        shell.showroom.as_ref(),
        shell.showroom_entry.as_ref(),
        shell.first_run_step(),
    ) {
        (Some(showroom), Some(server), Step::Appearance { channel }) if room != Room::None => {
            let style = shell.sample_style(look, cx.system_reduced_motion());
            Some(crate::first_run::showroom_shell::view(
                showroom,
                server,
                channel,
                shell.showroom_icon.as_ref(),
                room == Room::Full,
                &style,
                look,
            ))
        }
        _ => None,
    };
    crate::first_run::view::appearance_step(column, showroom, look)
}
