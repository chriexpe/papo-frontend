//! Exact reads, copies and skips over a source, each failing closed: a source that ends early is
//! [`AvError::Malformed`], never a short copy.

use super::AvError;
use std::io::{Read, Seek, SeekFrom, Write};

const COPY_BUFFER_BYTES: usize = 64 * 1024;

pub(super) fn source_error(error: &std::io::Error) -> AvError {
    if error.kind() == std::io::ErrorKind::UnexpectedEof {
        AvError::Malformed
    } else {
        AvError::Source(error.kind())
    }
}

pub(super) fn rewind<S: Seek>(src: &mut S) -> Result<(), AvError> {
    seek(src, 0)
}

pub(super) fn seek<S: Seek>(src: &mut S, at: u64) -> Result<(), AvError> {
    src.seek(SeekFrom::Start(at))
        .map(|_| ())
        .map_err(|error| source_error(&error))
}

/// The source's length in bytes; leaves the position at the end.
pub(super) fn length<S: Seek>(src: &mut S) -> Result<u64, AvError> {
    src.seek(SeekFrom::End(0))
        .map_err(|error| source_error(&error))
}

pub(super) fn read_exact(src: &mut impl Read, buffer: &mut [u8]) -> Result<(), AvError> {
    src.read_exact(buffer).map_err(|error| source_error(&error))
}

/// Reads up to `buffer.len()` bytes, fewer only at the end of the source.
pub(super) fn read_up_to(src: &mut impl Read, buffer: &mut [u8]) -> Result<usize, AvError> {
    let mut filled = 0;
    while filled < buffer.len() {
        match src.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(AvError::Source(error.kind())),
        }
    }
    Ok(filled)
}

pub(super) fn write_all(out: &mut dyn Write, bytes: &[u8]) -> Result<(), AvError> {
    out.write_all(bytes)
        .map_err(|error| AvError::Source(error.kind()))
}

/// Copies exactly `length` bytes from the current position.
pub(super) fn copy_exact(
    src: &mut impl Read,
    out: &mut dyn Write,
    length: u64,
) -> Result<(), AvError> {
    let mut buffer = vec![0_u8; COPY_BUFFER_BYTES];
    let mut remaining = length;
    while remaining > 0 {
        let want =
            usize::try_from(remaining.min(COPY_BUFFER_BYTES as u64)).unwrap_or(COPY_BUFFER_BYTES);
        read_exact(src, &mut buffer[..want])?;
        write_all(out, &buffer[..want])?;
        remaining -= want as u64;
    }
    Ok(())
}

/// Copies the bytes from `from` to `to` of a seekable source.
pub(super) fn copy_range<S: Read + Seek>(
    src: &mut S,
    out: &mut dyn Write,
    from: u64,
    to: u64,
) -> Result<(), AvError> {
    seek(src, from)?;
    copy_exact(src, out, to.checked_sub(from).ok_or(AvError::Malformed)?)
}

/// Writes `length` zero bytes.
pub(super) fn zeros(out: &mut dyn Write, length: u64) -> Result<(), AvError> {
    copy_exact(&mut std::io::repeat(0).take(length), out, length)
}
