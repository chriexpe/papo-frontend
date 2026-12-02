//! A synthetic participant for testing the desktop's calls by hand: signs in to a server as one
//! account, joins one call channel with papo-call's synthetic camera and a steady tone, and stays
//! until Ctrl+C, then leaves. It receives every camera the server announces, as a viewer would,
//! so a camera with nobody else in the call still has someone receiving it. Nothing here is a
//! proof: it only gives the desktop someone to see and someone to be seen by.
//!
//! - `PAPO_CALL_PROOF_ADDRESS`: the server (`https://…`, or a loopback `http://…`).
//! - `PAPO_CALL_PEER`: the call channel's id.
//! - `PAPO_PEER_USERNAME` and `PAPO_PROOF_PASSWORD`: the account (never logged).
//! - `PAPO_PEER_REGISTER=1`: register the account first (a disposable local backend).
//! - `PAPO_PEER_CAMERA=off`: join without the camera; any other value, or none, turns it on.

use std::collections::HashSet;

use papo_sdk::{Uuid, VideoKind};

use crate::endpoint::{Endpoint, SYNTHETIC_HD};
use crate::{Result, login_at};

/// The peer's tone, apart from the proofs' 440/520/760 Hz.
const TONE_HZ: f64 = 330.0;

pub(super) async fn run(address: &str) -> Result {
    let channel = std::env::var("PAPO_CALL_PEER")?;
    let username = std::env::var("PAPO_PEER_USERNAME")?;
    let password = std::env::var("PAPO_PROOF_PASSWORD")?;
    let register = std::env::var_os("PAPO_PEER_REGISTER").is_some_and(|value| value == "1");
    let camera = std::env::var_os("PAPO_PEER_CAMERA").is_none_or(|value| value != "off");
    let rest = login_at(address, &username, &password, register).await?;
    let mut peer = Endpoint::join(&rest, &channel, TONE_HZ, SYNTHETIC_HD).await?;
    while !peer.connected {
        peer.step().await?;
    }
    peer.mute(false).await?;
    if camera {
        peer.camera_on().await?;
    }
    eprintln!("peer: in the call; Ctrl+C leaves");
    let mut watching = HashSet::new();
    loop {
        tokio::select! {
            result = peer.step() => result?,
            _ = tokio::signal::ctrl_c() => break,
        }
        let announced: Vec<Uuid> = peer
            .cameras_on
            .iter()
            .filter(|(user, on)| **on && Some(**user) != peer.me() && !watching.contains(*user))
            .map(|(user, _)| *user)
            .collect();
        for user in announced {
            peer.interest(user, VideoKind::Camera, true).await?;
            watching.insert(user);
        }
    }
    peer.leave().await?;
    eprintln!("peer: left");
    Ok(())
}
