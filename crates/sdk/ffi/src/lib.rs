//! Production typed foreign boundary for the shared Papo SDK and SDK UI.
//!
//! This crate translates records, owns foreign references and cancels observations. The SDK
//! owns the runtime, durable state, session identity and all transport/media policy. Kotlin
//! owns lifecycle observation and native presentation; native video never crosses serialized FFI.

uniffi::setup_scaffolding!();

pub mod activity;
pub mod administration_audit;
pub mod administration_channels;
pub mod administration_text;
pub mod administration_webhooks;
pub mod admission;
pub mod attachment_edit;
pub mod attachment_input;
pub mod attachment_inspection;
pub mod attachment_snapshot;
pub mod attachments;
pub mod audit_events;
pub mod auth;
pub mod av_error;
pub mod background;
pub mod badges;
pub mod call_errors;
pub mod call_native;
pub mod call_service;
pub mod call_settings;
pub mod call_slots;
pub mod call_snapshot;
pub mod call_status;
pub mod call_video;
pub mod call_view;
pub mod call_warnings;
pub mod calls;
pub mod capabilities;
pub mod channels;
pub mod client;
pub mod client_config;
pub mod composer;
pub mod composer_capture;
pub mod composer_content;
pub mod connection;
pub mod content;
/// Explicit integration fixture; absent from production libraries.
#[cfg(feature = "integration-proof")]
pub mod credential_proof;
pub mod direct;
pub mod discovery;
pub mod disk;
pub mod disk_records;
pub mod embed_authoring;
pub mod embed_fields;
pub mod emoji;
pub mod error;
pub mod export_error;
pub mod export_facts;
pub mod export_inspection;
pub mod export_plan;
pub mod expressions;
pub mod fixed_image;
pub mod gif_favorite;
pub mod history_diagnostics;
pub mod history_records;
pub mod identity;
pub mod image_error;
pub mod io_error;
pub mod last_place;
pub mod link_previews;
pub mod list_diff;
pub mod local_sample;
pub mod local_sample_fields;
pub mod media;
#[cfg(test)]
mod media_boundary_tests;
pub mod media_changes;
pub mod media_error;
pub mod media_save;
pub mod media_source;
pub mod member_groups;
pub mod message;
pub mod message_attention;
pub mod message_fields;
pub mod message_presentation;
pub mod message_source;
#[cfg(test)]
mod notification_boundary_tests;
pub mod notification_device;
pub mod notification_error;
pub mod notification_inboxes;
pub mod notification_presentation;
pub mod notification_push;
pub mod notification_records;
pub mod notification_settings;
pub mod notification_text;
pub mod notifications;
pub mod observation;
pub mod operation_administration;
pub mod operation_audit;
pub mod operation_batches;
pub mod operation_channel_inputs;
pub mod operation_channel_records;
pub mod operation_channels;
pub mod operation_emoji_records;
pub mod operation_emojis;
pub mod operation_interactions;
pub mod operation_moderation;
pub mod operation_password;
pub mod operation_profile;
pub mod operation_profile_records;
pub mod operation_reactor_records;
pub mod operation_refresh;
pub mod operation_result;
pub mod operation_role_records;
pub mod operation_roles;
pub mod operation_server_records;
pub mod operation_settings;
pub mod operation_settings_records;
pub mod operation_social;
pub mod operation_social_records;
pub mod operation_webhook_records;
pub mod operation_webhooks;
pub mod operation_wire;
pub mod operations;
pub mod outgoing;
pub mod outgoing_attachment_records;
pub mod outgoing_changes;
pub mod outgoing_embed;
pub mod outgoing_errors;
pub mod outgoing_payload;
pub mod outgoing_records;
pub mod owned_gif;
pub mod owned_gif_error;
pub mod people;
pub mod people_records;
pub mod pins;
pub mod prepared_attachment;
pub mod presentation_media;
/// Loopback fixture exposing the real production services to generated consumers.
#[cfg(feature = "integration-proof")]
pub mod production_proof;
#[cfg(feature = "integration-proof")]
mod production_proof_clock;
#[cfg(feature = "integration-proof")]
mod production_proof_controls;
#[cfg(feature = "integration-proof")]
mod production_proof_embed_authoring;
#[cfg(feature = "integration-proof")]
mod production_proof_hold;
#[cfg(feature = "integration-proof")]
mod production_proof_owned_gifs;
/// Initial provisioning controls on the existing explicit integration fixture.
#[cfg(feature = "integration-proof")]
pub mod production_proof_provisioning;
#[cfg(feature = "integration-proof")]
mod production_proof_push;
#[cfg(feature = "integration-proof")]
mod production_proof_search;
#[cfg(feature = "integration-proof")]
mod production_proof_seed;
#[cfg(feature = "integration-proof")]
mod production_proof_services;
pub mod provisioning;
pub mod provisioning_records;
pub mod reaction_records;
pub mod reactions;
pub mod reactors;
pub mod reading;
pub mod reading_positions;
pub mod recording;
pub mod recording_state;
pub mod registry;
pub mod removal;
pub mod search;
pub mod search_draft;
pub mod search_hydration;
pub mod search_names;
pub mod search_results;
pub mod secret;
pub mod server_lists;
pub mod server_metadata;
pub mod session;
pub mod session_badges;
pub mod shutdown;
pub mod spotlight;
pub mod staged_reader;
pub mod staging_error;
pub mod storage_errors;
mod subscription;
pub mod talkers;
#[cfg(test)]
mod test_support;
pub mod text_range;
pub mod timeline;
pub mod timeline_config;
/// Explicit integration fixture; absent from production libraries.
#[cfg(feature = "integration-proof")]
pub mod timeline_proof;
pub mod timeline_reading;
pub mod timeline_records;
pub mod unresolved_reactions;
pub mod waveform;

pub mod native_services;
pub use native_services::FfiNativeServices;

pub use client::FfiClient;
pub use client_config::{FfiClientConfig, ffi_client_config};
pub use session::FfiSession;
