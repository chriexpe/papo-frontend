//! Shared attachment classification and media geometry; native code measures, decodes and draws.
use crate::error::FfiError;
use papo_sdk_ui as ui;
/// Shared semantic attachment classification.
#[derive(Clone, uniffi::Enum)]
pub enum FfiAttachmentKind {
    Image,
    Gif,
    Video,
    Audio,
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
/// Shared interpretation of backend moderation evidence.
#[derive(Clone, uniffi::Enum)]
pub enum FfiModeration {
    Pending,
    Clean,
    Sensitive,
    Blocked,
    Failed,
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
    Exact { width_px: u32, height_px: u32 },
    Shape { width_px: u32, height_px: u32 },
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
            _ => return Err(FfiError::InvalidInput),
        })
    }
}
/// Shared draw fit for the reserved media box.
#[derive(Clone, uniffi::Enum)]
pub enum FfiMediaFit {
    Fill,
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
    Small,
    Medium,
    Large,
    Custom {
        max_width_pt: u16,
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
    pub max_width_pt: f32,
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
    pub width_pt: f32,
    pub height_pt: f32,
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
pub fn attachment_kind(
    mime: String,
    file_name: Option<String>,
    size_bytes: Option<u64>,
) -> FfiAttachmentKind {
    ui::AttachmentKind::from_file(&mime, file_name.as_deref(), size_bytes).into()
}
#[uniffi::export]
/// Applies shared media-size settings within native measured content bounds.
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
pub fn media_box(size: FfiMediaSize, bounds: FfiMediaBounds) -> Result<FfiMediaBox, FfiError> {
    Ok(ui::media_box(size.try_into()?, bounds.try_into()?).into())
}
/// One shared album cell in logical points.
#[derive(Clone, uniffi::Record)]
pub struct FfiAlbumCell {
    pub x_pt: f32,
    pub y_pt: f32,
    pub width_pt: f32,
    pub height_pt: f32,
}
/// Shared bounded album arrangement and overflow count.
#[derive(Clone, uniffi::Record)]
pub struct FfiAlbumLayout {
    pub bounds: FfiMediaBox,
    pub cells: Vec<FfiAlbumCell>,
    pub shown: u64,
    pub more: u64,
}
#[uniffi::export]
/// Returns the shared bounded album cell layout and hidden-item count.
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
    pub needed_long_px: f32,
    pub sharp_enough: bool,
}
#[uniffi::export]
/// Resolves the shared picture-sharpness classification at the native draw size.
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
