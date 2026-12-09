//! Non-secret registration identity and attempt state; the protected token stays in credentials.

use crate::{AccountId, secret::SecretKey};
use sha2::{Digest, Sha256};

/// Exact admitted opaque token. Admission rejects strings altered by backend whitespace trimming.
pub(crate) fn fingerprint(token: &str) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"papo-push-token-v1\0");
    hash.update(token.as_bytes());
    hash.finalize().into()
}

/// Durable admission state. A dispatch marker surviving restart becomes Unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub(crate) enum Phase {
    Prepared = 0,
    Registering = 1,
    Registered = 2,
    Deleting = 3,
    Pending = 4,
    Unknown = 5,
    Retired = 6,
    Forgotten = 7,
    Deleted = 8,
}

impl TryFrom<i64> for Phase {
    type Error = rusqlite::Error;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Prepared),
            1 => Ok(Self::Registering),
            2 => Ok(Self::Registered),
            3 => Ok(Self::Deleting),
            4 => Ok(Self::Pending),
            5 => Ok(Self::Unknown),
            6 => Ok(Self::Retired),
            7 => Ok(Self::Forgotten),
            8 => Ok(Self::Deleted),
            _ => Err(rusqlite::Error::InvalidQuery),
        }
    }
}

/// A request whose completion cannot be established. PUT can steal ownership from any user;
/// DELETE affects only its authenticated user. Neither fence expires with a local generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub(crate) enum Fence {
    None = 0,
    Delete = 1,
    Register = 2,
}

impl TryFrom<i64> for Fence {
    type Error = rusqlite::Error;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::Delete),
            2 => Ok(Self::Register),
            _ => Err(rusqlite::Error::InvalidQuery),
        }
    }
}

/// Immutable original registration scope; never resolves through a mutable active account.
#[derive(Clone)]
pub(crate) struct Registration {
    pub id: i64,
    pub key: SecretKey,
    pub fingerprint: [u8; 32],
    pub phase: Phase,
    pub fence: Fence,
    pub attempt: i64,
}

impl Registration {
    pub fn account(&self) -> AccountId {
        self.key.account()
    }

    pub fn active(&self) -> bool {
        !matches!(
            self.phase,
            Phase::Retired | Phase::Forgotten | Phase::Deleted
        )
    }
}

/// What the original request attempts; only its own definitive response can clear admission.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mutation {
    Register,
    Delete,
}

impl Mutation {
    pub fn phase(self) -> Phase {
        match self {
            Self::Register => Phase::Registering,
            Self::Delete => Phase::Deleting,
        }
    }

    pub fn fence(self) -> Fence {
        match self {
            Self::Register => Fence::Register,
            Self::Delete => Fence::Delete,
        }
    }
}

/// Exact before-image and revision of one FULL-admitted request.
pub(crate) struct Attempt {
    pub registration: Registration,
    pub mutation: Mutation,
    pub sequence: i64,
}

/// Safe remote evidence without backend diagnostic text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    Acknowledged,
    NotDispatched,
    Rejected,
    Unknown,
}
