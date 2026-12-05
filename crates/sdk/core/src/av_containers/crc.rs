//! The three checksums the audio containers carry: Ogg's page CRC-32 and FLAC's frame-header
//! CRC-8 and frame CRC-16. All are MSB-first with a zero start and no final XOR; none is the
//! reflected CRC-32 of `crc32fast`.

/// Ogg's page checksum: polynomial `0x04C11DB7`.
pub(super) fn ogg(bytes: &[u8]) -> u32 {
    ogg_update(0, bytes)
}

/// Continues an Ogg checksum over more bytes.
pub(super) fn ogg_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc = (crc << 8) ^ OGG_TABLE[usize::from((crc >> 24) as u8 ^ byte)];
    }
    crc
}

/// FLAC's frame-header checksum: polynomial `0x07`.
pub(super) fn flac8(bytes: &[u8]) -> u8 {
    bytes
        .iter()
        .fold(0, |crc, &byte| FLAC8_TABLE[usize::from(crc ^ byte)])
}

/// Continues FLAC's frame checksum (polynomial `0x8005`) by one byte. Over a whole frame,
/// footer included, it comes to zero.
pub(super) const fn flac16_step(crc: u16, byte: u8) -> u16 {
    (crc << 8) ^ FLAC16_TABLE[((crc >> 8) as u8 ^ byte) as usize]
}

/// FLAC's frame checksum over `bytes`.
#[cfg(test)]
pub(super) fn flac16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |crc, &byte| flac16_step(crc, byte))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "table indices are below 256"
)]
const OGG_TABLE: [u32; 256] = {
    let mut table = [0_u32; 256];
    let mut index = 0;
    while index < 256 {
        let mut crc = (index as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 0x8000_0000 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x04C1_1DB7
            };
            bit += 1;
        }
        table[index] = crc;
        index += 1;
    }
    table
};

#[expect(
    clippy::cast_possible_truncation,
    reason = "table indices are below 256"
)]
const FLAC8_TABLE: [u8; 256] = {
    let mut table = [0_u8; 256];
    let mut index = 0;
    while index < 256 {
        let mut crc = index as u8;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 0x80 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x07
            };
            bit += 1;
        }
        table[index] = crc;
        index += 1;
    }
    table
};

#[expect(
    clippy::cast_possible_truncation,
    reason = "table indices are below 256"
)]
const FLAC16_TABLE: [u16; 256] = {
    let mut table = [0_u16; 256];
    let mut index = 0;
    while index < 256 {
        let mut crc = (index as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 0x8000 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x8005
            };
            bit += 1;
        }
        table[index] = crc;
        index += 1;
    }
    table
};

#[cfg(test)]
mod tests {
    //! Each checksum against its published check value over "123456789".

    use super::*;

    #[test]
    fn the_check_values_match_their_definitions() {
        assert_eq!(ogg(b"123456789"), 0x89A1_897F);
        assert_eq!(flac8(b"123456789"), 0xF4);
        assert_eq!(flac16(b"123456789"), 0xFEE8);
    }

    #[test]
    fn a_frame_with_its_crc16_appended_sums_to_zero() {
        let mut frame = b"frame bytes".to_vec();
        frame.extend_from_slice(&flac16(&frame).to_be_bytes());
        assert_eq!(flac16(&frame), 0);
    }
}
