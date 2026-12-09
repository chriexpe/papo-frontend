//! Authenticated setup-once fixture behavior; pinned Go remains the authorization/validation proof.

use papo_api::wire::{CreateServerRequest, Server};
use serde_json::json;

use crate::{
    Config, Error, TestServer,
    resources::CREATED_AT,
    response::{Reply, problem},
    server::State,
};

pub(crate) struct Access {
    pub(crate) exists: bool,
    pub(crate) public: bool,
    pub(crate) password: Option<String>,
}

/// Content-free observation of setup/auth requests; only counts are exposed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SetupRequestCounts {
    /// Initial-owner registration requests observed, including scripted rejections.
    pub registrations: u64,
    /// User login requests observed.
    pub logins: u64,
    /// Server creation requests observed, including scripted rejections.
    pub creations: u64,
    /// Server rows actually created by the fixture's setup-once handler.
    pub created: u64,
    /// Temporary or ordinary user logout requests observed.
    pub logouts: u64,
}

impl SetupRequestCounts {
    pub(crate) fn record(&mut self, method: &str, path: &str) {
        let counter = match (method, path) {
            ("POST", "/auth/register") => &mut self.registrations,
            ("POST", "/auth/login") => &mut self.logins,
            ("POST", "/server") => &mut self.creations,
            ("POST", "/auth/logout") => &mut self.logouts,
            _ => return,
        };
        *counter = counter.saturating_add(1);
    }
}

impl TestServer {
    /// Prepares an unconfigured server before any user session exists. Registered users
    /// remain, allowing the existing-account setup case. This is fixture control, not a route.
    /// # Errors
    /// Rejects changing configuration while any real fixture user session remains active.
    pub async fn prepare_initial_setup(&self) -> Result<(), Error> {
        let mut state = self.state.lock().await;
        if state.auth.has_active_sessions() {
            return Err(Error::Configuration);
        }
        state.auth.setup = Some(Access {
            exists: false,
            public: false,
            password: None,
        });
        state.resources.server = None;
        state.setup_requests = SetupRequestCounts::default();
        Ok(())
    }

    /// Returns request/creation counts without credentials, request bodies or addresses.
    pub async fn setup_request_counts(&self) -> SetupRequestCounts {
        self.state.lock().await.setup_requests
    }
}

pub(crate) fn handle(
    state: &mut State,
    config: &Config,
    method: &str,
    path: &str,
    user: Option<&str>,
    body: &[u8],
) -> Option<Reply> {
    if (method, path) == ("GET", "/server") && !state.auth.server_exists(config) {
        return Some(problem(404, "not-found", path));
    }
    if (method, path) != ("POST", "/server") {
        return None;
    }
    let Some(user) = user else {
        return Some(problem(401, "unauthorized", path));
    };
    let Ok(request) = serde_json::from_slice::<CreateServerRequest>(body) else {
        return Some(problem(400, "invalid-param", path));
    };
    if request.name.is_empty() || request.name.chars().count() > 32 {
        return Some(problem(400, "invalid-param", path));
    }
    if state.auth.server_exists(config) {
        return Some(problem(409, "server-already-exists", path));
    }
    let public = request.public.unwrap_or(false);
    // The pinned service validates a private password only when the optional field is present.
    if !public && request.password.as_deref().is_some_and(str::is_empty) {
        return Some(problem(400, "invalid-param", path));
    }
    let username = state
        .resources
        .profiles
        .get(user)
        .and_then(|profile| profile.username.clone());
    let server = Server {
        id: Some("00000000-0000-4000-8000-000000000000".into()),
        name: Some(request.name),
        icon_blob: request.icon_blob,
        icon_format: request.icon_format,
        owner_id: Some(user.into()),
        owner_username: username,
        public: Some(public),
        created_at: Some(CREATED_AT.into()),
        ..Server::default()
    };
    let response = json!({
        "id": server.id,
        "name": server.name,
        "icon_blob": server.icon_blob,
        "icon_format": server.icon_format,
        "owner_id": server.owner_id,
        "owner_username": server.owner_username,
        "created_at": server.created_at,
    });
    state.resources.server = Some(server);
    state.auth.setup = Some(Access {
        exists: true,
        public,
        password: request.password,
    });
    state.setup_requests.created = state.setup_requests.created.saturating_add(1);
    Some(Reply::json(200, response))
}
