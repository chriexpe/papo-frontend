//! Production typed foreign boundary for the shared Papo SDK and SDK UI.
//!
//! This crate translates records, owns foreign references and cancels observations. The SDK
//! owns the runtime, durable state, session identity and all transport/media policy. Kotlin
//! owns lifecycle observation and native presentation; native video never crosses serialized FFI.

uniffi::setup_scaffolding!();

pub mod admission;
pub mod auth;
pub mod client;
pub mod client_config;
pub mod error;
pub mod identity;
pub mod io_error;
pub mod secret;
pub mod session;
pub mod shutdown;
pub mod storage_errors;
mod subscription;
/// Explicit integration fixture; absent from production libraries.
#[cfg(feature = "integration-proof")]
pub mod timeline_proof;

pub use client::FfiClient;
pub use client_config::{FfiClientConfig, ffi_client_config};
pub use session::FfiSession;
