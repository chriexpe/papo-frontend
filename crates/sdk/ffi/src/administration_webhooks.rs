//! Foreign display of the existing shared webhook endpoint; no credential or transport construction.

/// The existing shared message endpoint on an SDK-validated server address.
/// # Errors
/// Refuses a malformed server address or webhook UUID without retaining either in errors.
#[uniffi::export]
pub fn webhook_post_url(
    server_address: &str,
    webhook: &str,
) -> Result<String, crate::error::FfiError> {
    let server = papo_sdk_ui::sdk::ServerAddress::parse(server_address)
        .map_err(|_| crate::error::FfiError::InvalidInput)?;
    Ok(papo_sdk_ui::webhook_post_url(
        server.as_str(),
        crate::identity::parse_uuid(webhook)?,
    ))
}
