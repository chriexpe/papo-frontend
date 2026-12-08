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
    pub remux: bool,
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
    Refused { reason: FfiExportRefusal },
    #[error("invalid edit representation")]
    Boundary { cause: FfiError },
}
#[uniffi::export]
impl FfiExportInspection {
    pub fn facts(&self) -> FfiMediaFacts {
        (&self.inner.facts).into()
    }
    pub fn capabilities(&self) -> FfiExportCapabilities {
        FfiExportCapabilities {
            remux: self.inner.capabilities.remux,
            encode: self.inner.capabilities.encode,
        }
    }
    pub fn plan(&self, edit: FfiAttachmentEdit) -> Result<FfiExportPlan, FfiPlanningError> {
        let edit = edit
            .try_into()
            .map_err(|cause| FfiPlanningError::Boundary { cause })?;
        sdk::video_plan::plan(&self.inner.facts, &edit, self.inner.capabilities)
            .map(Into::into)
            .map_err(|reason| FfiPlanningError::Refused {
                reason: reason.into(),
            })
    }
    pub fn is_large(&self, range: Option<FfiTrimRange>) -> bool {
        sdk::video_plan::is_large(&self.inner.facts, range.map(Into::into))
    }
}
#[uniffi::export]
impl FfiSession {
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
