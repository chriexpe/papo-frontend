//! Deterministic representative wire fixtures for the generated production-boundary proof.

use std::sync::atomic::{AtomicU64, Ordering};

use papo_sdk_ui::sdk;
use papo_test_server::{HistorySeed, TestServer};

use crate::{error::FfiError, production_proof::FfiProofConfig};

pub(super) const CREATED_AT: &str = "2026-01-01T00:00:00.000000Z";
pub(super) const PASSWORD: &str = "Aabcdefghijklmnop!";
pub(super) const USERNAME: &str = "boundary-proof";

pub(super) struct Seed {
    pub channels: Vec<String>,
    pub messages: Vec<Vec<String>>,
    pub voice: String,
    pub author: String,
    pub sequence: AtomicU64,
}

pub(super) async fn seed(server: &TestServer, config: &FfiProofConfig) -> Result<Seed, FfiError> {
    let mut channels = Vec::new();
    for index in 0..config.channels {
        channels.push(
            server
                .create_channel(&format!("boundary-channel-{index:04}"))
                .await
                .map_err(failure)?
                .id
                .ok_or(FfiError::InvalidInput)?,
        );
    }
    for index in 0..config.members {
        server
            .set_profile(sdk::UserProfile {
                id: Some(member_id(index)),
                username: Some(format!("boundary-member-{index:05}")),
                created_at: Some(CREATED_AT.into()),
                ..sdk::UserProfile::default()
            })
            .await
            .map_err(failure)?;
    }
    let author = member_id(0);
    let mut messages = Vec::new();
    for (index, channel) in channels.iter().take(2).enumerate() {
        let mut values = HistorySeed {
            channel_id: channel.clone(),
            author_id: author.clone(),
            first_message_id: message_id(index as u64 * 100_000),
            count: config.messages_per_channel as usize,
            first_created_at: CREATED_AT.into(),
            timestamp_step_us: 1_000,
            equal_timestamp_count: 3,
        }
        .messages()
        .map_err(failure)?;
        for (ordinal, value) in values.iter_mut().enumerate() {
            value.content = Some(content(ordinal as u64));
        }
        let ids = values.iter().filter_map(|value| value.id.clone()).collect();
        server
            .seed_messages(channel, values)
            .await
            .map_err(failure)?;
        messages.push(ids);
    }
    let voice = server
        .create_voice_channel("boundary-voice")
        .await
        .map_err(failure)?
        .id
        .ok_or(FfiError::InvalidInput)?;
    Ok(Seed {
        channels,
        messages,
        voice,
        author,
        sequence: AtomicU64::new(1_000_000),
    })
}

impl Seed {
    /// Resolves a text channel by stable fixture creation order.
    ///
    /// # Errors
    /// Returns `InvalidInput` when the index does not name a seeded text channel.
    pub fn channel(&self, index: u32) -> Result<String, FfiError> {
        self.channels
            .get(index as usize)
            .cloned()
            .ok_or(FfiError::InvalidInput)
    }

    /// Reserves a unique backend edit timestamp after the original seeded rows.
    ///
    /// # Errors
    /// Returns `InvalidInput` when the fixture counter or representable timestamp is exhausted.
    pub fn edit_time(&self) -> Result<String, FfiError> {
        let sequence = self.reserve_sequence(1)?;
        timestamp(1_769_904_000_000_000, sequence)
    }

    /// Creates a bounded batch of ordinary wire messages without publishing them yet.
    ///
    /// # Errors
    /// Rejects an unknown channel, count outside 1..=10,000, or exhausted identity/timestamp space.
    pub fn publish(&self, channel: u32, count: u32) -> Result<Vec<sdk::Message>, FfiError> {
        if count == 0 || count > 10_000 {
            return Err(FfiError::InvalidInput);
        }
        let channel = self.channel(channel)?;
        let first = self.reserve_sequence(u64::from(count))?;
        (0..count)
            .map(|index| {
                let sequence = first + u64::from(index);
                Ok(sdk::Message {
                    id: Some(message_id(sequence)),
                    channel_id: Some(channel.clone()),
                    author_id: Some(self.author.clone()),
                    content: Some(content(sequence)),
                    created_at: Some(timestamp(1_767_225_600_000_000, sequence)?),
                    ..sdk::Message::default()
                })
            })
            .collect()
    }

    fn reserve_sequence(&self, count: u64) -> Result<u64, FfiError> {
        self.sequence
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
                next.checked_add(count)
            })
            .map_err(|_| FfiError::InvalidInput)
    }
}

fn timestamp(base_us: i64, sequence: u64) -> Result<String, FfiError> {
    let instant_us = i64::try_from(sequence)
        .ok()
        .and_then(|sequence| sequence.checked_mul(1_000))
        .and_then(|offset| base_us.checked_add(offset))
        .ok_or(FfiError::InvalidInput)?;
    let instant =
        chrono::DateTime::from_timestamp_micros(instant_us).ok_or(FfiError::InvalidInput)?;
    Ok(instant.to_rfc3339_opts(chrono::SecondsFormat::Micros, true))
}

fn content(sequence: u64) -> String {
    format!(
        "Message {sequence}: representative **bold**, _emphasis_, `code`, and https://example.invalid/proof/{sequence}\n\nSecond paragraph with Unicode: olá 日本語 🦀. A reply can render independently of its original."
    )
}

fn member_id(index: u32) -> String {
    sdk::Uuid::from_u128(0x4000_0000_0000_4000_8000_0000_0000_0000 + u128::from(index)).to_string()
}
fn message_id(index: u64) -> String {
    sdk::Uuid::from_u128(0x2000_0000_0000_4000_8000_0000_0000_0000 + u128::from(index)).to_string()
}
pub(super) fn failure(_: papo_test_server::Error) -> FfiError {
    FfiError::Unavailable
}
