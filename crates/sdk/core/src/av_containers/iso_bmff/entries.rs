//! Sample descriptions (`stsd`): each entry's fixed fields stay, with the `QuickTime` vendor code
//! (`appl` on an iPhone) and a visual entry's compressor name zeroed; then its children.
//!
//! Children are kept, made `free`, or refused: the codec's own configuration (`avcC`, `hvcC`,
//! `esds`, `dOps` and kin) is kept as written; aspect, colour and HDR boxes are kept at their
//! exact lengths; a FLAC configuration (`dfLa`) keeps `STREAMINFO` and its seek table, its
//! comments and pictures becoming padding (`codec_config`); `QuickTime`'s `wave` is walked; user
//! data and `uuid` boxes become `free`. Any other child is a configuration this walker does not
//! know, so the file is refused ([`UnsupportedMedia::Codec`]) rather than sent without it or with
//! it unchecked; so is encrypted media (`sinf`).

use super::boxes::{self, BoxHeader};
use super::movie::{Media, Walk};
use crate::av_containers::{AvError, UnsupportedMedia, codec_config};

/// Codec configurations kept as written: the codec needs them, and their bytes are the codec's.
const CODEC_CONFIG: [&[u8; 4]; 25] = [
    b"avcC", b"hvcC", b"lhvC", b"vvcC", b"av1C", b"vpcC", b"dvcC", b"dvvC", b"dvwC", b"esds",
    b"dOps", b"alac", b"dac3", b"dec3", b"dac4", b"dmlp", b"ddts", b"mhaC", b"iacb", b"pcmC",
    b"glbl", b"ARES", b"chnl", b"chan", b"SA3D",
];

/// 3GPP codec configurations (AMR `damr`, H.263 `d263`): a four-byte vendor code, zeroed, then
/// fixed fields.
const VENDOR_CONFIG: [(&[u8; 4], usize); 2] = [(b"damr", 9), (b"d263", 7)];

/// Display boxes with a fixed payload length: pixel aspect, clean aperture, field order, gamma,
/// mastering display, content light level, ambient viewing environment (iPhone HDR), stereo
/// layout (a full box of one byte), and the bitrate box.
const DISPLAY: [(&[u8; 4], usize); 9] = [
    (b"btrt", 12),
    (b"pasp", 8),
    (b"clap", 32),
    (b"fiel", 2),
    (b"gama", 4),
    (b"mdcv", 24),
    (b"clli", 4),
    (b"amve", 8),
    (b"st3d", 5),
];

/// Children that are user data: made `free`.
const USER_DATA: [&[u8; 4]; 5] = [b"uuid", b"udta", b"meta", b"free", b"skip"];

/// Walks every entry of a sample description box.
pub(super) fn descriptions(
    walk: &mut Walk<'_, '_>,
    stsd: &BoxHeader,
    kind: Media,
) -> Result<(), AvError> {
    for entry in walk.children(stsd, 8)? {
        // After the reserved bytes and data reference index: version, revision, vendor.
        let vendor = entry.payload + 12;
        if vendor + 4 > entry.end {
            return Err(AvError::Malformed);
        }
        walk.zero(vendor, vendor + 4)?;
        let children_at = match kind {
            Media::Video => {
                // Reserved and data reference (8), pre-defined (16), size and resolution (16),
                // frame count (2): then the 32-byte compressor name, depth, pre-defined.
                let name = entry.payload + 42;
                if name + 36 > entry.end {
                    return Err(AvError::Malformed);
                }
                walk.zero(name, name + 32)?;
                name + 36
            }
            Media::Sound => {
                let version = boxes::be::<2>(walk.buffer, entry.payload + 8)?;
                entry.payload
                    + match version {
                        0 => 28,
                        1 => 44,
                        2 => 64,
                        _ => return Err(AvError::Malformed),
                    }
            }
        };
        if children_at > entry.end {
            return Err(AvError::Malformed);
        }
        for child in children_with_terminator(walk.buffer, children_at, entry.end)? {
            entry_child(walk, &child)?;
        }
    }
    Ok(())
}

/// The boxes from `from` to `to`, where `QuickTime` may end the list with four zero bytes.
fn children_with_terminator(
    buffer: &[u8],
    from: usize,
    to: usize,
) -> Result<Vec<BoxHeader>, AvError> {
    let terminated = to >= from + 4 && buffer.get(to - 4..to) == Some(&[0, 0, 0, 0]);
    match boxes::children(buffer, from, to) {
        Ok(children) => Ok(children),
        Err(_) if terminated => boxes::children(buffer, from, to - 4),
        Err(error) => Err(error),
    }
}

fn entry_child(walk: &mut Walk<'_, '_>, child: &BoxHeader) -> Result<(), AvError> {
    let length = child.end - child.payload;
    if CODEC_CONFIG.contains(&&child.kind) {
        return Ok(());
    }
    if let Some((_, expected)) = DISPLAY.iter().find(|(kind, _)| *kind == &child.kind) {
        return if length == *expected {
            Ok(())
        } else {
            Err(AvError::Malformed)
        };
    }
    if let Some((_, expected)) = VENDOR_CONFIG.iter().find(|(kind, _)| *kind == &child.kind) {
        if length != *expected {
            return Err(AvError::Malformed);
        }
        return walk.zero(child.payload, child.payload + 4);
    }
    match &child.kind {
        b"colr" => colour(walk.buffer, child),
        b"dfLa" => {
            let blocks = walk
                .buffer
                .get(child.payload + 4..child.end)
                .ok_or(AvError::Malformed)?;
            let base = walk.file(child.payload + 4);
            codec_config::flac_blocks(blocks, base, walk.patch)
        }
        b"wave" => quicktime_wave(walk, child),
        kind if USER_DATA.contains(&kind) => walk.neutralize(child),
        _ => Err(AvError::Unsupported(UnsupportedMedia::Codec)),
    }
}

/// A colour box: `nclx` (primaries, transfer, matrix, range) or `nclc` at their exact length; an
/// ICC profile (`prof`, `rICC`) is kept as the picture's colour profile is in images.
fn colour(buffer: &[u8], colr: &BoxHeader) -> Result<(), AvError> {
    let length = colr.end - colr.payload;
    match buffer.get(colr.payload..colr.payload + 4) {
        Some(b"nclx") if length == 11 => Ok(()),
        Some(b"nclc") if length == 10 => Ok(()),
        Some(b"prof" | b"rICC") => Ok(()),
        _ => Err(AvError::Malformed),
    }
}

/// `QuickTime`'s sound `wave` box: the original format, the codec's configuration, the byte order,
/// and a terminator.
fn quicktime_wave(walk: &mut Walk<'_, '_>, wave: &BoxHeader) -> Result<(), AvError> {
    for child in children_with_terminator(walk.buffer, wave.payload, wave.end)? {
        let length = child.end - child.payload;
        match &child.kind {
            b"frma" if length == 4 => {}
            b"enda" if length == 2 => {}
            // The `mp4a` atom inside `wave` holds only a reserved word.
            b"mp4a" if length <= 4 => {}
            b"\0\0\0\0" if length == 0 => {}
            kind if CODEC_CONFIG.contains(&kind) => {}
            kind if USER_DATA.contains(&kind) => walk.neutralize(&child)?,
            _ => return Err(AvError::Unsupported(UnsupportedMedia::Codec)),
        }
    }
    Ok(())
}
