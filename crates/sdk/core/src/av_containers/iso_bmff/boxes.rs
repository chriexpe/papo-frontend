//! ISO BMFF box headers: a box's type, where its payload starts and where it ends, read from a
//! buffer and checked against the parent's end.

use crate::av_containers::AvError;

/// One box inside a buffer, offsets relative to the buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BoxHeader {
    pub(super) kind: [u8; 4],
    /// Where the box starts.
    pub(super) at: usize,
    /// Where the size and type fields end (8, or 16 with a 64-bit size). A `uuid` box's user
    /// type is payload here.
    pub(super) fields_end: usize,
    /// Where the payload starts: after the user type of a `uuid` box.
    pub(super) payload: usize,
    pub(super) end: usize,
}

/// The box at `at`, which must end by `limit`. A size of zero runs to `limit`.
pub(super) fn header(buffer: &[u8], at: usize, limit: usize) -> Result<BoxHeader, AvError> {
    let field = |from: usize, length: usize| {
        buffer
            .get(from..from + length)
            .filter(|_| from + length <= limit)
            .ok_or(AvError::Malformed)
    };
    let size = u32::from_be_bytes(field(at, 4)?.try_into().map_err(|_| AvError::Malformed)?);
    let kind: [u8; 4] = field(at + 4, 4)?
        .try_into()
        .map_err(|_| AvError::Malformed)?;
    let (length, fields_end) = match size {
        0 => (limit - at, at + 8),
        1 => {
            let large = u64::from_be_bytes(
                field(at + 8, 8)?
                    .try_into()
                    .map_err(|_| AvError::Malformed)?,
            );
            (
                usize::try_from(large).map_err(|_| AvError::Malformed)?,
                at + 16,
            )
        }
        size => (
            usize::try_from(size).map_err(|_| AvError::Malformed)?,
            at + 8,
        ),
    };
    let payload = if &kind == b"uuid" {
        fields_end + 16
    } else {
        fields_end
    };
    let end = at.checked_add(length).ok_or(AvError::Malformed)?;
    if end > limit || payload > end {
        return Err(AvError::Malformed);
    }
    Ok(BoxHeader {
        kind,
        at,
        fields_end,
        payload,
        end,
    })
}

/// The boxes from `from` to `to`, which they must fill exactly.
pub(super) fn children(buffer: &[u8], from: usize, to: usize) -> Result<Vec<BoxHeader>, AvError> {
    let mut boxes = Vec::new();
    let mut at = from;
    while at < to {
        let child = header(buffer, at, to)?;
        if child.end == at {
            return Err(AvError::Malformed);
        }
        boxes.push(child);
        at = child.end;
    }
    Ok(boxes)
}

/// A big-endian integer of `N` bytes at `at`, inside the buffer.
pub(super) fn be<const N: usize>(buffer: &[u8], at: usize) -> Result<u64, AvError> {
    let bytes = buffer.get(at..at + N).ok_or(AvError::Malformed)?;
    Ok(bytes
        .iter()
        .fold(0_u64, |value, &byte| (value << 8) | u64::from(byte)))
}

#[cfg(test)]
mod tests {
    //! Sizes: 32-bit, 64-bit, to the end, and a `uuid` box's user type.

    use super::*;

    #[test]
    fn the_three_size_forms_and_a_uuid_are_read() {
        let mut buffer = b"\0\0\0\x0cfree\0\0\0\0".to_vec();
        buffer.extend_from_slice(b"\0\0\0\x01mdat\0\0\0\0\0\0\0\x12ab");
        buffer.extend_from_slice(b"\0\0\0\0uuid0123456789abcdefXY");
        let boxes = children(&buffer, 0, buffer.len()).unwrap();
        assert_eq!(boxes[0].end, 12);
        assert_eq!((boxes[1].fields_end, boxes[1].end), (28, 30));
        assert_eq!((boxes[2].payload, boxes[2].end), (54, buffer.len()));
    }

    #[test]
    fn a_box_past_its_parent_or_too_small_is_malformed() {
        assert_eq!(header(b"\0\0\0\x10free", 0, 8), Err(AvError::Malformed));
        assert_eq!(header(b"\0\0\0\x04free", 0, 8), Err(AvError::Malformed));
        assert_eq!(children(b"\0\0\0\x08free\0", 0, 9), Err(AvError::Malformed));
    }
}
