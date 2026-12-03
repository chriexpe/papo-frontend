//! RIFF chunk listing, shared by the WebP keep-list (`images`) and the WAV keep-list
//! (`av_containers`): where each chunk's payload sits, checked against its parent's end.
//!
//! Owns reading chunk headers by seeking (no payload is read). Leaves which chunks to keep, and
//! writing the result, to each format.

use std::io::{ErrorKind, Read, Seek, SeekFrom};

/// One chunk's place in the source: its payload start and length, not its padding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Chunk {
    /// The four-character code.
    pub(crate) kind: [u8; 4],
    /// Offset of the payload, in bytes from the start of the source.
    pub(crate) at: u64,
    /// Payload length in bytes, without the pad byte.
    pub(crate) length: u64,
}

impl Chunk {
    /// Payload length with the pad byte an odd length carries.
    pub(crate) const fn padded(self) -> u64 {
        self.length + (self.length & 1)
    }
}

/// Why a RIFF listing failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RiffError {
    /// A chunk runs past its parent, a header is cut short, or there are too many chunks.
    Malformed,
    /// Reading the source failed.
    Source(ErrorKind),
}

fn source_error(error: &std::io::Error) -> RiffError {
    if error.kind() == ErrorKind::UnexpectedEof {
        RiffError::Malformed
    } else {
        RiffError::Source(error.kind())
    }
}

/// Lists the chunks between `from` and `end`, each inside `end` with its padding; at most
/// `max_chunks` of them.
pub(crate) fn list<R: Read + Seek>(
    src: &mut R,
    from: u64,
    end: u64,
    max_chunks: usize,
) -> Result<Vec<Chunk>, RiffError> {
    let mut chunks = Vec::new();
    let mut at = from;
    while at < end {
        if chunks.len() >= max_chunks || end - at < 8 {
            return Err(RiffError::Malformed);
        }
        src.seek(SeekFrom::Start(at))
            .map_err(|error| source_error(&error))?;
        let mut head = [0_u8; 8];
        src.read_exact(&mut head)
            .map_err(|error| source_error(&error))?;
        let chunk = Chunk {
            kind: [head[0], head[1], head[2], head[3]],
            at: at + 8,
            length: u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]])),
        };
        let next = chunk.at + chunk.padded();
        if next > end {
            return Err(RiffError::Malformed);
        }
        chunks.push(chunk);
        at = next;
    }
    Ok(chunks)
}

#[cfg(test)]
mod tests {
    //! Listing bounds: every chunk inside its parent, padding counted.

    use super::*;
    use std::io::Cursor;

    fn chunk(kind: [u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut bytes = kind.to_vec();
        bytes.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
        bytes.extend_from_slice(payload);
        if payload.len() % 2 == 1 {
            bytes.push(0);
        }
        bytes
    }

    #[test]
    fn odd_chunks_are_listed_with_their_pad_byte() {
        let bytes = [chunk(*b"abcd", b"xyz"), chunk(*b"efgh", b"")].concat();
        let end = u64::try_from(bytes.len()).unwrap();
        let chunks = list(&mut Cursor::new(bytes), 0, end, 8).unwrap();
        assert_eq!(chunks.len(), 2);
        assert_eq!(
            (chunks[0].at, chunks[0].length, chunks[0].padded()),
            (8, 3, 4)
        );
        assert_eq!(chunks[1].at, 20);
    }

    #[test]
    fn a_chunk_past_its_parent_or_too_many_chunks_is_malformed() {
        let bytes = chunk(*b"abcd", b"xyz");
        let short = list(&mut Cursor::new(bytes.clone()), 0, 10, 8);
        assert_eq!(short, Err(RiffError::Malformed));
        let end = u64::try_from(bytes.len()).unwrap();
        assert_eq!(
            list(&mut Cursor::new(bytes), 0, end, 0),
            Err(RiffError::Malformed)
        );
    }
}
