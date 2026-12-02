//! What the server hears this peer publishes. The server tells a new sending line's camera from
//! its screen by the intents it holds when the offer arrives (`voice_camera`,
//! `screen_share_start`, `screen_share_stop`), so each intent is told just ahead of the offer
//! that changes what is sent, never when the person presses a control: an intent told earlier
//! would class lines of an offer made for another reason, and one the engine never publishes
//! (a camera that failed before its first frame) would never need taking back.

use papo_api::gateway::Command;

use super::{
    coordinator::{CoordinatorState, SessionCalls, SideEffects},
    fifo::QueuedVoiceCommand,
};

/// What a local offer publishes: the server tells the camera from the screen by these, so it
/// hears them (`voice_camera`, `screen_share_start`/`screen_share_stop`) before the offer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Publishing {
    /// The offer sends the camera.
    pub camera: bool,
    /// The offer sends a shared screen.
    pub screen: bool,
}

impl SessionCalls {
    /// Sends the local offer `sdp`, preceded by what of `publishing` the server hasn't heard.
    /// Nothing is sent once the attempt has ended.
    pub(crate) fn send_offer_locked(
        &self,
        guard: &mut CoordinatorState,
        sdp: String,
        publishing: Publishing,
        effects: &mut SideEffects,
    ) {
        let Some(active) = guard.active.as_mut() else {
            return;
        };
        let channel_id = active.channel.to_string();
        let heard = std::mem::replace(&mut active.heard, publishing);
        let mut commands = Vec::new();
        if heard.camera != publishing.camera {
            commands.push(Command::VoiceCamera {
                channel_id: channel_id.clone(),
                on: publishing.camera,
            });
        }
        if heard.screen != publishing.screen {
            commands.push(if publishing.screen {
                Command::ScreenShareStart {
                    channel_id: channel_id.clone(),
                }
            } else {
                Command::ScreenShareStop {
                    channel_id: channel_id.clone(),
                }
            });
        }
        commands.push(Command::VoiceOffer { channel_id, sdp });
        let (generation, attempt) = (active.generation, active.attempt);
        for command in commands {
            let item = QueuedVoiceCommand {
                generation,
                attempt,
                command,
                allow_after_end: false,
            };
            if !self.enqueue_wire_locked(guard, item, effects) {
                return;
            }
        }
    }
}
