//! Writing an edit's bytes on a blocking worker: the staged original read through its route into
//! a new staged blob, each pass staged and pinned like any copy, and an audio result read back
//! and verified before it is used.
//!
//! An audio edit is up to two passes, in this order: the trim (which keeps the file's own
//! metadata), then the keep-list when anonymizing. The cleaner is the last word, so a trimmed
//! and anonymized file is a fixed point of the same cleaner as an untrimmed one.

use super::Route;
use crate::outgoing::{
    ClientError, OutgoingError, StagedAttachment, StagedPin,
    file_io::publish_pinned,
    files::{self, Reference},
    persistence::data_root,
};
use crate::{
    AttachmentEdit, ImageFormat, Registry, Session,
    av_containers::{self, Check},
    images,
};
use std::io::{BufReader, Write};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

type Reader = BufReader<std::fs::File>;

impl Registry {
    /// Streams the staged original through `route` into a new staged blob, returning the image
    /// format written when the image path wrote it. `stop` cancelled abandons the work.
    pub(super) async fn transform_staged(
        &self,
        session: &Session,
        original: &StagedAttachment,
        edit: AttachmentEdit,
        route: Route,
        stop: Option<CancellationToken>,
    ) -> Result<(StagedAttachment, Option<ImageFormat>), OutgoingError> {
        let guard = self
            .copy_guard(session, Some(session.client.inner.outgoing_files.clone()))
            .await?;
        let token = session.inner.tasks.token();
        if session.is_closed() {
            return Err(ClientError::Closed.into());
        }
        let passes = Passes {
            root: data_root(self)?,
            session: session.clone(),
            stop,
        };
        let lease = self.lease.clone();
        let source = Reference {
            digest: *original.digest(),
            size_bytes: original.size_bytes(),
        };
        tokio::task::spawn_blocking(move || {
            let (_guard, _token, _lease) = (guard, token, lease);
            passes.run(source, edit, route)
        })
        .await
        .map_err(|_| OutgoingError::InvalidData)?
    }
}

impl Registry {
    /// An export's staged output, cleaned when `edit` anonymizes and verified either way: the
    /// keep-list's privacy check when cleaned, its structure check otherwise.
    pub(in crate::outgoing) async fn verify_or_clean(
        &self,
        session: &Session,
        exported: &StagedAttachment,
        container: crate::MediaContainer,
        edit: AttachmentEdit,
    ) -> Result<StagedAttachment, OutgoingError> {
        if edit.anonymize.is_on() {
            let (staged, _) = self
                .transform_staged(session, exported, edit, Route::Media(container), None)
                .await?;
            return Ok(staged);
        }
        let source = Reference {
            digest: *exported.digest(),
            size_bytes: exported.size_bytes(),
        };
        self.read_staged(session, source, move |reader| {
            Ok(av_containers::verify(container, reader, Check::Structure)?)
        })
        .await?;
        Ok(exported.clone())
    }
}

/// What a blocking worker needs to stage passes.
struct Passes {
    root: std::path::PathBuf,
    session: Session,
    stop: Option<CancellationToken>,
}

impl Passes {
    fn run(
        &self,
        source: Reference,
        edit: AttachmentEdit,
        route: Route,
    ) -> Result<(StagedAttachment, Option<ImageFormat>), OutgoingError> {
        let account = self.session.account();
        let (result, pin, written) = match route {
            Route::Image => {
                let mut written = None;
                let (result, pin) = self.stage(source, |reader, sink| {
                    written = Some(images::apply(reader, sink, &edit)?);
                    Ok(())
                })?;
                (result, pin, written)
            }
            Route::Media(container) => {
                let mut result = None;
                if let Some(range) = edit.trim {
                    result = Some(self.stage(source, |reader, sink| {
                        Ok(av_containers::trim(container, reader, sink, range)?)
                    })?);
                }
                if edit.anonymize.is_on() {
                    let from = result.as_ref().map_or(source, |(trimmed, _)| *trimmed);
                    // The trimmed blob's pin is dropped once its cleaned copy is staged.
                    result = Some(self.stage(from, |reader, sink| {
                        Ok(av_containers::clean(container, reader, sink)?)
                    })?);
                }
                let (result, pin) = result.ok_or(OutgoingError::InvalidState)?;
                let check = if edit.anonymize.is_on() {
                    Check::Privacy
                } else {
                    Check::Structure
                };
                av_containers::verify(container, &mut self.open(result)?, check)?;
                (result, pin, None)
            }
            Route::AsIs | Route::Export(_) => return Err(OutgoingError::InvalidState),
        };
        Ok((
            StagedAttachment::with_pin(account, result.digest, result.size_bytes, pin),
            written,
        ))
    }

    fn open(&self, reference: Reference) -> Result<Reader, OutgoingError> {
        Ok(BufReader::new(files::open_source(
            &self.root,
            self.session.account(),
            reference,
        )?))
    }

    /// Stages what `fill` writes from `source`, pinned. The staging lock is held only while the
    /// blob is published; the pin keeps it from collection while it is read back.
    fn stage(
        &self,
        source: Reference,
        fill: impl FnOnce(&mut Reader, &mut dyn Write) -> Result<(), OutgoingError>,
    ) -> Result<(Reference, Arc<StagedPin>), OutgoingError> {
        let mut reader = self.open(source)?;
        let abandoned = || {
            self.session.is_closed()
                || self
                    .stop
                    .as_ref()
                    .is_some_and(CancellationToken::is_cancelled)
        };
        let (reference, (serial, pin)) = files::stage_stream(
            &self.root,
            self.session.account(),
            None,
            abandoned,
            || {},
            |sink| fill(&mut reader, sink),
            |name| publish_pinned(&self.session, name),
        )?;
        drop(serial);
        Ok((reference, pin))
    }
}
