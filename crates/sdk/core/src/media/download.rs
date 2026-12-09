//! Bounded backend and anonymous network fetching; account references and file installation live elsewhere.

use super::{MediaError, MediaSource};
use crate::{Session, generation::Epoch};

pub(super) async fn download(
    session: &Session,
    epoch: &Epoch,
    source: &MediaSource,
) -> Result<papo_api::media::MediaResponse, MediaError> {
    if let MediaSource::External(url) = source {
        return external(&session.client.inner.media, url, &epoch.cancel).await;
    }
    let work = async {
        // One verified client per connection, so one connection pool: a public avatar goes out
        // through its credential-free side.
        let rest = crate::scoped_request::authenticated(session, epoch).await?;
        let response = match source {
            MediaSource::Range {
                source,
                start_bytes,
                end_bytes,
            } => {
                let range = Some(papo_api::media::ByteRange::Bounded {
                    start_bytes: *start_bytes,
                    end_bytes: *end_bytes,
                });
                match source.as_ref() {
                    MediaSource::Blob(id) => rest.media_bytes(id, range).await?,
                    MediaSource::Attachment(id) => rest.attachment_bytes(*id, range).await?,
                    MediaSource::EmbedVideo(id) => rest.embed_video_bytes(*id, range).await?,
                    _ => return Err(MediaError::InvalidData),
                }
            }
            MediaSource::Blob(id) => rest.media_bytes(id, None).await?,
            MediaSource::Attachment(id) => rest.attachment_bytes(*id, None).await?,
            MediaSource::Thumbnail(id) => rest.attachment_thumbnail_bytes(*id).await?,
            MediaSource::EmbedVideo(id) => rest.embed_video_bytes(*id, None).await?,
            MediaSource::EmbedImage { embed, .. } => embed_image(&rest, *embed).await?,
            MediaSource::UserAvatar { user: id } | MediaSource::WebhookAvatar { webhook: id } => {
                rest.avatar_bytes(*id, matches!(source, MediaSource::WebhookAvatar { .. }))
                    .await?
            }
            // The server's metadata read keeps the icon; an emoji comes with its server's list.
            MediaSource::ServerIcon
            | MediaSource::OwnedGif(_)
            | MediaSource::External(_)
            | MediaSource::Emoji { .. } => {
                return Err(MediaError::Unavailable);
            }
        };
        Ok(response)
    };
    tokio::select! {
        biased;
        () = epoch.cancel.cancelled() => Err(crate::ClientError::Superseded.into()),
        result = tokio::time::timeout(session.client.inner.config.request_timeout, work) => result.map_err(|_| crate::ClientError::Timeout)?,
    }
}

/// The relayed picture of embed `id`: `GET /embeds/{id}` carries it as base64 beside the
/// embed's text. Stored MIME metadata identifies the materialized thumbnail the backend
/// prefers over its image; dimensions alone do not establish a stored blob. An embed without
/// relayed bytes is unavailable.
async fn embed_image(
    rest: &papo_api::RestClient,
    id: crate::Uuid,
) -> Result<papo_api::media::MediaResponse, MediaError> {
    use base64::Engine;
    let embed = rest
        .embed(id)
        .await
        .map_err(papo_api::media::MediaError::from)?;
    let encoded = embed.image_data.ok_or(MediaError::Unavailable)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| MediaError::InvalidData)?;
    let mut headers = reqwest::header::HeaderMap::new();
    let content_type = embed
        .thumbnail
        .filter(|thumbnail| thumbnail.mime_type.is_some())
        .or(embed.image)
        .and_then(|picture| picture.mime_type)
        .filter(|mime| mime.starts_with("image/"))
        .and_then(|mime| reqwest::header::HeaderValue::from_str(&mime).ok());
    if let Some(content_type) = content_type {
        headers.insert(reqwest::header::CONTENT_TYPE, content_type);
    }
    Ok(papo_api::media::MediaResponse {
        status: 200,
        bytes,
        headers,
    })
}

pub(super) fn denied(error: &MediaError) -> bool {
    matches!(
        error,
        MediaError::Transport(papo_api::media::MediaError::Api(
            papo_api::Error::Http {
                status: 403 | 404 | 410
            } | papo_api::Error::Problem {
                status: 403 | 404 | 410,
                ..
            }
        ))
    )
}

async fn external(
    store: &super::MediaStore,
    url: &str,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<papo_api::media::MediaResponse, MediaError> {
    let url = url::Url::parse(url).map_err(|_| MediaError::InvalidData)?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(MediaError::InvalidData);
    }
    let work = async {
        let mut response = store
            .anonymous_client()?
            .get(url)
            .send()
            .await
            .map_err(|_| MediaError::Unavailable)?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(MediaError::Unavailable);
        }
        let headers = response.headers().clone();
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| MediaError::Unavailable)?
        {
            if chunk.len() > (100 * 1024 * 1024_usize).saturating_sub(bytes.len()) {
                return Err(MediaError::TooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(papo_api::media::MediaResponse {
            status: 200,
            bytes,
            headers,
        })
    };
    tokio::select! { biased; ()=cancel.cancelled()=>Err(crate::ClientError::Superseded.into()), result=work=>result }
}
