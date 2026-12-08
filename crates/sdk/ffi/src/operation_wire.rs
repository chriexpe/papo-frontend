//! Shared typed operation records and missing/null text, with no serialized object tunnels.

pub use crate::operation_channel_inputs::*;
pub use crate::operation_channel_records::*;
pub use crate::operation_emoji_records::*;
pub use crate::operation_profile_records::*;
pub use crate::operation_reactor_records::*;
pub use crate::operation_role_records::*;
pub use crate::operation_server_records::*;
pub use crate::operation_settings_records::*;
pub use crate::operation_social_records::*;
pub use crate::operation_webhook_records::*;

/// Three-state backend text evidence; missing and explicit null must not be conflated.
#[derive(Clone, uniffi::Enum)]
pub enum FfiNullableText {
    /// The backend omitted the field from this response.
    Missing,
    /// The backend explicitly supplied null.
    Null,
    /// The backend supplied text, including an explicitly empty string.
    Value {
        /// Verbatim field contents.
        text: String,
    },
}
impl From<papo_sdk_ui::sdk::operations::records::NullableText> for FfiNullableText {
    fn from(value: papo_sdk_ui::sdk::operations::records::NullableText) -> Self {
        use papo_sdk_ui::sdk::operations::records::NullableText as T;
        match value {
            T::Missing => Self::Missing,
            T::Null => Self::Null,
            T::Value(text) => Self::Value { text },
        }
    }
}
impl From<FfiNullableText> for papo_sdk_ui::sdk::operations::records::NullableText {
    fn from(value: FfiNullableText) -> Self {
        match value {
            FfiNullableText::Missing => Self::Missing,
            FfiNullableText::Null => Self::Null,
            FfiNullableText::Value { text } => Self::Value(text),
        }
    }
}
