//! Portable, sanitized filesystem failure categories used by media and staging.

/// The operating system's category, without paths or provider text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiIoFailure {
    NotFound,
    PermissionDenied,
    ConnectionRefused,
    ConnectionReset,
    ConnectionAborted,
    NotConnected,
    AddrInUse,
    AddrNotAvailable,
    BrokenPipe,
    AlreadyExists,
    WouldBlock,
    InvalidInput,
    InvalidData,
    TimedOut,
    WriteZero,
    Interrupted,
    UnexpectedEof,
    OutOfMemory,
    Unsupported,
    StorageFull,
    Other,
    Unrecognized,
}
impl From<std::io::ErrorKind> for FfiIoFailure {
    fn from(value: std::io::ErrorKind) -> Self {
        use std::io::ErrorKind as E;
        match value {
            E::NotFound => Self::NotFound,
            E::PermissionDenied => Self::PermissionDenied,
            E::ConnectionRefused => Self::ConnectionRefused,
            E::ConnectionReset => Self::ConnectionReset,
            E::ConnectionAborted => Self::ConnectionAborted,
            E::NotConnected => Self::NotConnected,
            E::AddrInUse => Self::AddrInUse,
            E::AddrNotAvailable => Self::AddrNotAvailable,
            E::BrokenPipe => Self::BrokenPipe,
            E::AlreadyExists => Self::AlreadyExists,
            E::WouldBlock => Self::WouldBlock,
            E::InvalidInput => Self::InvalidInput,
            E::InvalidData => Self::InvalidData,
            E::TimedOut => Self::TimedOut,
            E::WriteZero => Self::WriteZero,
            E::Interrupted => Self::Interrupted,
            E::UnexpectedEof => Self::UnexpectedEof,
            E::OutOfMemory => Self::OutOfMemory,
            E::Unsupported => Self::Unsupported,
            E::StorageFull => Self::StorageFull,
            E::Other => Self::Other,
            _ => Self::Unrecognized,
        }
    }
}
