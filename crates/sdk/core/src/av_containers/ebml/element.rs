//! EBML element headers: variable-length IDs and sizes, read from a buffer or the stream, and
//! the `Void` header that replaces an element at the same total size.

use crate::av_containers::{AvError, stream};
use std::io::Read;

/// The `Void` element's ID.
pub(super) const VOID: u32 = 0xEC;

/// One element: its ID, where it starts, where its payload starts, and where it ends (`None`
/// for an unknown size).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Element {
    pub(super) id: u32,
    pub(super) at: u64,
    pub(super) payload: u64,
    pub(super) end: Option<u64>,
}

/// The length of a variable-length integer from its first byte.
fn vint_length(first: u8) -> Option<usize> {
    (first != 0).then(|| first.leading_zeros() as usize + 1)
}

/// An element ID (marker bit kept) and its length; IDs are 1 to 4 bytes.
fn id(bytes: &[u8]) -> Result<(u32, usize), AvError> {
    let first = *bytes.first().ok_or(AvError::Malformed)?;
    let length = vint_length(first)
        .filter(|length| *length <= 4)
        .ok_or(AvError::Malformed)?;
    let raw = bytes.get(..length).ok_or(AvError::Malformed)?;
    Ok((
        raw.iter()
            .fold(0_u32, |value, &byte| (value << 8) | u32::from(byte)),
        length,
    ))
}

/// A size (marker bit removed) and its length; `None` when every value bit is set (unknown).
pub(super) fn size(bytes: &[u8]) -> Result<(Option<u64>, usize), AvError> {
    let first = *bytes.first().ok_or(AvError::Malformed)?;
    let length = vint_length(first).ok_or(AvError::Malformed)?;
    let raw = bytes.get(..length).ok_or(AvError::Malformed)?;
    let mask = 0xFF_u8
        .checked_shr(u32::try_from(length).unwrap_or(8))
        .unwrap_or(0);
    let value = raw[1..]
        .iter()
        .fold(u64::from(first & mask), |value, &byte| {
            (value << 8) | u64::from(byte)
        });
    let all_ones = (1_u64 << (7 * length)) - 1;
    Ok(((value != all_ones).then_some(value), length))
}

/// The element whose header starts `bytes`, found at file offset `at`.
pub(super) fn parse(bytes: &[u8], at: u64) -> Result<Element, AvError> {
    let (id, id_length) = id(bytes)?;
    let (size, size_length) = size(bytes.get(id_length..).ok_or(AvError::Malformed)?)?;
    let payload = at + (id_length + size_length) as u64;
    let end = size
        .map(|size| payload.checked_add(size).ok_or(AvError::Malformed))
        .transpose()?;
    Ok(Element {
        id,
        at,
        payload,
        end,
    })
}

/// Reads the element header at the current position, which is file offset `at`.
pub(super) fn read<R: Read>(src: &mut R, at: u64) -> Result<Element, AvError> {
    let mut first = [0_u8; 1];
    stream::read_exact(src, &mut first)?;
    let id_length = vint_length(first[0])
        .filter(|length| *length <= 4)
        .ok_or(AvError::Malformed)?;
    let mut header = [0_u8; 12];
    header[0] = first[0];
    stream::read_exact(src, &mut header[1..=id_length])?;
    let size_length = vint_length(header[id_length]).ok_or(AvError::Malformed)?;
    stream::read_exact(src, &mut header[id_length + 1..id_length + size_length])?;
    parse(&header[..id_length + size_length], at)
}

/// The header of a `Void` element that is `total` bytes long in all (at least 2), with its size
/// field as long as it needs to be.
pub(super) fn void_header(total: u64) -> Result<Vec<u8>, AvError> {
    for length in 1..=8_u32 {
        let Some(payload) = total.checked_sub(1 + u64::from(length)) else {
            break;
        };
        if payload < (1_u64 << (7 * length)) - 1 {
            let mut header = vec![0xEC];
            let marked = payload | (1_u64 << (7 * length));
            header.extend_from_slice(&marked.to_be_bytes()[8 - length as usize..]);
            return Ok(header);
        }
    }
    Err(AvError::Malformed)
}

#[cfg(test)]
mod tests {
    //! IDs, sizes (known and unknown), and `Void` headers.

    use super::*;

    #[test]
    fn headers_are_read_with_their_lengths() {
        let tags = parse(&[0x12, 0x54, 0xC3, 0x67, 0x42, 0x00], 10).unwrap();
        assert_eq!(
            (tags.id, tags.payload, tags.end),
            (0x1254_C367, 16, Some(16 + 0x200))
        );
        let cluster = parse(
            &[
                0x1F, 0x43, 0xB6, 0x75, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
            ],
            0,
        )
        .unwrap();
        assert_eq!(cluster.end, None);
        assert_eq!(parse(&[0x00, 0x81], 0), Err(AvError::Malformed));
    }

    #[test]
    fn a_void_keeps_the_total_size() {
        for total in [2_u64, 3, 127, 128, 129, 200, 20_000, 1 << 30] {
            let header = void_header(total).unwrap();
            let element = parse(&header, 0).unwrap();
            assert_eq!((element.id, element.end), (VOID, Some(total)), "{total}");
        }
        assert_eq!(void_header(1), Err(AvError::Malformed));
    }
}
