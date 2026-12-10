//! Shared attachment classification and media geometry; native code measures, decodes and draws.
use crate::error::FfiError;
use papo_sdk_ui as ui;
/// Shared semantic attachment classification.
#[derive(Clone, uniffi::Enum)]
pub enum FfiAttachmentKind {
    /// A still picture admitted by shared attachment classification.
    Image,
    /// An animated GIF admitted by shared attachment classification.
    Gif,
    /// A video clip.
    Video,
    /// Audio media.
    Audio,
    /// An ordinary file without a richer media presentation.
    File,
}
impl From<ui::AttachmentKind> for FfiAttachmentKind {
    fn from(value: ui::AttachmentKind) -> Self {
        match value {
            ui::AttachmentKind::Image => Self::Image,
            ui::AttachmentKind::Gif => Self::Gif,
            ui::AttachmentKind::Video => Self::Video,
            ui::AttachmentKind::Audio => Self::Audio,
            _ => Self::File,
        }
    }
}
/// The bounded header length accepted by the shared local attachment preview rule.
#[uniffi::export]
#[must_use]
pub fn attachment_preview_head_bytes() -> u32 {
    u32::try_from(ui::ATTACHMENT_PREVIEW_HEAD_BYTES).unwrap_or(u32::MAX)
}

/// Translates the existing shared local-file preview classification; this does not inspect or admit
/// media for editing. `name` is the displayed prospective filename and `size_bytes` the file size.
#[uniffi::export]
#[must_use]
#[allow(
    clippy::needless_pass_by_value,
    reason = "Borrowed slices change this generated Kotlin parameter from ByteArray to ByteBuffer."
)]
pub fn classify_attachment_preview(
    head: Vec<u8>,
    size_bytes: u64,
    name: &str,
) -> FfiAttachmentKind {
    ui::classify_attachment_preview(&head, size_bytes, name).into()
}

/// Shared interpretation of backend moderation evidence.
#[derive(Clone, uniffi::Enum)]
pub enum FfiModeration {
    /// Backend review is still pending.
    Pending,
    /// Backend evidence marks the media clean.
    Clean,
    /// Backend evidence marks the media sensitive.
    Sensitive,
    /// Backend evidence blocks media display.
    Blocked,
    /// Backend moderation processing failed.
    Failed,
    /// No recognized moderation evidence is available.
    Unknown,
}
impl From<ui::Moderation> for FfiModeration {
    fn from(value: ui::Moderation) -> Self {
        match value {
            ui::Moderation::Pending => Self::Pending,
            ui::Moderation::Clean => Self::Clean,
            ui::Moderation::Sensitive => Self::Sensitive,
            ui::Moderation::Blocked => Self::Blocked,
            ui::Moderation::Failed => Self::Failed,
            _ => Self::Unknown,
        }
    }
}
/// Exact, shape-only or unknown media size evidence.
#[derive(Clone, uniffi::Enum)]
pub enum FfiMediaSize {
    /// The media's own dimensions; shared layout does not enlarge beyond them.
    Exact {
        /// Intrinsic width in pixels; zero is interpreted as unknown size.
        width_px: u32,
        /// Intrinsic height in pixels; zero is interpreted as unknown size.
        height_px: u32,
    },
    /// Only an aspect ratio is known, such as a thumbnail of a larger original.
    Shape {
        /// Nonzero width defining the aspect ratio.
        width_px: u32,
        /// Nonzero height defining the aspect ratio.
        height_px: u32,
    },
    /// No usable dimension evidence; shared layout chooses its unknown-size box.
    Unknown,
}
impl From<ui::MediaSize> for FfiMediaSize {
    fn from(value: ui::MediaSize) -> Self {
        match value {
            ui::MediaSize::Exact {
                width_px,
                height_px,
            } => Self::Exact {
                width_px,
                height_px,
            },
            ui::MediaSize::Shape {
                width_px,
                height_px,
            } => Self::Shape {
                width_px,
                height_px,
            },
            ui::MediaSize::Unknown => Self::Unknown,
        }
    }
}
impl TryFrom<FfiMediaSize> for ui::MediaSize {
    type Error = FfiError;
    fn try_from(value: FfiMediaSize) -> Result<Self, Self::Error> {
        Ok(match value {
            FfiMediaSize::Exact {
                width_px,
                height_px,
            } => Self::exact(width_px, height_px),
            FfiMediaSize::Shape {
                width_px,
                height_px,
            } if width_px != 0 && height_px != 0 => Self::Shape {
                width_px,
                height_px,
            },
            FfiMediaSize::Unknown => Self::Unknown,
            FfiMediaSize::Shape { .. } => return Err(FfiError::InvalidInput),
        })
    }
}
/// Shared draw fit for the reserved media box.
#[derive(Clone, uniffi::Enum)]
pub enum FfiMediaFit {
    /// Cover the reserved box, cropping album cells where required.
    Fill,
    /// Fit the media inside the reserved box without cropping unknown dimensions.
    Letterbox,
}
impl From<ui::MediaFit> for FfiMediaFit {
    fn from(value: ui::MediaFit) -> Self {
        match value {
            ui::MediaFit::Fill => Self::Fill,
            ui::MediaFit::Letterbox => Self::Letterbox,
        }
    }
}
impl From<FfiMediaFit> for ui::MediaFit {
    fn from(value: FfiMediaFit) -> Self {
        match value {
            FfiMediaFit::Fill => Self::Fill,
            FfiMediaFit::Letterbox => Self::Letterbox,
        }
    }
}
/// Native size preference interpreted by shared media geometry.
#[derive(Clone, uniffi::Enum)]
pub enum FfiMediaSizeSetting {
    /// Shared small preset for the requested attachment or embed family.
    Small,
    /// Shared medium preset for the requested attachment or embed family.
    Medium,
    /// Shared large preset for the requested attachment or embed family.
    Large,
    /// Custom bounds normalized to the shared slider range and step.
    Custom {
        /// Requested maximum width in logical points.
        max_width_pt: u16,
        /// Requested maximum height in logical points.
        max_height_pt: u16,
    },
}
impl From<FfiMediaSizeSetting> for ui::MediaSizeSetting {
    fn from(value: FfiMediaSizeSetting) -> Self {
        match value {
            FfiMediaSizeSetting::Small => Self::Small,
            FfiMediaSizeSetting::Medium => Self::Medium,
            FfiMediaSizeSetting::Large => Self::Large,
            FfiMediaSizeSetting::Custom {
                max_width_pt,
                max_height_pt,
            } => Self::custom(max_width_pt, max_height_pt),
        }
    }
}
impl From<FfiMediaSizeSetting> for ui::EmbedSizeSetting {
    fn from(value: FfiMediaSizeSetting) -> Self {
        match value {
            FfiMediaSizeSetting::Small => Self::Small,
            FfiMediaSizeSetting::Medium => Self::Medium,
            FfiMediaSizeSetting::Large => Self::Large,
            FfiMediaSizeSetting::Custom {
                max_width_pt,
                max_height_pt,
            } => Self::custom(max_width_pt, max_height_pt),
        }
    }
}
/// Native measured maximum dimensions in logical points.
#[derive(Clone, uniffi::Record)]
pub struct FfiMediaBounds {
    /// Finite, positive maximum width in logical points.
    pub max_width_pt: f32,
    /// Finite, positive maximum height in logical points.
    pub max_height_pt: f32,
}
impl TryFrom<FfiMediaBounds> for ui::MediaBounds {
    type Error = FfiError;
    fn try_from(value: FfiMediaBounds) -> Result<Self, Self::Error> {
        if !positive(value.max_width_pt) || !positive(value.max_height_pt) {
            return Err(FfiError::InvalidInput);
        }
        Ok(Self {
            max_width_pt: value.max_width_pt,
            max_height_pt: value.max_height_pt,
        })
    }
}
/// Reserved shared media geometry and fit.
#[derive(Clone, uniffi::Record)]
pub struct FfiMediaBox {
    /// Shared reserved width in logical points.
    pub width_pt: f32,
    /// Shared reserved height in logical points.
    pub height_pt: f32,
    /// How the native image or video is drawn inside the reserved box.
    pub fit: FfiMediaFit,
}
impl From<ui::MediaBox> for FfiMediaBox {
    fn from(value: ui::MediaBox) -> Self {
        Self {
            width_pt: value.width_pt,
            height_pt: value.height_pt,
            fit: value.fit.into(),
        }
    }
}
pub(crate) fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}
#[uniffi::export]
/// Classifies an attachment with the shared filename, MIME and byte-size rules.
#[must_use]
pub fn attachment_kind(
    mime: &str,
    file_name: &Option<String>,
    size_bytes: Option<u64>,
) -> FfiAttachmentKind {
    ui::AttachmentKind::from_file(mime, file_name.as_deref(), size_bytes).into()
}
#[uniffi::export]
/// Applies shared media-size settings within native measured content bounds.
///
/// # Errors
/// Returns `FfiError::InvalidInput` for nonfinite or nonpositive column width or height cap.
pub fn media_bounds(
    setting: FfiMediaSizeSetting,
    column_width_pt: f32,
    height_cap_pt: f32,
) -> Result<FfiMediaBounds, FfiError> {
    if !positive(column_width_pt) || !positive(height_cap_pt) {
        return Err(FfiError::InvalidInput);
    }
    let value = ui::MediaBounds::new(setting.into(), column_width_pt, height_cap_pt);
    Ok(FfiMediaBounds {
        max_width_pt: value.max_width_pt,
        max_height_pt: value.max_height_pt,
    })
}
#[uniffi::export]
/// Applies shared embed-size settings within native measured content bounds.
///
/// # Errors
/// Returns `FfiError::InvalidInput` for nonfinite or nonpositive column width or height cap.
pub fn embed_bounds(
    setting: FfiMediaSizeSetting,
    column_width_pt: f32,
    height_cap_pt: f32,
) -> Result<FfiMediaBounds, FfiError> {
    if !positive(column_width_pt) || !positive(height_cap_pt) {
        return Err(FfiError::InvalidInput);
    }
    let setting: ui::EmbedSizeSetting = setting.into();
    let value = ui::MediaBounds::of_max_size(setting.max_size_pt(), column_width_pt, height_cap_pt);
    Ok(FfiMediaBounds {
        max_width_pt: value.max_width_pt,
        max_height_pt: value.max_height_pt,
    })
}
#[uniffi::export]
/// Returns shared aspect and fitting geometry for the supplied size evidence.
///
/// # Errors
/// Returns `FfiError::InvalidInput` for a zero shape dimension or nonfinite/nonpositive bounds.
pub fn media_box(size: FfiMediaSize, bounds: FfiMediaBounds) -> Result<FfiMediaBox, FfiError> {
    Ok(ui::media_box(size.try_into()?, bounds.try_into()?).into())
}
/// One shared album cell in logical points.
#[derive(Clone, uniffi::Record)]
pub struct FfiAlbumCell {
    /// Horizontal origin inside the album, in logical points.
    pub x_pt: f32,
    /// Vertical origin inside the album, in logical points.
    pub y_pt: f32,
    /// Cell width in logical points.
    pub width_pt: f32,
    /// Cell height in logical points.
    pub height_pt: f32,
}
/// Shared bounded album arrangement and overflow count.
#[derive(Clone, uniffi::Record)]
pub struct FfiAlbumLayout {
    /// Reserved outer album geometry and draw fit.
    pub bounds: FfiMediaBox,
    /// Visible media cells in original attachment order.
    pub cells: Vec<FfiAlbumCell>,
    /// Number of items represented by visible cells.
    pub shown: u64,
    /// Number of additional items represented by the overflow affordance.
    pub more: u64,
}
#[uniffi::export]
/// Returns the shared bounded album cell layout and hidden-item count.
///
/// # Errors
/// Returns `FfiError::InvalidInput` if either layout bound is nonfinite or nonpositive.
pub fn album_layout(
    count: u32,
    bounds: FfiMediaBounds,
) -> Result<Option<FfiAlbumLayout>, FfiError> {
    let bounds = bounds.try_into()?;
    Ok(ui::AlbumLayout::for_count(count as usize).map(|layout| {
        let bounds = layout.album_box(bounds);
        FfiAlbumLayout {
            cells: layout
                .cells(bounds)
                .into_iter()
                .map(|cell| FfiAlbumCell {
                    x_pt: cell.x_pt,
                    y_pt: cell.y_pt,
                    width_pt: cell.width_pt,
                    height_pt: cell.height_pt,
                })
                .collect(),
            bounds: bounds.into(),
            shown: layout.shown() as u64,
            more: layout.more() as u64,
        }
    }))
}
/// Shared indication of whether the native decoded picture is large enough.
#[derive(Clone, uniffi::Record)]
pub struct FfiPictureSharpness {
    /// Required decoded long side in pixels at this box size and device scale.
    pub needed_long_px: f32,
    /// Whether the supplied decoded dimensions meet the shared sharpness threshold.
    pub sharp_enough: bool,
}
#[uniffi::export]
/// Resolves the shared picture-sharpness classification at the native draw size.
///
/// # Errors
/// Returns `FfiError::InvalidInput` for a zero shape dimension or nonfinite/nonpositive
/// draw dimensions or device scale.
pub fn picture_sharpness(
    size: FfiMediaSize,
    box_width_pt: f32,
    box_height_pt: f32,
    fit: FfiMediaFit,
    scale: f32,
    decoded_width_px: u32,
    decoded_height_px: u32,
) -> Result<FfiPictureSharpness, FfiError> {
    if !positive(box_width_pt) || !positive(box_height_pt) || !positive(scale) {
        return Err(FfiError::InvalidInput);
    }
    let fit = fit.into();
    Ok(FfiPictureSharpness {
        needed_long_px: ui::needed_long_px(
            box_width_pt,
            box_height_pt,
            fit,
            ui::aspect_of(size.try_into()?),
            scale,
        ),
        sharp_enough: ui::sharp_enough(
            (decoded_width_px, decoded_height_px),
            box_width_pt,
            box_height_pt,
            fit,
            scale,
        ),
    })
}
