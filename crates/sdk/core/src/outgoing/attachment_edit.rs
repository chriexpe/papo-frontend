//! Applies an attachment's anonymize, turn and crop when its message is enqueued, inspects staged
//! files and prepares fixed-size pictures. The bytes are read from the staged original and the
//! result is staged beside it, through the same bounded slots, digest and fsync as any copy.
//!
//! Each file goes by its magic bytes: a picture through the image path (`images`), audio through
//! the container keep-lists (`av_containers`, its result verified once staged), anything else as
//! it is when anonymizing is only "where supported", and a recognised file that cannot be cleaned
//! is a typed refusal.

use super::{
    AttachmentInspection, ClientError, OutgoingAttachment, OutgoingAttachmentContent,
    OutgoingError, OutgoingMessage, StagedAttachment, Uuid,
    files::{self, Reference},
    persistence::data_root,
};
use crate::{
    Anonymize, AttachmentEdit, CropRect, FixedImage, ImageError, ImageFormat, ImageInfo,
    MediaContainer, Registry, Session,
    av_containers::{self, Check},
    images::{self, FixedUpload},
    random_attachment_name,
};
use papo_api::wire::EmbedInput;
use std::io::{BufReader, Cursor};

/// Attempts at a random name that is not already used by another file of the same message.
const NAME_ATTEMPTS: usize = 8;

impl Registry {
    /// Replaces every edited attachment of `message` with its cleaned or re-encoded copy, renames
    /// it as the edit asks and clears the edit. A failure leaves nothing half applied: the caller
    /// has not committed anything yet.
    pub(super) async fn outgoing_apply_edits(
        &self,
        session: &Session,
        message: &mut OutgoingMessage,
        identity: Uuid,
    ) -> Result<(), OutgoingError> {
        for index in 0..message.attachments.len() {
            if message.attachments[index].edit().is_identity() {
                continue;
            }
            let mut edit = message.attachments[index].take_edit();
            // A random name alone leaves the bytes exactly as they are.
            let mut written = None;
            if edit.rewrites_bytes() {
                let original = self
                    .staged_original(session, &mut message.attachments[index], identity)
                    .await?;
                match self.route(session, &original, edit).await? {
                    Route::AsIs => {
                        edit.anonymize = Anonymize::Off;
                        message.attachments[index].set_staged(original);
                    }
                    route => {
                        let (edited, format) = self
                            .transform_staged(session, &original, edit, route)
                            .await?;
                        message.attachments[index].set_staged(edited);
                        written = format;
                    }
                }
            }
            let previous = message.attachments[index].filename.clone();
            let renamed = renamed(&previous, edit, written, &message.attachments, index)?;
            rename_embed_references(&mut message.embeds, &previous, &renamed);
            message.attachments[index].filename = renamed;
        }
        Ok(())
    }

    /// How an edit that may rewrite bytes treats this file, from its magic bytes: the image path
    /// for a picture it cleans, a keep-list for audio it cleans, unchanged for any other file
    /// when anonymizing is only "where supported" and no pixels change, and otherwise the typed
    /// refusal (a recognised file it cannot clean, or a file that is not positively one it
    /// cleans).
    async fn route(
        &self,
        session: &Session,
        original: &StagedAttachment,
        edit: AttachmentEdit,
    ) -> Result<Route, OutgoingError> {
        let source = Reference {
            digest: *original.digest(),
            size_bytes: original.size_bytes(),
        };
        let kind = self.read_staged(session, source, kind_of).await?;
        match kind {
            Kind::Image => Ok(Route::Image),
            Kind::Media(_) | Kind::Other if edit.changes_pixels() => {
                Err(ImageError::NotAnImage.into())
            }
            Kind::Media(container) => Ok(Route::Media(container)),
            Kind::Other if edit.anonymize == Anonymize::WhereSupported => Ok(Route::AsIs),
            Kind::Other => Err(ImageError::NotAnImage.into()),
        }
    }

    /// The attachment's bytes as a staged blob, staging inline bytes first.
    async fn staged_original(
        &self,
        session: &Session,
        attachment: &mut OutgoingAttachment,
        identity: Uuid,
    ) -> Result<StagedAttachment, OutgoingError> {
        match attachment.take_content() {
            OutgoingAttachmentContent::Staged(staged) => {
                if staged.account() != session.account() {
                    return Err(OutgoingError::NotFound);
                }
                Ok(staged)
            }
            OutgoingAttachmentContent::Bytes(bytes) => {
                self.stage_reader(session, Cursor::new(bytes), identity)
                    .await
            }
            OutgoingAttachmentContent::Pending(_) | OutgoingAttachmentContent::Released => {
                Err(OutgoingError::InvalidInput)
            }
        }
    }

    /// Streams the staged original through its route into a new staged blob, returning the image
    /// format written when the image path wrote it. A cleaned audio file is read back from
    /// staging and verified against the keep-list before it is used.
    async fn transform_staged(
        &self,
        session: &Session,
        original: &StagedAttachment,
        edit: AttachmentEdit,
        route: Route,
    ) -> Result<(StagedAttachment, Option<ImageFormat>), OutgoingError> {
        let guard = self
            .copy_guard(session, Some(session.client.inner.outgoing_files.clone()))
            .await?;
        let token = session.inner.tasks.token();
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let root = data_root(self)?;
        let session = session.clone();
        let lease = self.lease.clone();
        let account = session.account();
        let source = Reference {
            digest: *original.digest(),
            size_bytes: original.size_bytes(),
        };
        tokio::task::spawn_blocking(move || {
            let (_guard, _token, _lease) = (guard, token, lease);
            let mut reader = BufReader::new(files::open_for_upload(&root, account, source)?);
            let mut written = None;
            let (reference, (serial, pin)) = files::stage_stream(
                &root,
                account,
                || session.is_closed(),
                || {},
                |sink| {
                    match route {
                        Route::Image => written = Some(images::apply(&mut reader, sink, &edit)?),
                        Route::Media(container) => {
                            av_containers::clean(container, &mut reader, sink)?;
                        }
                        Route::AsIs => return Err(OutgoingError::InvalidState),
                    }
                    Ok(())
                },
                |name| super::file_io::publish_pinned(&session, name),
            )?;
            // The staging lock is held only while the blob is published; the pin keeps it from
            // collection while it is read back.
            drop(serial);
            if let Route::Media(container) = route {
                let mut cleaned =
                    BufReader::new(files::open_for_upload(&root, account, reference)?);
                av_containers::verify(container, &mut cleaned, Check::Privacy)?;
            }
            Ok((
                StagedAttachment::with_pin(account, reference.digest, reference.size_bytes, pin),
                written,
            ))
        })
        .await
        .map_err(|_| OutgoingError::InvalidData)?
    }

    /// What a staged file is, as far as editing and anonymizing go: a picture with its displayed
    /// size and animation, an audio file the SDK cleans, or another file; each walked through
    /// without decoding.
    pub(super) async fn outgoing_inspect_attachment(
        &self,
        session: &Session,
        staged: &StagedAttachment,
    ) -> Result<AttachmentInspection, OutgoingError> {
        if staged.account() != session.account() {
            return Err(OutgoingError::NotFound);
        }
        let source = Reference {
            digest: *staged.digest(),
            size_bytes: staged.size_bytes(),
        };
        self.read_staged(session, source, inspect).await
    }

    /// Reads a staged file's format, displayed size and animation without decoding its pixels.
    pub(super) async fn outgoing_inspect_image(
        &self,
        session: &Session,
        staged: &StagedAttachment,
    ) -> Result<ImageInfo, OutgoingError> {
        if staged.account() != session.account() {
            return Err(OutgoingError::NotFound);
        }
        let source = Reference {
            digest: *staged.digest(),
            size_bytes: staged.size_bytes(),
        };
        self.read_staged(session, source, |reader| {
            images::inspect(reader).map_err(OutgoingError::Image)
        })
        .await
    }

    /// Re-encodes a staged picture for a fixed-size upload (profile photo or banner).
    pub(crate) async fn outgoing_fixed_image(
        &self,
        session: &Session,
        staged: &StagedAttachment,
        target: FixedImage,
        quarter_turns: u8,
        crop: Option<CropRect>,
    ) -> Result<FixedUpload, OutgoingError> {
        if staged.account() != session.account() {
            return Err(OutgoingError::NotFound);
        }
        let source = Reference {
            digest: *staged.digest(),
            size_bytes: staged.size_bytes(),
        };
        self.read_staged(session, source, move |reader| {
            images::fixed(reader, target, quarter_turns, crop).map_err(OutgoingError::Image)
        })
        .await
    }

    /// Runs `work` over a staged file on a tracked blocking task, never on a Tokio worker.
    async fn read_staged<T: Send + 'static>(
        &self,
        session: &Session,
        source: Reference,
        work: impl FnOnce(&mut BufReader<std::fs::File>) -> Result<T, OutgoingError> + Send + 'static,
    ) -> Result<T, OutgoingError> {
        let guard = self
            .copy_guard(session, Some(session.client.inner.outgoing_files.clone()))
            .await?;
        let token = session.inner.tasks.token();
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let root = data_root(self)?;
        let session = session.clone();
        let lease = self.lease.clone();
        let account = session.account();
        tokio::task::spawn_blocking(move || {
            let (_guard, _token, _lease) = (guard, token, lease);
            if session.is_closed() {
                return Err(OutgoingError::Session(ClientError::Closed));
            }
            let mut reader = BufReader::new(files::open_for_upload(&root, account, source)?);
            work(&mut reader)
        })
        .await
        .map_err(|_| OutgoingError::InvalidData)?
    }
}

/// What the magic bytes say a file is, for routing an edit.
enum Kind {
    Image,
    Media(MediaContainer),
    Other,
}

/// How an edit's bytes are written.
#[derive(Clone, Copy)]
enum Route {
    /// Unchanged, under its own name unless renamed.
    AsIs,
    Image,
    Media(MediaContainer),
}

/// A picture the image path cleans, an audio file a keep-list cleans, or another file; the
/// typed refusal of a recognised file neither can clean.
fn kind_of(reader: &mut BufReader<std::fs::File>) -> Result<Kind, OutgoingError> {
    if images::cleans_kind(reader)? {
        return Ok(Kind::Image);
    }
    Ok(match av_containers::recognise(reader)? {
        Some(container) => Kind::Media(container),
        None => Kind::Other,
    })
}

fn inspect(reader: &mut BufReader<std::fs::File>) -> Result<AttachmentInspection, OutgoingError> {
    match images::inspect(reader) {
        Ok(info) => return Ok(AttachmentInspection::Image(info)),
        Err(ImageError::NotAnImage) => {}
        Err(refusal) => return Err(refusal.into()),
    }
    Ok(match av_containers::inspect(reader)? {
        Some(info) => AttachmentInspection::Media(info),
        None => AttachmentInspection::Other,
    })
}

/// The name the edited file goes out under: random when asked (or anonymizing), with the
/// extension of the format actually written when the bytes were re-encoded. A random name the
/// caller chose and showed (`random_name_chosen`, and the random shape) is kept.
fn renamed(
    previous: &str,
    edit: AttachmentEdit,
    written: Option<ImageFormat>,
    attachments: &[OutgoingAttachment],
    index: usize,
) -> Result<String, OutgoingError> {
    let fit = |name: String| match written {
        Some(format) => images::with_extension(
            &name,
            |extension| format.accepts_extension(extension),
            format.extension(),
        ),
        None => name,
    };
    if !(edit.anonymize.is_on() || edit.random_name) {
        return Ok(fit(previous.to_owned()));
    }
    let taken = |name: &str| {
        attachments
            .iter()
            .enumerate()
            .any(|(other, attachment)| other != index && attachment.filename == name)
    };
    if edit.random_name_chosen && images::is_random_name(previous) && !taken(previous) {
        return Ok(fit(previous.to_owned()));
    }
    for _ in 0..NAME_ATTEMPTS {
        let candidate = fit(random_attachment_name(previous)?);
        if !taken(&candidate) {
            return Ok(candidate);
        }
    }
    Err(OutgoingError::InvalidInput)
}

/// An embed names its attachment by file name; a rename must keep that link.
fn rename_embed_references(embeds: &mut [EmbedInput], previous: &str, renamed: &str) {
    for embed in embeds {
        for media in [&mut embed.thumbnail, &mut embed.image, &mut embed.video]
            .into_iter()
            .flatten()
        {
            if media.attachment_name.as_deref() == Some(previous) {
                media.attachment_name = Some(renamed.to_owned());
            }
        }
    }
}
