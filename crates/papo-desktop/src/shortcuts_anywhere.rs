//! Shortcuts anywhere (`docs/design.md` §17.9, §17.10): what Papo's registration with the
//! desktop's `GlobalShortcuts` portal (`global_shortcuts`) is, and what each of its signals
//! does. Pure: the shell runs the registration and carries the outcomes out
//! (`shell/shortcuts_anywhere.rs`).
//!
//! One registration at a time, numbered: a signal from an earlier one (a session the desktop
//! closed, replaced since) does nothing. Push to talk's shortcut holds push to talk as a source
//! of its own, numbered by the registration, so a new registration never inherits a hold and a
//! release from an old one holds nothing. It holds from `Activated` to `Deactivated`; the window
//! losing the keyboard never lets it go (the key is the desktop's, wherever the focus is), but
//! the registration ending, the keys changing or the mode changing loses it at once.
//!
//! Where the desktop has push to talk bound, its shortcut is push to talk's only path: Papo's own
//! key (`call_keys`) waits. The microphone's and the sound's shortcuts work the call's buttons;
//! Papo's own Ctrl+⇧M and Ctrl+⇧H stay too. Whether a desktop keeps a key it binds from the
//! focused window, so one press never works both, is not verified on any desktop yet.

use papo_sdk::PushToTalkSource;

use crate::call::PushToTalkInput;
use crate::global_shortcuts::{Shortcut, Signal, Triggers};

/// The sources push to talk's shortcut holds as, apart from `call_keys`' (which count from 0).
const SOURCES: u64 = 1 << 63;

/// Whether the desktop has the portal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Portal {
    /// Not asked yet.
    #[default]
    Unknown,
    /// No `GlobalShortcuts` portal: Papo's keys work only while it has the focus.
    Absent,
    /// The portal is here.
    Present,
}

/// What a signal calls for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Does {
    Nothing,
    /// Push to talk's shortcut.
    PushToTalk(PushToTalkInput),
    /// The microphone's shortcut: as the call's microphone button.
    Microphone,
    /// The sound's shortcut: as the call's sound button.
    Sound,
}

/// Whether push to talk's global shortcut is held or has a pending release delay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Hold {
    /// No active hold or uncancelled release on this registration.
    #[default]
    Idle,
    /// `Activated` was sent; waiting for `Deactivated`.
    Held,
    /// `Deactivated` was sent; the SDK's release delay may still be running.
    Releasing,
}

/// The registration's state.
#[derive(Debug, Default)]
pub(crate) struct ShortcutsAnywhere {
    portal: Portal,
    /// The registration's number: each new one counts up.
    registration: u64,
    /// The registration answered and runs.
    running: bool,
    /// Whether the running portal supports `ConfigureShortcuts` (v2+).
    configurable: bool,
    triggers: Triggers,
    hold: Hold,
}

impl ShortcutsAnywhere {
    /// Whether the desktop has the portal.
    pub(crate) fn portal(&self) -> Portal {
        self.portal
    }

    /// The portal was looked for.
    pub(crate) fn probed(&mut self, present: bool) {
        self.portal = if present {
            Portal::Present
        } else {
            Portal::Absent
        };
    }

    /// A registration starts; its number, which its outcomes carry.
    pub(crate) fn starts(&mut self) -> (u64, Option<PushToTalkInput>) {
        let lost = self.lost();
        self.registration += 1;
        self.running = false;
        self.configurable = false;
        self.triggers = Triggers::default();
        (self.registration, lost)
    }

    /// Registration `registration` runs, with the desktop's keys. Returns whether it is the
    /// current one.
    pub(crate) fn ready(
        &mut self,
        registration: u64,
        triggers: Triggers,
        configurable: bool,
    ) -> bool {
        if registration != self.registration {
            return false;
        }
        self.running = true;
        self.configurable = configurable;
        self.portal = Portal::Present;
        self.triggers = triggers;
        true
    }

    /// Registration `registration` couldn't be made (the portal failed, or the person declined).
    pub(crate) fn refused(&mut self, registration: u64) {
        if registration == self.registration {
            self.running = false;
            self.configurable = false;
        }
    }

    /// The current registration's number.
    pub(crate) fn registration(&self) -> u64 {
        self.registration
    }

    /// Whether a registration runs.
    pub(crate) fn running(&self) -> bool {
        self.running
    }

    /// Whether the running registration supports `ConfigureShortcuts` in place (portal v2+).
    pub(crate) fn configurable(&self) -> bool {
        self.running && self.configurable
    }

    /// The key the desktop has for `shortcut`, as it describes it.
    pub(crate) fn trigger(&self, shortcut: Shortcut) -> Option<&str> {
        self.running.then(|| self.triggers.of(shortcut)).flatten()
    }

    /// Whether the desktop's push to talk is bound: then it is push to talk's only path.
    pub(crate) fn push_to_talk_bound(&self) -> bool {
        self.trigger(Shortcut::PushToTalk).is_some()
    }

    /// `signal` from registration `registration`; `armed` says whether push to talk's press
    /// pushes to talk now (in a call, in push to talk), `in_call` whether there is a call.
    pub(crate) fn signal(
        &mut self,
        registration: u64,
        signal: Signal,
        armed: bool,
        in_call: bool,
    ) -> Does {
        if registration != self.registration || !self.running {
            return Does::Nothing;
        }
        match signal {
            Signal::Activated(Shortcut::PushToTalk) if armed && self.hold != Hold::Held => {
                self.hold = Hold::Held;
                Does::PushToTalk(PushToTalkInput::Pressed(self.source()))
            }
            Signal::Deactivated(Shortcut::PushToTalk) if self.hold == Hold::Held => {
                self.hold = Hold::Releasing;
                Does::PushToTalk(PushToTalkInput::Released(self.source()))
            }
            Signal::Activated(Shortcut::Microphone) if in_call => Does::Microphone,
            Signal::Activated(Shortcut::Sound) if in_call => Does::Sound,
            Signal::Changed(triggers) => {
                let moved =
                    triggers.of(Shortcut::PushToTalk) != self.triggers.of(Shortcut::PushToTalk);
                self.triggers = triggers;
                // Its key changed: a held one or its release delay ends immediately.
                match moved.then(|| self.lost()).flatten() {
                    Some(lost) => Does::PushToTalk(lost),
                    None => Does::Nothing,
                }
            }
            Signal::Closed => {
                self.running = false;
                self.configurable = false;
                match self.lost() {
                    Some(lost) => Does::PushToTalk(lost),
                    None => Does::Nothing,
                }
            }
            _ => Does::Nothing,
        }
    }

    /// Push to talk's shortcut is lost (the mode changed, portal closed, or session replaced):
    /// any active hold or pending release delay ends now.
    pub(crate) fn lost(&mut self) -> Option<PushToTalkInput> {
        if self.hold == Hold::Idle {
            return None;
        }
        self.hold = Hold::Idle;
        Some(PushToTalkInput::Lost(self.source()))
    }

    /// The active call ended or switched to a new attempt: clear local hold tracking without
    /// cancelling the new attempt.
    pub(crate) fn call_changed(&mut self) {
        self.hold = Hold::Idle;
    }

    fn source(&self) -> PushToTalkSource {
        PushToTalkSource::from_raw(SOURCES | self.registration)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running() -> ShortcutsAnywhere {
        let mut anywhere = ShortcutsAnywhere::default();
        let (registration, _) = anywhere.starts();
        assert!(anywhere.ready(registration, Triggers::default(), true));
        anywhere
    }

    fn source(registration: u64) -> PushToTalkSource {
        PushToTalkSource::from_raw(SOURCES | registration)
    }

    #[test]
    fn push_to_talk_holds_from_activated_to_deactivated_and_repeats_send_nothing() {
        let mut anywhere = running();
        let press = Signal::Activated(Shortcut::PushToTalk);
        assert_eq!(
            anywhere.signal(1, press.clone(), true, true),
            Does::PushToTalk(PushToTalkInput::Pressed(source(1)))
        );
        assert_eq!(anywhere.signal(1, press, true, true), Does::Nothing);
        assert_eq!(
            anywhere.signal(1, Signal::Deactivated(Shortcut::PushToTalk), true, true),
            Does::PushToTalk(PushToTalkInput::Released(source(1)))
        );
        assert_eq!(
            anywhere.signal(1, Signal::Deactivated(Shortcut::PushToTalk), true, true),
            Does::Nothing,
            "a duplicate"
        );
    }

    #[test]
    fn outside_push_to_talk_the_shortcut_pushes_nothing_and_its_release_nothing_either() {
        let mut anywhere = running();
        assert_eq!(
            anywhere.signal(1, Signal::Activated(Shortcut::PushToTalk), false, true),
            Does::Nothing
        );
        assert_eq!(
            anywhere.signal(1, Signal::Deactivated(Shortcut::PushToTalk), false, true),
            Does::Nothing
        );
    }

    #[test]
    fn the_registration_ending_or_its_keys_changing_lose_a_held_shortcut_at_once() {
        let mut anywhere = running();
        anywhere.signal(1, Signal::Activated(Shortcut::PushToTalk), true, true);
        assert_eq!(
            anywhere.signal(1, Signal::Closed, true, true),
            Does::PushToTalk(PushToTalkInput::Lost(source(1)))
        );
        assert!(!anywhere.running());

        let mut anywhere = running();
        anywhere.signal(1, Signal::Activated(Shortcut::PushToTalk), true, true);
        let keys = Triggers::default().with(Shortcut::Microphone, "F13");
        assert_eq!(
            anywhere.signal(1, Signal::Changed(keys.clone()), true, true),
            Does::Nothing,
            "another shortcut's key changed"
        );
        let keys = keys.with(Shortcut::PushToTalk, "Meta+Space");
        assert_eq!(
            anywhere.signal(1, Signal::Changed(keys), true, true),
            Does::PushToTalk(PushToTalkInput::Lost(source(1)))
        );
        assert!(anywhere.push_to_talk_bound());
    }

    #[test]
    fn an_earlier_registration_s_signals_do_nothing_and_a_new_one_holds_anew() {
        let mut anywhere = running();
        anywhere.signal(1, Signal::Activated(Shortcut::PushToTalk), true, true);
        let (second, lost) = anywhere.starts();
        assert_eq!(lost, Some(PushToTalkInput::Lost(source(1))));
        anywhere.ready(second, Triggers::default(), true);
        assert_eq!(
            anywhere.signal(1, Signal::Deactivated(Shortcut::PushToTalk), true, true),
            Does::Nothing
        );
        assert!(
            !anywhere.ready(1, Triggers::default(), true),
            "a late answer"
        );
        assert_eq!(
            anywhere.signal(second, Signal::Activated(Shortcut::PushToTalk), true, true),
            Does::PushToTalk(PushToTalkInput::Pressed(source(2)))
        );
    }

    #[test]
    fn portal_closure_or_reconfiguration_during_release_delay_cancels_immediately() {
        let mut anywhere = running();
        assert_eq!(
            anywhere.signal(1, Signal::Activated(Shortcut::PushToTalk), true, true),
            Does::PushToTalk(PushToTalkInput::Pressed(source(1)))
        );
        assert_eq!(
            anywhere.signal(1, Signal::Deactivated(Shortcut::PushToTalk), true, true),
            Does::PushToTalk(PushToTalkInput::Released(source(1)))
        );
        // Portal closes during pending release delay: must still send Lost(source(1)).
        assert_eq!(
            anywhere.signal(1, Signal::Closed, true, true),
            Does::PushToTalk(PushToTalkInput::Lost(source(1)))
        );

        let mut anywhere = running();
        anywhere.signal(1, Signal::Activated(Shortcut::PushToTalk), true, true);
        anywhere.signal(1, Signal::Deactivated(Shortcut::PushToTalk), true, true);
        let keys = Triggers::default().with(Shortcut::PushToTalk, "Alt+F7");
        assert_eq!(
            anywhere.signal(1, Signal::Changed(keys), true, true),
            Does::PushToTalk(PushToTalkInput::Lost(source(1)))
        );

        // Session replacement during release delay also cancels immediately.
        let mut anywhere = running();
        anywhere.signal(1, Signal::Activated(Shortcut::PushToTalk), true, true);
        anywhere.signal(1, Signal::Deactivated(Shortcut::PushToTalk), true, true);
        let (_, lost) = anywhere.starts();
        assert_eq!(lost, Some(PushToTalkInput::Lost(source(1))));
    }

    #[test]
    fn the_microphone_and_the_sound_work_only_in_a_call() {
        let mut anywhere = running();
        assert_eq!(
            anywhere.signal(1, Signal::Activated(Shortcut::Microphone), false, true),
            Does::Microphone
        );
        assert_eq!(
            anywhere.signal(1, Signal::Activated(Shortcut::Sound), false, false),
            Does::Nothing
        );
        assert_eq!(
            anywhere.signal(1, Signal::Deactivated(Shortcut::Microphone), false, true),
            Does::Nothing,
            "a toggle works on its press"
        );
    }
}
