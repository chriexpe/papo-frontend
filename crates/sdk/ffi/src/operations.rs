//! Exact-session administrative operations; SDK owns permission, ordering and ambiguous outcomes.

use crate::{
    operation_result::{
        FfiOperationContext, FfiOperationOutcome, FfiOperationResult, FfiOperationResultKind,
        FfiOperationValue, FfiRefreshStatus,
    },
    session::FfiSession,
};
use papo_sdk_ui::sdk;
use std::sync::Arc;

/// Typed administrative/personal operations retaining the original SDK session capability.
#[derive(uniffi::Object)]
pub struct FfiOperations {
    pub(crate) inner: sdk::Operations,
    pub(crate) session: sdk::Session,
}
#[uniffi::export]
impl FfiSession {
    /// Opens administrative operations for this exact account incarnation, without another queue.
    #[must_use]
    pub fn operations(&self) -> Arc<FfiOperations> {
        Arc::new(FfiOperations {
            inner: self.inner.operations(),
            session: self.inner.clone(),
        })
    }
}
impl FfiOperations {
    pub(crate) fn ack<T>(
        &self,
        receipt: sdk::OperationReceipt<T>,
        map: impl FnOnce(T) -> FfiOperationValue,
    ) -> FfiOperationResult {
        let context = Arc::new(FfiOperationContext {
            receipt: sdk::OperationReceipt {
                account: receipt.account,
                generation: receipt.generation,
                value: (),
                refresh: receipt.refresh,
            },
            session: self.session.clone(),
        });
        FfiOperationResult {
            context,
            kind: FfiOperationResultKind::Acknowledged,
            value: map(receipt.value),
            refresh: receipt.refresh.into(),
        }
    }

    pub(crate) fn read<T>(
        &self,
        result: sdk::Generated<T>,
        map: impl FnOnce(T) -> FfiOperationValue,
    ) -> FfiOperationResult {
        let context = Arc::new(FfiOperationContext {
            receipt: sdk::OperationReceipt {
                account: self.session.account(),
                generation: result.generation,
                value: (),
                refresh: sdk::RefreshStatus::NotRequired,
            },
            session: self.session.clone(),
        });
        FfiOperationResult {
            context,
            kind: FfiOperationResultKind::Read,
            value: map(result.value),
            refresh: FfiRefreshStatus::NotRequired,
        }
    }

    pub(crate) fn batch<T>(
        &self,
        values: Vec<Result<sdk::OperationReceipt<T>, sdk::OperationError>>,
        map: impl Fn(T) -> FfiOperationValue,
    ) -> Vec<FfiOperationOutcome> {
        values
            .into_iter()
            .map(|result| match result {
                Ok(receipt) => FfiOperationOutcome::Acknowledged {
                    receipt: Box::new(self.ack(receipt, &map)),
                },
                Err(reason) => FfiOperationOutcome::Failed {
                    reason: reason.into(),
                },
            })
            .collect()
    }
}
