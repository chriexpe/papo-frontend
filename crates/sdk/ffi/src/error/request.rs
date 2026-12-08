//! Sanitized HTTP/problem failures; transport and retry classification remain SDK-owned.

use papo_sdk_ui::sdk as sdk;

/// Backend problem categories; backend-provided prose is intentionally not exposed here.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiProblemKind {
    /// The request has no accepted authentication.
    Unauthorized,
    /// Explicit authentication credentials were rejected.
    InvalidCredentials,
    /// The authenticated identity lacks permission for this action.
    Forbidden,
    /// The account is banned from the server.
    Banned,
    /// The backend resource does not exist or is unavailable to this identity.
    NotFound,
    /// A supplied request parameter is invalid.
    InvalidParam,
    /// The requested username is already registered.
    UsernameTaken,
    /// The server requires its shared access password before user sign-in.
    ServerAccessRequired,
    /// The password-reset link cannot be consumed.
    ResetLinkInvalid,
    /// The backend refused reuse of a connection credential.
    ConnectionReused,
    /// The requested server identity already exists.
    ServerAlreadyExists,
    /// A channel already uses the requested name.
    ChannelNameTaken,
    /// The server's channel-count limit was reached.
    ChannelLimitReached,
    /// A direct conversation is blocked in at least one direction.
    DirectMessageBlocked,
    /// The server temporarily limits requests.
    RateLimited,
    /// The backend does not accept this push-application contract.
    PushAppUnsupported,
    /// The backend reported an internal failure.
    Internal,
    /// The problem kind is unknown to this binding.
    Unknown,
}

/// Typed transport failures; definite pre-dispatch failures remain distinguishable from responses.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRequestFailure {
    /// The transport rejected the server address before sending a request.
    Address,
    /// A valid credential snapshot was unavailable before dispatch.
    Credentials,
    /// The request was not dispatched; mutation-specific APIs may expose definite failure.
    NotDispatched,
    /// The connection failed without a usable HTTP response.
    Transport,
    /// The response could not be decoded according to the typed wire contract.
    Decode,
    /// The backend supplied a typed problem response.
    Problem {
        /// Numeric HTTP response status.
        status: u16,
        /// Sanitized backend problem classification.
        kind: FfiProblemKind,
    },
    /// The backend returned an unsuccessful HTTP status without a usable problem document.
    Http {
        /// Numeric HTTP response status.
        status: u16,
    },
    /// The SDK supplied a transport error this binding does not yet represent.
    Unsupported,
}

impl From<sdk::ApiProblemKind> for FfiProblemKind {
    fn from(value: sdk::ApiProblemKind) -> Self {
        use sdk::ApiProblemKind as K;
        match value {
            K::Unauthorized => Self::Unauthorized,
            K::InvalidCredentials => Self::InvalidCredentials,
            K::Forbidden => Self::Forbidden,
            K::Banned => Self::Banned,
            K::NotFound => Self::NotFound,
            K::InvalidParam => Self::InvalidParam,
            K::UsernameTaken => Self::UsernameTaken,
            K::ServerAccessRequired => Self::ServerAccessRequired,
            K::ResetLinkInvalid => Self::ResetLinkInvalid,
            K::ConnectionReused => Self::ConnectionReused,
            K::ServerAlreadyExists => Self::ServerAlreadyExists,
            K::ChannelNameTaken => Self::ChannelNameTaken,
            K::ChannelLimitReached => Self::ChannelLimitReached,
            K::DirectMessageBlocked => Self::DirectMessageBlocked,
            K::RateLimited => Self::RateLimited,
            K::PushAppUnsupported => Self::PushAppUnsupported,
            K::Internal => Self::Internal,
            _ => Self::Unknown,
        }
    }
}

impl From<sdk::ApiError> for FfiRequestFailure {
    fn from(value: sdk::ApiError) -> Self {
        Self::from(&value)
    }
}

impl From<&sdk::ApiError> for FfiRequestFailure {
    fn from(value: &sdk::ApiError) -> Self {
        match value {
            sdk::ApiError::Address => Self::Address,
            sdk::ApiError::Credentials => Self::Credentials,
            sdk::ApiError::NotDispatched => Self::NotDispatched,
            sdk::ApiError::Transport => Self::Transport,
            sdk::ApiError::Decode => Self::Decode,
            sdk::ApiError::Problem { status, problem } => Self::Problem {
                status: *status,
                kind: problem.kind().into(),
            },
            sdk::ApiError::Http { status } => Self::Http { status: *status },
            _ => Self::Unsupported,
        }
    }
}

