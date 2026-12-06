//! Sample rows written as the server sends them: each is JSON read into the SDK's own wire type,
//! so the showroom's people, channels and messages take exactly the shapes and defaults a
//! session's do.

/// JSON `$value` read as the wire type the call site needs; none, logged, for a row that does
/// not read (a fault in the showroom's data, which its tests catch). A macro, so the type is
/// inferred where the row lands without this crate naming serde's traits.
macro_rules! wire_row {
    ($value:expr) => {
        serde_json::from_value($value)
            .inspect_err(|error| log::warn!("a showroom row did not read: {error}"))
            .ok()
    };
}

pub(super) use wire_row;
