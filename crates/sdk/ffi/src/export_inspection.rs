//! Planning against one immutable native probe, preserving the SDK's refusal and consent policy.
use crate::{
    attachment_edit::{FfiAttachmentEdit, FfiTrimRange},
    attachments::FfiStagedAttachment,
    error::FfiError,
    export_error::FfiExportRefusal,
    export_facts::FfiMediaFacts,
    export_plan::FfiExportPlan,
    outgoing_errors::FfiOutgoingError,
    session::FfiSession,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Export capabilities actually supplied by the native platform tools.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct FfiExportCapabilities {
    /// The host exporter can copy encoded streams into a new container.
    pub remux: bool,
    /// The host exporter can re-encode video with SDK-selected settings.
    pub encode: bool,
}

/// A probe capability retains original facts for repeated plans; edited DTOs cannot forge them.
#[derive(uniffi::Object)]
pub struct FfiExportInspection {
    inner: sdk::ExportInspection,
}

/// Planner refusal or invalid boundary representation, with their causes intact.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiPlanningError {
    #[error("export planning refused")]
    /// The shared planner cannot honor the requested edit without changing its constraints.
    Refused {
        /// The exact typed refusal, including explicit resolution-consent requirements.
        reason: FfiExportRefusal,
    },
    #[error("invalid edit representation")]
    /// The edit contains a foreign value the current SDK cannot interpret.
    Boundary {
        /// Typed boundary input-conversion failure.
        reason: FfiError,
    },
}
#[uniffi::export]
impl FfiExportInspection {
    /// Return a value snapshot of the immutable original probe facts.
    #[must_use]
    pub fn facts(&self) -> FfiMediaFacts {
        (&self.inner.facts).into()
    }
    /// Return the native exporter capabilities captured by this inspection.
    #[must_use]
    pub fn capabilities(&self) -> FfiExportCapabilities {
        FfiExportCapabilities {
            remux: self.inner.capabilities.remux,
            encode: self.inner.capabilities.encode,
        }
    }
    /// Plan an edit against the captured original facts without running native tools.
    ///
    /// # Errors
    /// Returns the typed shared planner refusal or an unsupported foreign edit value.
    pub fn plan(&self, edit: FfiAttachmentEdit) -> Result<FfiExportPlan, FfiPlanningError> {
        let edit = edit
            .try_into()
            .map_err(|reason| FfiPlanningError::Boundary { reason })?;
        sdk::video_plan::plan(&self.inner.facts, &edit, self.inner.capabilities)
            .map(Into::into)
            .map_err(|reason| FfiPlanningError::Refused {
                reason: reason.into(),
            })
    }
    /// Apply the shared bitrate policy to the requested interval or the whole source.
    #[must_use]
    pub fn is_large(&self, range: Option<FfiTrimRange>) -> bool {
        sdk::video_plan::is_large(&self.inner.facts, range.map(Into::into))
    }
}
#[uniffi::export]
impl FfiSession {
    /// Probe an immutable staged source with the native exporter supplied to this SDK client.
    ///
    /// # Errors
    /// Preserves source, session, storage and native-export failures; a released source is
    /// closed.
    pub async fn inspect_export(
        &self,
        source: Arc<FfiStagedAttachment>,
    ) -> Result<Arc<FfiExportInspection>, FfiOutgoingError> {
        Ok(Arc::new(FfiExportInspection {
            inner: self
                .inner
                .outgoing()
                .inspect_export(&source.capture()?)
                .await?,
        }))
    }
}
