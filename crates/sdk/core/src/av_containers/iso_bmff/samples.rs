//! Where a track's samples are in the file: one extent per chunk, from the sample-to-chunk
//! (`stsc`), sample size (`stsz`, `stz2`) and chunk offset (`stco`, `co64`) tables.

use super::boxes;
use crate::av_containers::AvError;

/// Samples a track may have; more is refused rather than walked.
const MAX_ENTRIES: u64 = 1 << 24;
/// Chunks a track may have (each becomes an extent held in memory); more is refused.
pub(super) const MAX_CHUNKS: u64 = 1 << 20;

/// A range of the file holding samples: `at` and the byte length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Extent {
    pub(super) at: u64,
    pub(super) length: u64,
}

/// The payloads (after version and flags) of a sample table's boxes, as found.
#[derive(Default)]
pub(super) struct Tables<'a> {
    pub(super) to_chunk: Option<&'a [u8]>,
    pub(super) sizes: Option<Sizes<'a>>,
    pub(super) offsets: Option<Offsets<'a>>,
}

#[derive(Clone, Copy)]
pub(super) enum Sizes<'a> {
    /// `stsz`.
    Plain(&'a [u8]),
    /// `stz2`.
    Compact(&'a [u8]),
}

#[derive(Clone, Copy)]
pub(super) enum Offsets<'a> {
    /// `stco`: 32-bit offsets.
    Short(&'a [u8]),
    /// `co64`: 64-bit offsets.
    Long(&'a [u8]),
}

struct SampleSizes<'a> {
    constant: u64,
    count: u64,
    /// Bits per entry in the table (0 with a constant size).
    bits: u64,
    table: &'a [u8],
}

impl SampleSizes<'_> {
    fn read(sizes: Sizes<'_>) -> Result<SampleSizes<'_>, AvError> {
        let counted = |bytes: &[u8]| boxes::be::<4>(bytes, 4);
        let (constant, bits, table) = match sizes {
            Sizes::Plain(bytes) => {
                let constant = boxes::be::<4>(bytes, 0)?;
                let bits = if constant == 0 { 32 } else { 0 };
                (constant, bits, bytes.get(8..).unwrap_or_default())
            }
            Sizes::Compact(bytes) => {
                let bits = boxes::be::<1>(bytes, 3)?;
                if !matches!(bits, 4 | 8 | 16) {
                    return Err(AvError::Malformed);
                }
                (0, bits, bytes.get(8..).unwrap_or_default())
            }
        };
        let count = match sizes {
            Sizes::Plain(bytes) | Sizes::Compact(bytes) => counted(bytes)?,
        };
        // The table holds exactly its entries: nothing can ride after them.
        if count > MAX_ENTRIES || (table.len() as u64) * 8 != (count * bits).div_ceil(8) * 8 {
            return Err(AvError::Malformed);
        }
        Ok(SampleSizes {
            constant,
            count,
            bits,
            table,
        })
    }

    fn size(&self, index: u64) -> Result<u64, AvError> {
        let at = |bytes: u64| usize::try_from(index * bytes).map_err(|_| AvError::Malformed);
        match self.bits {
            0 => Ok(self.constant),
            32 => boxes::be::<4>(self.table, at(4)?),
            16 => boxes::be::<2>(self.table, at(2)?),
            8 => boxes::be::<1>(self.table, at(1)?),
            _ => {
                let byte = boxes::be::<1>(
                    self.table,
                    usize::try_from(index / 2).map_err(|_| AvError::Malformed)?,
                )?;
                Ok(if index.is_multiple_of(2) {
                    byte >> 4
                } else {
                    byte & 0x0F
                })
            }
        }
    }
}

/// The track's chunk extents, and its sample count.
pub(super) fn extents(tables: &Tables<'_>) -> Result<(Vec<Extent>, u64), AvError> {
    let (Some(to_chunk), Some(sizes), Some(offsets)) =
        (tables.to_chunk, tables.sizes, tables.offsets)
    else {
        return Err(AvError::Malformed);
    };
    let sizes = SampleSizes::read(sizes)?;
    let (offset_table, offset_bytes) = match offsets {
        Offsets::Short(bytes) => (bytes, 4_u64),
        Offsets::Long(bytes) => (bytes, 8),
    };
    let chunks = boxes::be::<4>(offset_table, 0)?;
    let runs = boxes::be::<4>(to_chunk, 0)?;
    if chunks > MAX_CHUNKS
        || runs > chunks
        || offset_table.len() as u64 != 4 + chunks * offset_bytes
        || to_chunk.len() as u64 != 4 + runs * 12
    {
        return Err(AvError::Malformed);
    }
    let run = |index: u64| -> Result<(u64, u64), AvError> {
        let at = usize::try_from(4 + index * 12).map_err(|_| AvError::Malformed)?;
        Ok((
            boxes::be::<4>(to_chunk, at)?,
            boxes::be::<4>(to_chunk, at + 4)?,
        ))
    };
    let mut extents = Vec::with_capacity(usize::try_from(chunks).unwrap_or(0));
    let mut sample = 0_u64;
    let mut current_run = 0_u64;
    for chunk in 0..chunks {
        // Runs name their first chunk, counted from 1, in increasing order.
        while current_run + 1 < runs && run(current_run + 1)?.0 <= chunk + 1 {
            current_run += 1;
        }
        let (first, per_chunk) = if runs == 0 { (1, 0) } else { run(current_run)? };
        if first == 0 || first > chunk + 1 {
            return Err(AvError::Malformed);
        }
        let last = sample
            .checked_add(per_chunk)
            .filter(|last| *last <= sizes.count)
            .ok_or(AvError::Malformed)?;
        // A constant size has no table to walk: the chunk's length is a product, so declaring
        // many samples costs nothing.
        let length = if sizes.bits == 0 {
            per_chunk
                .checked_mul(sizes.constant)
                .ok_or(AvError::Malformed)?
        } else {
            let mut length = 0_u64;
            for index in sample..last {
                length = length
                    .checked_add(sizes.size(index)?)
                    .ok_or(AvError::Malformed)?;
            }
            length
        };
        sample = last;
        let at = usize::try_from(4 + chunk * offset_bytes).map_err(|_| AvError::Malformed)?;
        let offset = match offsets {
            Offsets::Short(_) => boxes::be::<4>(offset_table, at)?,
            Offsets::Long(_) => boxes::be::<8>(offset_table, at)?,
        };
        if length > 0 {
            offset.checked_add(length).ok_or(AvError::Malformed)?;
            extents.push(Extent { at: offset, length });
        }
    }
    if sample != sizes.count {
        return Err(AvError::Malformed);
    }
    Ok((extents, sample))
}

#[cfg(test)]
mod tests {
    //! Chunks from the three tables.

    use super::*;

    fn words(values: &[u32]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_be_bytes())
            .collect()
    }

    #[test]
    fn chunks_gather_their_samples_sizes() {
        // Two runs: chunks 1–2 hold two samples, chunk 3 holds one.
        let to_chunk = words(&[2, 1, 2, 1, 3, 1, 1]);
        let sizes = words(&[0, 5, 10, 20, 30, 40, 50]);
        let offsets = words(&[3, 100, 200, 300]);
        let tables = Tables {
            to_chunk: Some(&to_chunk),
            sizes: Some(Sizes::Plain(&sizes)),
            offsets: Some(Offsets::Short(&offsets)),
        };
        let (extents, samples) = extents(&tables).unwrap();
        assert_eq!(samples, 5);
        let lengths: Vec<(u64, u64)> = extents
            .iter()
            .map(|extent| (extent.at, extent.length))
            .collect();
        assert_eq!(lengths, [(100, 30), (200, 70), (300, 50)]);
    }

    #[test]
    fn counts_that_disagree_are_malformed() {
        let to_chunk = words(&[1, 1, 4, 1]);
        let sizes = words(&[7, 3]);
        let offsets = words(&[1, 0]);
        let tables = Tables {
            to_chunk: Some(&to_chunk),
            sizes: Some(Sizes::Plain(&sizes)),
            offsets: Some(Offsets::Short(&offsets)),
        };
        assert_eq!(extents(&tables), Err(AvError::Malformed));
    }
}
