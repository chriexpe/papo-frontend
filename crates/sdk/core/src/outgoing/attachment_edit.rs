//! Applies an attachment's anonymize, turn, crop, trim and size when its message is enqueued (or
//! when a client prepares it ahead, `prepared`), inspects staged files and prepares fixed-size
//! pictures. The bytes are read from the staged original and the result is staged beside it,
//! through the same bounded slots, digest and fsync as any copy (`transform`).
//!
//! Each file goes by its magic bytes: a picture through the image path (`images`), audio through
//! the container trimmers and keep-lists (`av_containers`, its result verified once staged), a
//! video's (or M4A's) trim or size through the platform's exporter (`export`, never inline at an
//! enqueue: the message waits as Preparing), anything else as it is when anonymizing is only
//! "where supported", and a recognised file that cannot be cleaned or trimmed is a typed refusal.

use super::{
    AttachmentInspection, ClientError, OutgoingAttachment, OutgoingAttachmentContent,
    OutgoingError, OutgoingMessage, PreparedReport, StagedAttachment, Uuid,
    files::{self, Reference},
    persistence::data_root,
};
use crate::{
    Anonymize, AttachmentEdit, AvError, CropRect, FixedImage, ImageError, ImageFormat, ImageInfo,
    MediaContainer, Registry, Session, SizeChoice, TrimGrid, UnsupportedMedia, av_containers,
    images::{self, FixedUpload},
    random_attachment_name,
};
use papo_api::wire::EmbedInput;
use std::io::{BufReader, Cursor};
use std::sync::Arc;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

mod transform;

/// Attempts at a random name that is not already used by another file of the same message.
const NAME_ATTEMPTS: usize = 8;

impl Registry {
    /// Replaces every edited attachment of `message` with its cleaned or re-encoded copy, renames
    /// it as the edit asks and clears the edit. A failure leaves nothing half applied: the caller
    /// has not committed anything yet.
    ///
    /// `export` allows an export edit to run here, stopped when it is cancelled: only off the
    /// queue's serial lock, while a Preparing message resolves (its Discard cancels). An enqueue
    /// turns those into preparations first ([`Self::outgoing_prepare_exports`]).
    pub(super) async fn outgoing_apply_edits(
        &self,
        session: &Session,
        message: &mut OutgoingMessage,
        identity: Uuid,
        export: Option<&CancellationToken>,
    ) -> Result<(), OutgoingError> {
        for index in 0..message.attachments.len() {
            // A prepared file already went through its edit (`prepared`); only the name is
            // left. An edit changed since to write other bytes cannot be written from it.
            let attachment = &message.attachments[index];
            let prepared = attachment.prepared_edit().is_some();
            let prepared_written = attachment
                .prepared_report()
                .filter(|report| report.reencoded)
                .map(|_| Written::Mp4);
            if attachment
                .prepared_edit()
                .is_some_and(|written| !written.writes_same_bytes(attachment.edit()))
            {
                return Err(OutgoingError::InvalidInput);
            }
            if attachment.edit().is_identity() {
                continue;
            }
            let mut edit = message.attachments[index].take_edit();
            // A random name alone leaves the bytes exactly as they are.
            let mut written = prepared_written;
            if edit.rewrites_bytes() && !prepared {
                let original = self
                    .staged_original(session, &mut message.attachments[index], identity)
                    .await?;
                let work = Work {
                    stop: export.cloned(),
                    progress: None,
                    export: export.is_some(),
                };
                let edited = self.edit_staged(session, &original, edit, work).await?;
                if !edited.anonymized {
                    edit.anonymize = Anonymize::Off;
                }
                message.attachments[index].set_staged(edited.staged);
                written = edited.written;
            }
            let previous = message.attachments[index].filename.clone();
            let renamed = renamed(&previous, edit, written, &message.attachments, index)?;
            rename_embed_references(&mut message.embeds, &previous, &renamed);
            message.attachments[index].filename = renamed;
        }
        Ok(())
    }

    /// Writes `edit`'s bytes from a staged original: the one function behind both an enqueue
    /// and a preparation (`prepared`).
    pub(super) async fn edit_staged(
        &self,
        session: &Session,
        original: &StagedAttachment,
        edit: AttachmentEdit,
        work: Work,
    ) -> Result<Edited, OutgoingError> {
        match self.route(session, original, edit).await? {
            Route::AsIs => Ok(Edited {
                staged: original.clone(),
                written: None,
                anonymized: false,
                report: None,
            }),
            Route::Export(grid) => {
                if !work.export {
                    return Err(OutgoingError::InvalidInput);
                }
                let progress = work
                    .progress
                    .unwrap_or_else(|| Arc::new(watch::channel(0).0));
                let stop = work.stop.clone().unwrap_or_default();
                let exported = self
                    .export_staged(session, original, edit, grid, stop, progress)
                    .await?;
                let Some(staged) = exported.staged else {
                    // An automatic size kept the original: it goes as it would without one,
                    // the report saying why. Not anonymized, its very bytes.
                    if !edit.anonymize.is_on() {
                        return Ok(Edited {
                            staged: original.clone(),
                            written: None,
                            anonymized: false,
                            report: Some(exported.report),
                        });
                    }
                    let as_it_is = AttachmentEdit {
                        trim: None,
                        size: SizeChoice::Original,
                        ..edit
                    };
                    let rest = Work {
                        stop: work.stop,
                        progress: None,
                        export: work.export,
                    };
                    let mut edited =
                        Box::pin(self.edit_staged(session, original, as_it_is, rest)).await?;
                    edited.report = Some(exported.report);
                    return Ok(edited);
                };
                Ok(Edited {
                    staged,
                    written: exported.report.reencoded.then_some(Written::Mp4),
                    anonymized: edit.anonymize.is_on(),
                    report: Some(exported.report),
                })
            }
            route => {
                let report = match (route, edit.trim) {
                    (Route::Media(container), Some(range)) => {
                        let grid = self.trim_grid(session, original, container).await?;
                        grid.and_then(|grid| grid.snap(range))
                            .map(|kept| PreparedReport {
                                range: Some(kept),
                                duration_us: Some(kept.end_us - kept.start_us),
                                reencoded: false,
                                short_side: None,
                                source_bytes: original.size_bytes(),
                                compacted: false,
                                not_compacted: None,
                                frame_rate: None,
                            })
                    }
                    _ => None,
                };
                let (staged, written) = self
                    .transform_staged(session, original, edit, route, work.stop)
                    .await?;
                Ok(Edited {
                    staged,
                    written: written.map(Written::Image),
                    anonymized: edit.anonymize.is_on(),
                    report,
                })
            }
        }
    }

    /// Whether `edit` on this file runs through the platform's exporter. A file the edit cannot
    /// apply to says no: its refusal comes from the enqueue's own pass.
    pub(super) async fn exports_through_tools(
        &self,
        session: &Session,
        original: &StagedAttachment,
        edit: AttachmentEdit,
    ) -> Result<bool, OutgoingError> {
        match self.route(session, original, edit).await {
            Ok(route) => Ok(matches!(route, Route::Export(_))),
            Err(OutgoingError::Image(_) | OutgoingError::Media(_)) => Ok(false),
            Err(other) => Err(other),
        }
    }

    /// An audio file's own trim grid, `None` when the SDK cannot say where it cuts.
    async fn trim_grid(
        &self,
        session: &Session,
        original: &StagedAttachment,
        container: MediaContainer,
    ) -> Result<Option<TrimGrid>, OutgoingError> {
        let source = Reference {
            digest: *original.digest(),
            size_bytes: original.size_bytes(),
        };
        self.read_staged(session, source, move |reader| {
            Ok(av_containers::inspect(reader)?
                .filter(|info| info.container == container)
                .and_then(|info| info.trimming))
        })
        .await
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
        // An automatic size alone asks nothing of a file it can't export: one the SDK
        // recognises but doesn't read (AVI, MPEG-TS…) goes as it is rather than refused.
        let alone = !edit.anonymize.is_on()
            && edit.trim.is_none()
            && matches!(
                edit.size,
                SizeChoice::Automatic { .. } | SizeChoice::Smaller { .. }
            );
        let kind = match self.read_staged(session, source, kind_of).await {
            Ok(kind) => kind,
            Err(OutgoingError::Image(_) | OutgoingError::Media(_)) if alone => {
                return Ok(Route::AsIs);
            }
            Err(error) => return Err(error),
        };
        match kind {
            // A trim or a fit has nothing to cut in a picture or another file; an automatic
            // size just leaves it as it is.
            Kind::Image | Kind::Other
                if edit.trim.is_some() || matches!(edit.size, SizeChoice::FitTo { .. }) =>
            {
                Err(AvError::Unsupported(UnsupportedMedia::Trim).into())
            }
            Kind::Image => Ok(Route::Image),
            Kind::Media(_) | Kind::Other if edit.changes_pixels() => {
                Err(ImageError::NotAnImage.into())
            }
            Kind::Media(container @ (MediaContainer::Mp4 | MediaContainer::Matroska))
                if edit.exports() =>
            {
                // An M4A's own grid says where its trim cuts; a video's comes from its probe.
                // Read from the movie box alone: a video is never walked here.
                let grid = match container {
                    MediaContainer::Mp4 => {
                        let source = Reference {
                            digest: *original.digest(),
                            size_bytes: original.size_bytes(),
                        };
                        self.read_staged(session, source, |reader| {
                            Ok(av_containers::audio_only_grid(reader))
                        })
                        .await?
                    }
                    _ => None,
                };
                Ok(Route::Export(grid))
            }
            // Audio is never resized (an automatic size leaves it alone): only the SDK's own
            // trims and keep-lists apply.
            Kind::Media(_) if matches!(edit.size, SizeChoice::FitTo { .. }) => {
                Err(AvError::Unsupported(UnsupportedMedia::Trim).into())
            }
            Kind::Media(container) => Ok(Route::Media(container)),
            Kind::Other if edit.anonymize == Anonymize::WhereSupported => Ok(Route::AsIs),
            // A file the SDK doesn't export under an automatic size alone goes as it is;
            // Anonymize still refuses it.
            Kind::Other if alone => Ok(Route::AsIs),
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
        let exporter = session.client.inner.config.media_exporter.clone();
        self.read_staged(session, source, move |reader| {
            let mut inspection = inspect(reader)?;
            // An M4A is cut by the platform's exporter: without one, it has nowhere to be cut.
            // Asked here, on the blocking worker: its first answer may run its tools.
            if let AttachmentInspection::Media(info) = &mut inspection
                && info.container == MediaContainer::Mp4
                && !exporter
                    .as_ref()
                    .is_some_and(|exporter| exporter.capabilities().remux)
            {
                info.trimming = None;
            }
            Ok(inspection)
        })
        .await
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
    pub(super) async fn read_staged<T: Send + 'static>(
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
        // Public operation callers may be polled by a foreign executor with no Tokio context.
        let runtime = session.client.inner.runtime.clone();
        let session = session.clone();
        let lease = self.lease.clone();
        let account = session.account();
        runtime
            .spawn_blocking(move || {
                let (_guard, _token, _lease) = (guard, token, lease);
                if session.is_closed() {
                    return Err(OutgoingError::Session(ClientError::Closed));
                }
                let mut reader = BufReader::new(files::open_source(&root, account, source)?);
                work(&mut reader)
            })
            .await
            .map_err(|_| OutgoingError::InvalidData)?
    }
}

/// How an edit's work runs.
pub(super) struct Work {
    /// Ends the work early once its holder is gone.
    pub(super) stop: Option<CancellationToken>,
    /// Where an export reports how far it has got.
    pub(super) progress: Option<Arc<watch::Sender<u16>>>,
    /// An export may run here (a preparation, or a Preparing message resolving); never inline
    /// at an enqueue, under the queue's serial lock.
    pub(super) export: bool,
}

/// A staged file with an edit's bytes written.
pub(super) struct Edited {
    pub(super) staged: StagedAttachment,
    /// The format written when it changed (the name's extension follows).
    pub(super) written: Option<Written>,
    /// The file was anonymized; false for one left as it is (only "where supported").
    pub(super) anonymized: bool,
    /// What a trim or an export came to, for the client.
    pub(super) report: Option<PreparedReport>,
}

/// A format an edit wrote, whose extension the name takes.
#[derive(Clone, Copy)]
pub(super) enum Written {
    /// The image path's re-encode.
    Image(ImageFormat),
    /// A video re-encoded to MP4.
    Mp4,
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
    /// Through the platform's exporter, with an audio file's own trim grid (M4A).
    Export(Option<TrimGrid>),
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
    written: Option<Written>,
    attachments: &[OutgoingAttachment],
    index: usize,
) -> Result<String, OutgoingError> {
    let fit = |name: String| match written {
        Some(Written::Image(format)) => images::with_extension(
            &name,
            |extension| format.accepts_extension(extension),
            format.extension(),
        ),
        Some(Written::Mp4) => images::with_extension(
            &name,
            |extension| {
                extension.eq_ignore_ascii_case("mp4") || extension.eq_ignore_ascii_case("m4v")
            },
            "mp4",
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
