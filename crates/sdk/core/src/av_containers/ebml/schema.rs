//! The Matroska keep-list as a table: for each element under each parent, what it may hold.
//!
//! Anything not listed becomes `Void`. Numbers and short text are checked at their own lengths,
//! so nothing can ride inside them; binary elements that belong to the codec (its configuration,
//! a compression header, block additions such as HDR10+ metadata) are kept as written.

#![cfg_attr(
    not(test),
    expect(
        clippy::wildcard_imports,
        reason = "the table names Matroska's IDs as the specification does"
    )
)]

use super::ids::*;

/// What an element may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Rule {
    /// An unsigned or signed integer: at most 8 bytes.
    Integer,
    /// A float: 0, 4 or 8 bytes.
    Float,
    /// Printable ASCII of at most this many bytes, zero padding allowed at its end.
    Text(usize),
    /// The codec's own bytes, kept as written.
    Binary,
    /// Bytes of exactly this length (a `FourCC`).
    Exactly(usize),
    /// Walked by this table.
    Master,
    /// Kept as an element, its content zeroed (a mandatory application name).
    Zeroed,
    /// Refused: the media cannot be sent cleaned (encrypted content).
    Refused,
    /// Becomes `Void`.
    Void,
}

/// What `id` may be inside `parent`.
#[expect(
    clippy::match_same_arms,
    reason = "one arm per parent and kind keeps the keep-list reviewable against the specification"
)]
pub(super) fn rule(parent: u32, id: u32) -> Rule {
    match (parent, id) {
        (
            EBML,
            EBML_VERSION
            | EBML_READ_VERSION
            | EBML_MAX_ID_LENGTH
            | EBML_MAX_SIZE_LENGTH
            | DOC_TYPE_VERSION
            | DOC_TYPE_READ_VERSION,
        ) => Rule::Integer,
        (EBML, DOC_TYPE) => Rule::Text(8),
        (INFO, TIMESTAMP_SCALE) => Rule::Integer,
        (INFO, DURATION) => Rule::Float,
        (INFO, MUXING_APP | WRITING_APP) => Rule::Zeroed,
        (TRACK_ENTRY, id) => track_field(id),
        (BLOCK_ADDITION_MAPPING, BLOCK_ADD_ID_VALUE | BLOCK_ADD_ID_TYPE) => Rule::Integer,
        (BLOCK_ADDITION_MAPPING, BLOCK_ADD_ID_EXTRA_DATA) => Rule::Binary,
        (VIDEO, id) => video_field(id),
        (COLOUR, MASTERING_METADATA) => Rule::Master,
        (COLOUR, id) if COLOUR_FIELDS.contains(&id) => Rule::Integer,
        (MASTERING_METADATA, id) if MASTERING_FIELDS.contains(&id) => Rule::Float,
        (PROJECTION, PROJECTION_TYPE) => Rule::Integer,
        (PROJECTION, PROJECTION_PRIVATE) => Rule::Binary,
        (PROJECTION, id) if PROJECTION_POSE.contains(&id) => Rule::Float,
        (AUDIO, SAMPLING_FREQUENCY | OUTPUT_SAMPLING_FREQUENCY) => Rule::Float,
        (AUDIO, CHANNELS | BIT_DEPTH | EMPHASIS) => Rule::Integer,
        (CONTENT_ENCODINGS, CONTENT_ENCODING) => Rule::Master,
        (
            CONTENT_ENCODING,
            CONTENT_ENCODING_ORDER | CONTENT_ENCODING_SCOPE | CONTENT_ENCODING_TYPE,
        ) => Rule::Integer,
        (CONTENT_ENCODING, CONTENT_COMPRESSION) => Rule::Master,
        (CONTENT_ENCODING, CONTENT_ENCRYPTION) => Rule::Refused,
        (CONTENT_COMPRESSION, CONTENT_COMP_ALGO) => Rule::Integer,
        (CONTENT_COMPRESSION, CONTENT_COMP_SETTINGS) => Rule::Binary,
        (CUES, CUE_POINT) => Rule::Master,
        (CUE_POINT, CUE_TIME) => Rule::Integer,
        (CUE_POINT, CUE_TRACK_POSITIONS) => Rule::Master,
        (CUE_TRACK_POSITIONS, id) if CUE_POSITION_FIELDS.contains(&id) => Rule::Integer,
        (CUE_TRACK_POSITIONS, CUE_REFERENCE) => Rule::Master,
        (CUE_REFERENCE, CUE_REF_TIME) => Rule::Integer,
        (CLUSTER, TIMESTAMP | POSITION | PREV_SIZE) => Rule::Integer,
        (BLOCK_GROUP, BLOCK_DURATION | REFERENCE_BLOCK | DISCARD_PADDING | CODEC_STATE) => {
            Rule::Integer
        }
        (BLOCK_GROUP, BLOCK_ADDITIONS) => Rule::Master,
        (BLOCK_ADDITIONS, BLOCK_MORE) => Rule::Master,
        (BLOCK_MORE, BLOCK_ADD_ID) => Rule::Integer,
        (BLOCK_MORE, BLOCK_ADDITIONAL) => Rule::Binary,
        _ => Rule::Void,
    }
}

fn track_field(id: u32) -> Rule {
    match id {
        TRACK_NUMBER
        | TRACK_UID
        | TRACK_TYPE
        | FLAG_ENABLED
        | FLAG_DEFAULT
        | FLAG_FORCED
        | FLAG_HEARING_IMPAIRED
        | FLAG_VISUAL_IMPAIRED
        | FLAG_TEXT_DESCRIPTIONS
        | FLAG_ORIGINAL
        | FLAG_COMMENTARY
        | FLAG_LACING
        | MIN_CACHE
        | MAX_CACHE
        | DEFAULT_DURATION
        | DEFAULT_DECODED_FIELD_DURATION
        | MAX_BLOCK_ADDITION_ID
        | CODEC_DELAY
        | SEEK_PRE_ROLL
        | CODEC_DECODE_ALL => Rule::Integer,
        TRACK_TIMESTAMP_SCALE => Rule::Float,
        LANGUAGE => Rule::Text(8),
        LANGUAGE_BCP47 => Rule::Text(35),
        CODEC_ID => Rule::Text(32),
        CODEC_PRIVATE => Rule::Binary,
        VIDEO | AUDIO | CONTENT_ENCODINGS | BLOCK_ADDITION_MAPPING => Rule::Master,
        _ => Rule::Void,
    }
}

fn video_field(id: u32) -> Rule {
    match id {
        PIXEL_WIDTH | PIXEL_HEIGHT | DISPLAY_WIDTH | DISPLAY_HEIGHT | DISPLAY_UNIT
        | ASPECT_RATIO_TYPE | FLAG_INTERLACED | FIELD_ORDER | STEREO_MODE | ALPHA_MODE => {
            Rule::Integer
        }
        id if PIXEL_CROP.contains(&id) => Rule::Integer,
        UNCOMPRESSED_FOURCC => Rule::Exactly(4),
        FRAME_RATE | GAMMA_VALUE => Rule::Float,
        COLOUR | PROJECTION => Rule::Master,
        _ => Rule::Void,
    }
}
