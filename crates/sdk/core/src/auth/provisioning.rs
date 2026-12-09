//! Setup-only login and cleanup on the ordinary serialized authentication transport.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use papo_api::{RestClient, Uuid, wire::RegisterResponse};

use super::AuthService;
use crate::{
    ClientError, CreateServerRequest, CreateServerResponse, LoginRequest, RegisterRequest,
    ServerSetupError, ServerSetupOutcome, ServerSetupResult, SetupCredentialCleanup,
};

struct Progress {
    creation_started: bool,
    credentials: SetupCredentialCleanup,
    result: Option<ServerSetupResult>,
}

impl Progress {
    fn new() -> Self {
        Self {
            creation_started: false,
            credentials: SetupCredentialCleanup::NotRequired,
            result: None,
        }
    }
}

impl AuthService {
    pub(crate) async fn register_setup_owner(
        &self,
        consumed: Arc<AtomicBool>,
        request: RegisterRequest,
    ) -> Result<RegisterResponse, ServerSetupError> {
        let dispatched = Arc::new(AtomicBool::new(false));
        let admitted = dispatched.clone();
        let result = self
            .run(move |this, _| async move {
                if consumed.load(Ordering::Acquire) {
                    return Ok(Err(ServerSetupError::Consumed));
                }
                let rest = this.entry_transport().await?;
                // Registration does not issue a user cookie. Keep this original temporary
                // transport for subsequent bootstrap login under the same serial gate.
                *this.temporary.lock().await = Some(rest.clone());
                admitted.store(true, Ordering::Release);
                let result = this.client.inner.request(rest.register(&request)).await;
                Ok(result.map_err(registration_failure))
            })
            .await;
        match result {
            Ok(result) => result,
            Err(error) if dispatched.load(Ordering::Acquire) => Err(registration_failure(error)),
            Err(error) => Err(ServerSetupError::Client(error)),
        }
    }

    pub(crate) async fn provision_server(
        &self,
        login: LoginRequest,
        request: CreateServerRequest,
    ) -> ServerSetupOutcome {
        let progress = Arc::new(Mutex::new(Progress::new()));
        let admitted = progress.clone();
        let result = self
            .run(move |this, _| async move {
                let rest = this.entry_transport().await?;
                admitted
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .credentials = SetupCredentialCleanup::Unconfirmed;
                let result = match authenticate(&this, &rest, &login, &admitted).await {
                    Ok(owner) => create(&this, &rest, owner, &request, &admitted).await,
                    Err(error) => ServerSetupResult::AuthenticationFailed(error),
                };
                // Preserve the actual response before any cleanup await. Client shutdown
                // cannot turn known creation into an unknown mutation just by canceling logout.
                admitted
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .result = Some(result);
                cleanup(&this, &rest, &admitted).await;
                // Do not return this authenticated jar to `temporary`, install a session,
                // publish Ready or persist a credential. Its last clone ends here.
                Ok(())
            })
            .await;
        let mut progress = progress
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let result = progress.result.take().unwrap_or_else(|| {
            let error = result.err().unwrap_or(ClientError::Executor);
            if progress.creation_started {
                ServerSetupResult::Unknown(error)
            } else if progress.credentials == SetupCredentialCleanup::NotRequired {
                ServerSetupResult::NotDispatched(error)
            } else {
                ServerSetupResult::AuthenticationFailed(error)
            }
        });
        ServerSetupOutcome {
            server: self.address.id(),
            result,
            credentials: progress.credentials,
        }
    }
}

async fn authenticate(
    auth: &AuthService,
    rest: &RestClient,
    login: &LoginRequest,
    progress: &Mutex<Progress>,
) -> Result<Uuid, ClientError> {
    if let Err(error) = auth.client.inner.request(rest.login(login)).await {
        if !error.mutation_outcome_unknown()
            && rest
                .credential_snapshot()
                .is_ok_and(|snapshot| !snapshot.has_session())
        {
            progress
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .credentials = SetupCredentialCleanup::NotRequired;
        }
        return Err(error);
    }
    let identity = auth.client.inner.request(rest.whoami()).await?;
    let owner = identity
        .id
        .as_deref()
        .and_then(|value| value.parse::<Uuid>().ok())
        .ok_or(ClientError::InvalidAuth)?;
    if identity.username.as_deref().is_none_or(str::is_empty) {
        return Err(ClientError::InvalidAuth);
    }
    Ok(owner)
}

async fn create(
    auth: &AuthService,
    rest: &RestClient,
    owner: Uuid,
    request: &CreateServerRequest,
    progress: &Mutex<Progress>,
) -> ServerSetupResult {
    progress
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .creation_started = true;
    match auth.client.inner.request(rest.create_server(request)).await {
        Ok(response) => match validate_receipt(&response, owner) {
            Ok(()) => ServerSetupResult::Created(response),
            Err(error) => ServerSetupResult::Unknown(error),
        },
        Err(ClientError::Api(papo_api::Error::Problem {
            status: 409,
            problem,
        })) if problem.kind() == papo_api::ProblemKind::ServerAlreadyExists => {
            ServerSetupResult::AlreadyConfigured
        }
        Err(error @ ClientError::Api(papo_api::Error::NotDispatched)) => {
            ServerSetupResult::NotDispatched(error)
        }
        Err(error) if error.mutation_outcome_unknown() => ServerSetupResult::Unknown(error),
        Err(error) => ServerSetupResult::Rejected(error),
    }
}

fn validate_receipt(response: &CreateServerResponse, owner: Uuid) -> Result<(), ClientError> {
    // Optional wire fields stay optional. When identities are supplied, they must be valid
    // and the acknowledged owner must be the identity just verified on this exact transport.
    if response
        .id
        .as_deref()
        .is_some_and(|id| id.parse::<Uuid>().is_err())
    {
        return Err(ClientError::ResourceData);
    }
    if response
        .owner_id
        .as_deref()
        .is_some_and(|id| id.parse::<Uuid>().ok() != Some(owner))
    {
        return Err(ClientError::Identity);
    }
    Ok(())
}

async fn cleanup(auth: &AuthService, rest: &RestClient, progress: &Mutex<Progress>) {
    if rest
        .credential_snapshot()
        .is_ok_and(|snapshot| snapshot.has_session())
        && auth.client.inner.request(rest.logout()).await.is_ok()
    {
        progress
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .credentials = SetupCredentialCleanup::Revoked;
    }
}

fn registration_failure(error: ClientError) -> ServerSetupError {
    if error.mutation_outcome_unknown() {
        ServerSetupError::RegistrationUnknown(error)
    } else {
        ServerSetupError::RegistrationRejected(error)
    }
}

#[cfg(test)]
mod tests {
    //! Optional acknowledgment fields retain absence; supplied identities stay exact.

    use super::*;

    #[test]
    fn receipt_validation_preserves_absence_but_refuses_conflicting_owner_evidence() {
        let owner = Uuid::from_u128(1);
        assert!(validate_receipt(&CreateServerResponse::default(), owner).is_ok());
        let mut response = CreateServerResponse {
            id: Some(Uuid::from_u128(2).to_string()),
            owner_id: Some(owner.to_string()),
            name: Some(String::new()),
            ..CreateServerResponse::default()
        };
        assert!(validate_receipt(&response, owner).is_ok());
        response.owner_id = Some(Uuid::from_u128(3).to_string());
        assert!(matches!(
            validate_receipt(&response, owner),
            Err(ClientError::Identity)
        ));
        response.owner_id = None;
        response.id = Some(String::new());
        assert!(matches!(
            validate_receipt(&response, owner),
            Err(ClientError::ResourceData)
        ));
    }
}
