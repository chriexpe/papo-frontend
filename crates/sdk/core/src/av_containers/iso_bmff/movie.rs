//! The movie box (`moov`) keep-list: what stays of each box, what is zeroed, what becomes
//! `free`, and where the kept tracks' samples are.
//!
//! Kept, each at exactly its own length: the movie, track and media headers with their creation
//! and modification times zeroed; edit lists; the handler type, with the `QuickTime`
//! manufacturer and the name zeroed; self-contained data references; the media headers; the
//! timing, sync and sample-group tables; `QuickTime`'s track aperture (`tapt`); the sample
//! descriptions (`entries`). Everything else (`udta`, `meta`, `uuid`, track references, `iods`,
//! optional tables, unknown boxes) becomes `free` with its payload zeroed, and so does every track
//! that is neither video nor sound (data, timed metadata, timecode, text). A movie extends box
//! (`mvex`, fragmented MP4) is refused.

use super::boxes::{self, BoxHeader};
use super::entries;
use super::samples::{self, Extent, Offsets, Sizes, Tables};
use crate::av_containers::{AvError, UnsupportedMedia, patch::Patch};

/// Boxes that are padding already: their payload is zeroed, their type kept.
const PADDING: [&[u8; 4]; 3] = [b"free", b"skip", b"wide"];
/// Chunks across all kept tracks, at most (each is an extent held in memory).
const MAX_MOVIE_CHUNKS: usize = 1 << 20;
/// Sample-group types kept, with their entry size: roll and pre-roll distances (AAC, Opus),
/// sync and random-access points.
const SAMPLE_GROUPS: [(&[u8; 4], usize); 5] = [
    (b"roll", 2),
    (b"prol", 2),
    (b"sync", 1),
    (b"rap ", 1),
    (b"tele", 1),
];

/// Refuses a second copy of a box that must appear once.
fn once(repeated: bool) -> Result<(), AvError> {
    if repeated {
        Err(AvError::Malformed)
    } else {
        Ok(())
    }
}

/// What the walk found in the movie.
pub(super) struct Movie {
    /// The kept tracks' chunks, file offsets.
    pub(super) extents: Vec<Extent>,
    /// Samples in kept tracks.
    pub(super) samples: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Media {
    Video,
    Sound,
}

/// The walk over one `moov` held in `buffer`, which starts at file offset `base`.
pub(super) struct Walk<'a, 'p> {
    pub(super) buffer: &'a [u8],
    base: u64,
    pub(super) patch: &'p mut Patch,
}

impl<'a> Walk<'a, '_> {
    pub(super) fn file(&self, at: usize) -> u64 {
        self.base + at as u64
    }

    /// A box becomes `free`, its payload (a `uuid` box's user type included) zeroed.
    pub(super) fn neutralize(&mut self, header: &BoxHeader) -> Result<(), AvError> {
        if !PADDING.contains(&&header.kind) {
            self.patch.replace(self.file(header.at + 4), b"free");
        }
        self.zero(header.fields_end, header.end)
    }

    /// Zeroes `from..to`; a range that runs backwards is malformed.
    pub(super) fn zero(&mut self, from: usize, to: usize) -> Result<(), AvError> {
        let length = to.checked_sub(from).ok_or(AvError::Malformed)?;
        self.patch.zero(self.file(from), length as u64);
        Ok(())
    }

    pub(super) fn children(
        &self,
        header: &BoxHeader,
        skip: usize,
    ) -> Result<Vec<BoxHeader>, AvError> {
        boxes::children(self.buffer, header.payload + skip, header.end)
    }

    /// A full box's version, from its first payload byte.
    fn version(&self, header: &BoxHeader) -> Result<u64, AvError> {
        if header.payload >= header.end {
            return Err(AvError::Malformed);
        }
        boxes::be::<1>(self.buffer, header.payload)
    }

    /// A full box's payload length (version and flags included).
    fn length(header: &BoxHeader) -> usize {
        header.end - header.payload
    }

    /// A box whose payload must be exactly `expected` bytes long.
    fn exactly(header: &BoxHeader, expected: usize) -> Result<(), AvError> {
        if Self::length(header) == expected {
            Ok(())
        } else {
            Err(AvError::Malformed)
        }
    }

    /// A full box of `count` entries of `entry` bytes after its version, flags and count.
    fn table(&self, header: &BoxHeader, entry: usize) -> Result<(), AvError> {
        let count = boxes::be::<4>(self.buffer, header.payload + 4)?;
        let count = usize::try_from(count).map_err(|_| AvError::Malformed)?;
        let expected = count
            .checked_mul(entry)
            .and_then(|bytes| bytes.checked_add(8))
            .ok_or(AvError::Malformed)?;
        Self::exactly(header, expected)
    }

    /// Zeroes the creation and modification times of `mvhd`, `tkhd` or `mdhd`, whose payload is
    /// exactly `lengths.0` bytes in version 0 and `lengths.1` in version 1.
    fn times(&mut self, header: &BoxHeader, lengths: (usize, usize)) -> Result<(), AvError> {
        let (width, length) = match self.version(header)? {
            0 => (4, lengths.0),
            1 => (8, lengths.1),
            _ => return Err(AvError::Malformed),
        };
        Self::exactly(header, length)?;
        let from = header.payload + 4;
        self.zero(from, from + 2 * width)
    }

    /// Zeroes a handler's `QuickTime` manufacturer, flags and name, keeping its type.
    fn handler(&mut self, header: &BoxHeader) -> Result<(), AvError> {
        let version_and_flags = self.buffer.get(header.payload..header.payload + 4);
        if Self::length(header) < 24 || version_and_flags != Some(&[0, 0, 0, 0]) {
            return Err(AvError::Malformed);
        }
        self.zero(header.payload + 12, header.end)
    }

    fn movie(&mut self, moov: &BoxHeader) -> Result<Movie, AvError> {
        let mut found = Movie {
            extents: Vec::new(),
            samples: 0,
        };
        let mut header_seen = false;
        for child in self.children(moov, 0)? {
            match &child.kind {
                b"mvhd" if !header_seen => {
                    header_seen = true;
                    self.times(&child, (100, 112))?;
                }
                b"trak" => {
                    if let Some((extents, samples)) = self.track(&child)? {
                        found.extents.extend(extents);
                        found.samples += samples;
                        if found.extents.len() > MAX_MOVIE_CHUNKS {
                            return Err(AvError::Malformed);
                        }
                    }
                }
                b"mvhd" => return Err(AvError::Malformed),
                b"mvex" => return Err(AvError::Unsupported(UnsupportedMedia::Fragmented)),
                _ => self.neutralize(&child)?,
            }
        }
        if !header_seen {
            return Err(AvError::Malformed);
        }
        Ok(found)
    }

    /// A kept track's extents and sample count; `None` for a track made `free`.
    fn track(&mut self, trak: &BoxHeader) -> Result<Option<(Vec<Extent>, u64)>, AvError> {
        let children = self.children(trak, 0)?;
        let Some(kind) = self.media_kind(&children)? else {
            self.neutralize(trak)?;
            return Ok(None);
        };
        let mut tables = None;
        for child in &children {
            match &child.kind {
                b"tkhd" => self.times(child, (84, 96))?,
                b"edts" => self.edits(child)?,
                b"tapt" => self.aperture(child)?,
                b"mdia" => tables = Some(self.mdia(child, kind)?),
                _ => self.neutralize(child)?,
            }
        }
        let tables = tables.ok_or(AvError::Malformed)?;
        samples::extents(&tables).map(Some)
    }

    /// Video or sound, from the track's one media box and its one handler; `None` for any
    /// other track.
    fn media_kind(&self, children: &[BoxHeader]) -> Result<Option<Media>, AvError> {
        let mut found = children.iter().filter(|child| &child.kind == b"mdia");
        let (Some(mdia), None) = (found.next(), found.next()) else {
            return Err(AvError::Malformed);
        };
        let handlers: Vec<BoxHeader> = self
            .children(mdia, 0)?
            .into_iter()
            .filter(|child| &child.kind == b"hdlr")
            .collect();
        let [hdlr] = handlers.as_slice() else {
            return Err(AvError::Malformed);
        };
        if Self::length(hdlr) < 24 {
            return Err(AvError::Malformed);
        }
        Ok(match &self.buffer[hdlr.payload + 8..hdlr.payload + 12] {
            b"vide" => Some(Media::Video),
            b"soun" => Some(Media::Sound),
            _ => None,
        })
    }

    /// Edit lists, at their exact length; anything else in `edts` goes.
    fn edits(&mut self, edts: &BoxHeader) -> Result<(), AvError> {
        for child in self.children(edts, 0)? {
            if &child.kind == b"elst" {
                let entry = if self.version(&child)? == 1 { 20 } else { 12 };
                self.table(&child, entry)?;
            } else {
                self.neutralize(&child)?;
            }
        }
        Ok(())
    }

    /// `QuickTime`'s track aperture: clean, production and encoded dimensions, each a full box
    /// of two fixed-point numbers.
    fn aperture(&mut self, tapt: &BoxHeader) -> Result<(), AvError> {
        for child in self.children(tapt, 0)? {
            if matches!(&child.kind, b"clef" | b"prof" | b"enof") {
                Self::exactly(&child, 12)?;
            } else {
                self.neutralize(&child)?;
            }
        }
        Ok(())
    }

    fn mdia(&mut self, mdia: &BoxHeader, kind: Media) -> Result<Tables<'a>, AvError> {
        let mut tables = None;
        for child in self.children(mdia, 0)? {
            match &child.kind {
                b"mdhd" => self.times(&child, (24, 36))?,
                b"hdlr" => self.handler(&child)?,
                // An extended language tag ("en-US"), at most 16 bytes after version and flags.
                b"elng" if Self::length(&child) <= 4 + 16 => {}
                b"minf" if tables.is_none() => tables = Some(self.minf(&child, kind)?),
                b"minf" => return Err(AvError::Malformed),
                _ => self.neutralize(&child)?,
            }
        }
        tables.ok_or(AvError::Malformed)
    }

    fn minf(&mut self, minf: &BoxHeader, kind: Media) -> Result<Tables<'a>, AvError> {
        let mut tables = None;
        for child in self.children(minf, 0)? {
            match &child.kind {
                b"vmhd" => Self::exactly(&child, 12)?,
                b"smhd" => Self::exactly(&child, 8)?,
                b"hdlr" => self.handler(&child)?,
                b"dinf" => self.data_information(&child)?,
                b"stbl" if tables.is_none() => tables = Some(self.sample_table(&child, kind)?),
                b"stbl" => return Err(AvError::Malformed),
                _ => self.neutralize(&child)?,
            }
        }
        tables.ok_or(AvError::Malformed)
    }

    /// Only self-contained data references: samples in another file are refused.
    fn data_information(&mut self, dinf: &BoxHeader) -> Result<(), AvError> {
        for child in self.children(dinf, 0)? {
            if &child.kind != b"dref" {
                self.neutralize(&child)?;
                continue;
            }
            for entry in self.children(&child, 8)? {
                // A `uuid` entry's user type would be kept unchecked.
                if Self::length(&entry) < 4 || &entry.kind == b"uuid" {
                    return Err(AvError::Malformed);
                }
                let flags = boxes::be::<3>(self.buffer, entry.payload + 1)?;
                if flags & 1 == 0 {
                    return Err(AvError::Unsupported(UnsupportedMedia::Container));
                }
                // An alias or URL after the flags names a place: zeroed.
                self.zero(entry.payload + 4, entry.end)?;
            }
        }
        Ok(())
    }

    fn sample_table(&mut self, stbl: &BoxHeader, kind: Media) -> Result<Tables<'a>, AvError> {
        let buffer: &'a [u8] = self.buffer;
        let mut tables = Tables::default();
        for child in self.children(stbl, 0)? {
            // A table's entries, after its version and flags.
            let entries = || {
                buffer
                    .get(child.payload + 4..child.end)
                    .ok_or(AvError::Malformed)
            };
            match &child.kind {
                b"stsd" => entries::descriptions(self, &child, kind)?,
                // One table of each kind: a second copy would be kept unchecked.
                b"stsc" => once(tables.to_chunk.replace(entries()?).is_some())?,
                b"stsz" => once(tables.sizes.replace(Sizes::Plain(entries()?)).is_some())?,
                b"stz2" => once(tables.sizes.replace(Sizes::Compact(entries()?)).is_some())?,
                b"stco" => once(tables.offsets.replace(Offsets::Short(entries()?)).is_some())?,
                b"co64" => once(tables.offsets.replace(Offsets::Long(entries()?)).is_some())?,
                b"stts" | b"ctts" => self.table(&child, 8)?,
                b"stss" | b"stps" => self.table(&child, 4)?,
                b"cslg" => {
                    let length = if self.version(&child)? == 1 { 44 } else { 24 };
                    Self::exactly(&child, length)?;
                }
                b"sbgp" => self.sample_to_group(&child)?,
                b"sgpd" => self.group_description(&child)?,
                _ => self.neutralize(&child)?,
            }
        }
        Ok(tables)
    }

    /// Sample-to-group: type, (version 1) parameter, count, eight bytes an entry.
    fn sample_to_group(&mut self, sbgp: &BoxHeader) -> Result<(), AvError> {
        let skip = if self.version(sbgp)? == 1 { 8 } else { 4 };
        let count = boxes::be::<4>(self.buffer, sbgp.payload + 4 + skip)?;
        let count = usize::try_from(count).map_err(|_| AvError::Malformed)?;
        let expected = count
            .checked_mul(8)
            .and_then(|bytes| bytes.checked_add(8 + skip))
            .ok_or(AvError::Malformed)?;
        Self::exactly(sbgp, expected)
    }

    /// A sample group description of a known type, its entries at their fixed size; any other
    /// group goes.
    fn group_description(&mut self, sgpd: &BoxHeader) -> Result<(), AvError> {
        let version = self.version(sgpd)?;
        let kind = self
            .buffer
            .get(sgpd.payload + 4..sgpd.payload + 8)
            .ok_or(AvError::Malformed)?;
        let Some(&(_, entry)) = SAMPLE_GROUPS
            .iter()
            .find(|(known, _)| kind == known.as_slice())
        else {
            return self.neutralize(sgpd);
        };
        // Version 1 adds the default entry length, version 2 the default description index.
        let header = match version {
            0 => 12,
            1 | 2 => {
                let declared = boxes::be::<4>(self.buffer, sgpd.payload + 8)?;
                if declared != entry as u64 {
                    return Err(AvError::Malformed);
                }
                if version == 1 { 16 } else { 20 }
            }
            _ => return Err(AvError::Malformed),
        };
        let count = boxes::be::<4>(self.buffer, sgpd.payload + header - 4)?;
        let count = usize::try_from(count).map_err(|_| AvError::Malformed)?;
        let expected = count
            .checked_mul(entry)
            .and_then(|bytes| bytes.checked_add(header))
            .ok_or(AvError::Malformed)?;
        Self::exactly(sgpd, expected)
    }
}

/// Walks the `moov` in `buffer` (starting at file offset `base`), adding its edits to `patch`.
pub(super) fn walk(buffer: &[u8], base: u64, patch: &mut Patch) -> Result<Movie, AvError> {
    let moov = boxes::header(buffer, 0, buffer.len())?;
    if &moov.kind != b"moov" || moov.end != buffer.len() {
        return Err(AvError::Malformed);
    }
    Walk {
        buffer,
        base,
        patch,
    }
    .movie(&moov)
}
