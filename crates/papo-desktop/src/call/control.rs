//! Runs the call's presses on the SDK runtime, one at a time in the order made: a Join (the
//! client's call moved with `switch_call`, which also covers a Join on the same account), and
//! the controls of a call under way, each acting only on the account and attempt the press saw.
//!
//! Owns the order and the fence, not the call: a Join on its way is given up by dropping its
//! future (the SDK then leaves a call it had already started), one whose switch already finished
//! by leaving the call it started, and a control whose call is no longer the client's does
//! nothing. What a Join's answer means is the shell's (`call`).

use std::future::Future;
use std::pin::Pin;

use papo_sdk::{AccountId, CallAttemptId, CallError, CallHandle, CallSettings, ClientHandle, Uuid};
use tokio::sync::mpsc;

use super::Control;
use crate::sdk_bridge::Updates;

/// A press for the call, in the order made.
#[derive(Debug)]
pub(crate) enum Command {
    /// Join `channel` on `account`; answered with `join`'s number.
    Join {
        join: u64,
        account: AccountId,
        channel: Uuid,
        settings: CallSettings,
    },
    /// Give up Join number `join`.
    CancelJoin { join: u64 },
    /// A control for the call `account` and `attempt` were on screen for.
    Control {
        account: AccountId,
        attempt: CallAttemptId,
        control: Control,
    },
}

/// Applies a Join's answer on the UI thread; returns whether the view changed.
pub(crate) type Answered<S> = fn(&mut S, u64, Result<CallAttemptId, CallError>) -> bool;

/// A Join on its way: its number and the switch.
type Pending = (
    u64,
    Pin<Box<dyn Future<Output = Result<CallHandle, CallError>> + Send>>,
);

/// Runs `commands` until the shell drops their sender or the client closes.
pub(crate) async fn run<S: 'static>(
    client: ClientHandle,
    updates: Updates<S>,
    mut commands: mpsc::UnboundedReceiver<Command>,
    answered: Answered<S>,
) {
    let mut pending: Option<Pending> = None;
    // The last Join whose switch finished here: a cancel that comes after it leaves its call.
    let mut finished: Option<(u64, AccountId, CallAttemptId)> = None;
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                None => return,
                Some(Command::Join { join, account, channel, settings }) => {
                    // A newer Join replaces the one on its way; dropping it gives that one up.
                    let switch = client.clone();
                    pending = Some((
                        join,
                        Box::pin(async move {
                            switch.switch_call(account, channel, settings).await
                        }),
                    ));
                }
                Some(Command::CancelJoin { join }) => {
                    if pending.as_ref().is_some_and(|(on_its_way, _)| *on_its_way == join) {
                        pending = None;
                    } else if let Some((_, account, attempt)) =
                        finished.filter(|(answered, _, _)| *answered == join)
                    {
                        apply(&client, account, attempt, Control::Leave);
                    }
                }
                Some(Command::Control { account, attempt, control }) => {
                    apply(&client, account, attempt, control);
                }
            },
            result = async {
                match pending.as_mut() {
                    Some((_, switch)) => switch.await,
                    None => std::future::pending().await,
                }
            } => {
                let Some((join, _)) = pending.take() else {
                    continue;
                };
                if let Err(error) = &result {
                    log::info!("a call couldn't be joined: {error}");
                }
                if let Ok(handle) = &result {
                    finished = Some((join, handle.account(), handle.attempt()));
                }
                let attempt = result.map(|handle| handle.attempt());
                updates.send(move |state| answered(state, join, attempt));
            }
        }
    }
}

/// Applies `control` to the client's call if it is still `account`'s `attempt`.
fn apply(client: &ClientHandle, account: AccountId, attempt: CallAttemptId, control: Control) {
    let Some((holder, handle)) = client.active_call() else {
        return;
    };
    if holder != account || handle.attempt() != attempt {
        log::debug!("a call control for an earlier call was dropped");
        return;
    }
    let done = match control {
        Control::Mute(muted) => handle.set_muted(muted),
        Control::SoundOff(off) => handle.set_sound_off(off),
        Control::Leave => {
            handle.leave();
            Ok(())
        }
        Control::Playback { target, playback } => {
            handle.set_playback(target, playback.gain_percent, playback.muted)
        }
        Control::InputVolume(percent) => handle.set_input_volume(percent),
        Control::OutputVolume(percent) => handle.set_output_volume(percent),
        Control::Processing(processing) => handle
            .set_echo_cancellation(processing.echo_cancellation)
            .and_then(|()| handle.set_noise_suppression(processing.noise_suppression)),
        Control::DevicesChanged => handle.devices_changed(),
    };
    if let Err(error) = done {
        log::debug!("a call control did nothing: {error}");
    }
}
