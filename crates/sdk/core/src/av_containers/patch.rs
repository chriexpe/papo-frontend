//! Neutralizing in place: a file copied with a few of its bytes replaced and some ranges zeroed,
//! and cut at a given length. Offsets never move, so the media bytes stay identical by
//! construction and every offset the container stores stays right.
//!
//! Owns applying such a patch while streaming, and telling whether a file already is its own
//! patched copy (the verifier's fixed-point test). Leaves deciding what to patch to each
//! container's walker.

use super::{AvError, stream};
use std::io::{Read, Seek, Write};

const BUFFER_BYTES: u64 = 64 * 1024;
/// Edits one file may need, at most: a file that would need more (millions of tiny boxes or
/// elements) is refused rather than held in memory.
const MAX_EDITS: usize = 1 << 18;

/// One change to a range of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Change {
    /// These bytes replace the ones at the offset (a box type, an element header).
    Replace(Vec<u8>),
    /// This many bytes become zero.
    Zero(u64),
}

/// One change at one offset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Edit {
    pub(super) at: u64,
    pub(super) change: Change,
}

impl Edit {
    fn length(&self) -> u64 {
        match &self.change {
            Change::Replace(bytes) => bytes.len() as u64,
            Change::Zero(length) => *length,
        }
    }

    /// Where the edit ends; saturating, so `seal` refuses one that would wrap.
    fn end(&self) -> u64 {
        self.at.saturating_add(self.length())
    }
}

/// The edits of a file, sorted and never overlapping, and where the kept file ends.
#[derive(Debug, Default)]
pub(super) struct Patch {
    edits: Vec<Edit>,
    /// Bytes kept from the start; anything after goes.
    pub(super) end: u64,
    /// More edits were asked for than `MAX_EDITS`; `seal` refuses the file.
    overflowed: bool,
}

impl Patch {
    pub(super) fn new(end: u64) -> Self {
        Patch {
            edits: Vec::new(),
            end,
            overflowed: false,
        }
    }

    /// Records `edit`, unless the file already needs more than `MAX_EDITS`.
    fn push(&mut self, edit: Edit) {
        if self.edits.len() < MAX_EDITS {
            self.edits.push(edit);
        } else {
            self.overflowed = true;
        }
    }

    pub(super) fn replace(&mut self, at: u64, bytes: &[u8]) {
        self.push(Edit {
            at,
            change: Change::Replace(bytes.to_vec()),
        });
    }

    pub(super) fn zero(&mut self, at: u64, length: u64) {
        if length > 0 {
            self.push(Edit {
                at,
                change: Change::Zero(length),
            });
        }
    }

    /// Sorts the edits and checks that none overlaps another or passes the end.
    pub(super) fn seal(&mut self) -> Result<(), AvError> {
        if self.overflowed {
            return Err(AvError::Malformed);
        }
        self.edits.sort_by_key(|edit| edit.at);
        let mut reached = 0;
        for edit in &self.edits {
            let end = edit
                .at
                .checked_add(edit.length())
                .ok_or(AvError::Malformed)?;
            if edit.at < reached || end > self.end {
                return Err(AvError::Malformed);
            }
            reached = edit.end();
        }
        Ok(())
    }

    /// Copies `src` up to the end, applying the edits.
    pub(super) fn apply<R: Read + Seek>(
        &self,
        src: &mut R,
        out: &mut dyn Write,
    ) -> Result<(), AvError> {
        let mut at = 0;
        for edit in &self.edits {
            stream::copy_range(src, out, at, edit.at)?;
            match &edit.change {
                Change::Replace(bytes) => stream::write_all(out, bytes)?,
                Change::Zero(length) => stream::zeros(out, *length)?,
            }
            at = edit.end();
        }
        stream::copy_range(src, out, at, self.end)
    }

    /// Applies the same sealed edits directly to a private, unpublished exporter result.
    pub(super) fn apply_to_private_file(&self, file: &mut std::fs::File) -> Result<(), AvError> {
        for edit in &self.edits {
            stream::seek(file, edit.at)?;
            match &edit.change {
                Change::Replace(bytes) => stream::write_all(file, bytes)?,
                Change::Zero(length) => stream::zeros(file, *length)?,
            }
        }
        file.set_len(self.end)
            .map_err(|error| stream::source_error(&error))
    }

    /// True when applying the patch to `src` (`total` bytes long) would change nothing.
    pub(super) fn satisfied<R: Read + Seek>(
        &self,
        src: &mut R,
        total: u64,
    ) -> Result<bool, AvError> {
        if total != self.end {
            return Ok(false);
        }
        let mut buffer = vec![0_u8; usize::try_from(BUFFER_BYTES).unwrap_or(65_536)];
        for edit in &self.edits {
            stream::seek(src, edit.at)?;
            match &edit.change {
                Change::Replace(bytes) => {
                    let mut current = vec![0_u8; bytes.len()];
                    stream::read_exact(src, &mut current)?;
                    if current != *bytes {
                        return Ok(false);
                    }
                }
                Change::Zero(length) => {
                    let mut remaining = *length;
                    while remaining > 0 {
                        let want = usize::try_from(remaining.min(BUFFER_BYTES)).unwrap_or(0);
                        stream::read_exact(src, &mut buffer[..want])?;
                        if buffer[..want].iter().any(|&byte| byte != 0) {
                            return Ok(false);
                        }
                        remaining -= want as u64;
                    }
                }
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    //! Patches applied to a byte string, and the fixed-point test.

    use super::*;
    use std::io::Cursor;

    fn applied(patch: &Patch, source: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        patch
            .apply(&mut Cursor::new(source.to_vec()), &mut out)
            .unwrap();
        out
    }

    #[test]
    fn edits_replace_zero_and_cut() {
        let source = b"0123456789abcdef";
        let mut patch = Patch::new(12);
        patch.zero(6, 3);
        patch.replace(1, b"XY");
        patch.seal().unwrap();
        let out = applied(&patch, source);
        assert_eq!(out, b"0XY345\0\0\09ab");
        assert!(
            !patch
                .satisfied(&mut Cursor::new(source.to_vec()), 16)
                .unwrap()
        );
        assert!(patch.satisfied(&mut Cursor::new(out), 12).unwrap());
    }

    #[test]
    fn a_file_needing_too_many_edits_is_refused() {
        let mut patch = Patch::new(u64::MAX);
        for at in 0..=MAX_EDITS as u64 {
            patch.zero(at * 2, 1);
        }
        assert_eq!(patch.edits.len(), MAX_EDITS);
        assert_eq!(patch.seal(), Err(AvError::Malformed));
    }

    #[test]
    fn overlapping_edits_or_edits_past_the_end_are_refused() {
        let mut overlap = Patch::new(10);
        overlap.zero(2, 4);
        overlap.replace(5, b"ab");
        assert_eq!(overlap.seal(), Err(AvError::Malformed));
        let mut past = Patch::new(4);
        past.zero(3, 2);
        assert_eq!(past.seal(), Err(AvError::Malformed));
    }
}
