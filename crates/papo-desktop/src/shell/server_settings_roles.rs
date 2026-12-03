//! What Roles' and People and moderation's rows do (`docs/design.md` §8): a role's permission
//! switches, its colour (a swatch, the disc, or typed), giving or taking a role, banning and
//! letting back. Each is one SDK call (`server_settings_send`). A role's change names only
//! what changes; the rest of the role is read when it is sent, as the backend replaces a role
//! whole.
//!
//! The disc's colour shows from its draft while it moves and until its save answers. One call
//! at a time: a colour changed while a call runs waits in the draft and is sent when that call
//! answers, so the newest one is saved.
//!
//! Owns the transitions; the rows are `settings::rows::server_roles`' and `server_people`'.

use papo_sdk::Uuid;
use rune::{Drag, Phase, TextEdit};

use super::Shell;
use crate::design::BackgroundColour;
use crate::settings::colour_field::{colour_at_point, dragged_from};
use crate::settings::role_colour::{fitted, hex_of};
use crate::settings::scope::{RoleChange, RolesTarget};
use crate::settings::{RowId, ServerTarget};

/// `change` to `role`, as sent.
fn role_change(role: Uuid, change: RoleChange) -> ServerTarget {
    ServerTarget::Roles(RolesTarget::Update { role, change })
}

impl Shell {
    /// A role's permission switch flipped: at once, its other permissions as they are.
    pub(super) fn role_switch(&mut self, row: RowId, on: bool) -> bool {
        let RowId::RolePermission(role, perm) = row else {
            return false;
        };
        self.server_send(row, role_change(role, RoleChange::Permission(perm, on)));
        true
    }

    /// A colour swatch pressed: the role takes it (none: no colour).
    pub(crate) fn role_colour_pick(&mut self, role: Uuid, colour: Option<&str>) {
        let change = RoleChange::Colour(colour.map(str::to_owned));
        self.server_send(RowId::RoleColour(role), role_change(role, change));
    }

    /// The disc's colour moved by the arrow keys: saved at once.
    pub(crate) fn role_colour_set(&mut self, role: Uuid, colour: BackgroundColour) {
        let colour = fitted(colour);
        if let Some(panel) = self.settings.as_mut() {
            panel.role_colour.draft = Some((role, colour));
        }
        self.role_colour_save(role, colour);
    }

    /// The role's dot on the disc dragged: drawn as it moves, saved when it lets go.
    pub(crate) fn role_colour_drag(&mut self, role: Uuid, now: BackgroundColour, drag: &mut Drag) {
        let Some(panel) = self.settings.as_mut() else {
            return;
        };
        if drag.phase == Phase::Down {
            panel.role_colour.origin = Some(now);
            panel.role_colour.draft = Some((role, now));
            return;
        }
        let origin = panel.role_colour.origin.unwrap_or(now);
        let colour = dragged_from(origin, (drag.dx, drag.dy));
        self.role_colour_dragged(role, colour, drag);
    }

    /// A press or drag on the disc's field, away from the dot: the dot goes there.
    pub(crate) fn role_field_drag(&mut self, role: Uuid, drag: &mut Drag) {
        let colour = colour_at_point((drag.x, drag.y), (drag.w / 2.0, drag.h / 2.0));
        // Marks the drag as running: an answer meanwhile leaves the draft alone.
        if let Some(panel) = self.settings.as_mut()
            && drag.phase == Phase::Down
        {
            panel.role_colour.origin = Some(colour);
        }
        self.role_colour_dragged(role, colour, drag);
    }

    /// The draft follows the drag, held to what a screen shows; letting go saves it, and a
    /// cancelled drag drops it.
    fn role_colour_dragged(&mut self, role: Uuid, colour: BackgroundColour, drag: &Drag) {
        let Some(panel) = self.settings.as_mut() else {
            return;
        };
        if drag.phase == Phase::Up && drag.cancelled() {
            panel.role_colour.draft = None;
            panel.role_colour.origin = None;
            return;
        }
        let colour = fitted(colour);
        panel.role_colour.draft = Some((role, colour));
        if drag.phase == Phase::Up {
            panel.role_colour.origin = None;
            self.role_colour_save(role, colour);
        }
    }

    /// The disc's colour saved as `#RRGGBB`, or queued while another call runs.
    fn role_colour_save(&mut self, role: Uuid, colour: BackgroundColour) {
        if let Some(panel) = self
            .settings
            .as_mut()
            .filter(|panel| panel.waiting.is_some())
        {
            panel.role_colour.draft = Some((role, colour));
            panel.role_colour.queued = true;
            return;
        }
        let change = RoleChange::Colour(Some(hex_of(colour)));
        self.server_send(RowId::RoleColourDisc(role), role_change(role, change));
    }

    /// Any call answered (`target`): a colour queued meanwhile is sent now. A role update's
    /// answer otherwise lets the draft give way to the colour saved (or kept, when the save
    /// failed), unless the dot is being dragged.
    pub(super) fn role_colour_answered(&mut self, target: &ServerTarget) {
        let Some(panel) = self.settings.as_mut() else {
            return;
        };
        let queued = std::mem::take(&mut panel.role_colour.queued);
        if let Some((role, colour)) = panel.role_colour.draft.filter(|_| queued) {
            self.role_colour_save(role, colour);
            return;
        }
        let updated = matches!(target, ServerTarget::Roles(RolesTarget::Update { .. }));
        if updated && panel.role_colour.origin.is_none() {
            panel.role_colour.draft = None;
        }
    }

    /// The people search's text, as its field edits it; a spare when the panel closed under
    /// the edit (as the panel's own search does).
    pub(crate) fn server_people_search_mut(&mut self) -> &mut TextEdit {
        let Shell {
            settings,
            search_spare,
            ..
        } = self;
        settings.as_mut().map_or_else(
            || {
                *search_spare = TextEdit::new("");
                search_spare
            },
            |panel| &mut panel.people_search,
        )
    }

    /// A person's button, or Delete role's confirmation; returns whether it was one of theirs.
    pub(super) fn role_action(&mut self, row: RowId) -> bool {
        let target = match row {
            RowId::RoleAdd(role, user) => RolesTarget::Assign {
                role,
                user,
                on: true,
            },
            RowId::RoleRemove(role, user) => RolesTarget::Assign {
                role,
                user,
                on: false,
            },
            RowId::Ban(user) => RolesTarget::Ban { user, banned: true },
            RowId::Unban(user) => RolesTarget::Ban {
                user,
                banned: false,
            },
            RowId::DeleteRole(role) => RolesTarget::Delete(role),
            _ => return false,
        };
        self.server_send(row, ServerTarget::Roles(target));
        true
    }

    /// A role's name or colour code saved from its field; returns whether `row` was one.
    pub(super) fn role_text_target(row: RowId, text: String) -> Option<ServerTarget> {
        match row {
            RowId::CreateRole => Some(ServerTarget::Roles(RolesTarget::Create(text))),
            RowId::RoleName(role) => Some(role_change(role, RoleChange::Name(text))),
            // Already a colour or empty (`server_text_saved` checked it): empty is no colour.
            RowId::RoleColourHex(role) => {
                let colour = (!text.is_empty()).then_some(text);
                Some(role_change(role, RoleChange::Colour(colour)))
            }
            _ => None,
        }
    }
}
