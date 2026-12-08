//! Portable, sanitized filesystem failure categories used by media and staging.

/// The operating system's category, without paths or provider text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiIoFailure {
    /// The requested file or endpoint does not exist.
    NotFound,
    /// The operating system denied access.
    PermissionDenied,
    /// The remote endpoint refused the connection.
    ConnectionRefused,
    /// The connection was reset by its peer.
    ConnectionReset,
    /// The connection was aborted.
    ConnectionAborted,
    /// The requested operation has no connected endpoint.
    NotConnected,
    /// The requested local address is already in use.
    AddrInUse,
    /// The requested local address is unavailable.
    AddrNotAvailable,
    /// The receiving end of the pipe has closed.
    BrokenPipe,
    /// The destination already exists.
    AlreadyExists,
    /// The operation cannot complete immediately.
    WouldBlock,
    /// An operating-system argument is invalid.
    InvalidInput,
    /// The bytes do not satisfy the requested data contract.
    InvalidData,
    /// The operation exceeded its timeout.
    TimedOut,
    /// A write made no progress before all bytes were written.
    WriteZero,
    /// The operating system interrupted the operation.
    Interrupted,
    /// The source ended before the required bytes were read.
    UnexpectedEof,
    /// The operating system could not allocate required memory.
    OutOfMemory,
    /// The operating system does not support the requested operation.
    Unsupported,
    /// The destination has no remaining storage capacity.
    StorageFull,
    /// A known generic I/O failure without a more specific portable category.
    Other,
    /// A newer operating-system failure category unavailable in this binding.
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
