//! Your microphone on the stage: its ring follows what push to talk sends.

use papo_sdk::{CallPhase, InputMode, LocalAudio, MicTransmission};
use papo_sdk_ui::ClientCall;

use super::YourMic;
use crate::call::fixtures::{active, channel, me};

#[test]
fn the_microphone_wears_the_ring_only_while_push_to_talk_sends_it() {
    let ClientCall::Active(mut call) = active(
        me(),
        1,
        channel(1),
        CallPhase::Connected,
        LocalAudio::Live,
        &[2],
        &[],
    ) else {
        panic!("an active call");
    };
    call.mic_transmission = MicTransmission::Sending;
    assert!(
        !YourMic::of(&call).pushing,
        "voice activity sends whenever it's on"
    );
    call.settings.input.mode = InputMode::PushToTalk;
    assert!(YourMic::of(&call).pushing);
    call.mic_transmission = MicTransmission::Waiting;
    assert!(!YourMic::of(&call).pushing);
}
