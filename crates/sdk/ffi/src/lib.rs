//! Production typed foreign boundary for the shared Papo SDK and SDK UI.
//!
//! This crate translates records, owns foreign references and cancels observations. The SDK
//! owns the runtime, durable state, session identity and all transport/media policy. Kotlin
//! owns lifecycle observation and native presentation; native video never crosses serialized FFI.

uniffi::setup_scaffolding!();

pub mod activity;
pub mod admission;
pub mod attachment_edit;
pub mod attachment_input;
pub mod attachment_inspection;
pub mod attachment_snapshot;
pub mod attachments;
pub mod auth;
pub mod av_error;
pub mod badges;
pub mod capabilities;
pub mod channels;
pub mod client;
pub mod client_config;
pub mod composer;
pub mod composer_capture;
pub mod composer_content;
pub mod connection;
pub mod content;
pub mod direct;
pub mod discovery;
pub mod embed_fields;
pub mod emoji;
pub mod error;
pub mod export_error;
pub mod export_facts;
pub mod export_inspection;
pub mod export_plan;
pub mod expressions;
pub mod gif_favorite;
pub mod history_diagnostics;
pub mod history_records;
pub mod identity;
pub mod image_error;
pub mod io_error;
pub mod last_place;
pub mod link_previews;
pub mod list_diff;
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
pub mod observation;
pub mod outgoing;
pub mod outgoing_attachment_records;
pub mod outgoing_changes;
pub mod outgoing_embed;
pub mod outgoing_errors;
pub mod outgoing_payload;
pub mod outgoing_records;
pub mod people;
pub mod people_records;
pub mod pins;
pub mod prepared_attachment;
pub mod presentation_media;
pub mod reaction_records;
pub mod reactions;
pub mod reading;
pub mod reading_positions;
pub mod registry;
pub mod search;
pub mod search_draft;
pub mod search_hydration;
pub mod search_results;
pub mod secret;
pub mod server_lists;
pub mod server_metadata;
pub mod session;
pub mod shutdown;
pub mod staged_reader;
pub mod staging_error;
pub mod storage_errors;
mod subscription;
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

pub use client::FfiClient;
pub use client_config::{FfiClientConfig, ffi_client_config};
pub use session::FfiSession;
