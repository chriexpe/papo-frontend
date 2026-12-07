//! Owns one server's cookie-authenticated REST transport; session persistence and retry belong to the SDK.

use crate::credentials::CookieJar;
use crate::{
    Error, HistoryQuery, Uuid,
    routes::{self, Route},
    wire::{
        Channel, ChannelList, CreateChannelRequest, CreateServerRequest, CreateServerResponse,
        Message, MessageListResponse, Problem, Server, UpdateChannelRequest, UpdateMessageRequest,
    },
};
use reqwest::{Method, RequestBuilder, Response, cookie::CookieStore};
use serde::{Serialize, de::DeserializeOwned};
use std::sync::{Arc, OnceLock};

/// Told that a request was refused (401) with the session cookie the jar still holds.
type RefusalObserver = Box<dyn Fn() + Send + Sync>;

/// An in-memory cookie transport scoped to exactly one validated backend address.
/// It follows no redirects, persists no cookies and performs no policy retries.
/// Clones share cookies within one SDK generation. Cross-generation use must restore
/// a snapshot into a new client so stale responses can mutate only their original jar.
#[derive(Clone)]
pub struct RestClient {
    client: reqwest::Client,
    anonymous: reqwest::Client,
    cookies: Arc<CookieJar>,
    base: url::Url,
    refusals: Arc<OnceLock<RefusalObserver>>,
}

impl RestClient {
    /// Creates a transport using normal Secure-cookie rules.
    /// # Errors
    /// Returns a sanitized address or client-construction failure.
    pub fn new(address: &str) -> Result<Self, Error> {
        Self::create(address, false)
    }

    /// Allows Secure cookies over HTTP solely for literal loopback integration servers.
    /// # Errors
    /// Rejects non-loopback addresses and invalid base URLs.
    pub fn loopback(address: &str) -> Result<Self, Error> {
        Self::create(address, true)
    }

    fn create(address: &str, insecure_loopback: bool) -> Result<Self, Error> {
        Self::with_cookies(address, insecure_loopback, None)
    }

    /// Captures scoped cookies as opaque bytes for the caller's secret store.
    /// # Errors
    /// Returns a sanitized credential failure if the snapshot cannot be represented.
    pub fn credential_snapshot(&self) -> Result<crate::CredentialSnapshot, Error> {
        self.cookies.snapshot(&self.base)
    }

    /// The deadline in the current session token's own claims, if this transport holds a
    /// session token with one. A refresh on any clone moves it.
    #[must_use]
    pub fn session_expiry(&self) -> Option<crate::SessionExpiry> {
        self.cookies.session_expiry()
    }

    /// Restores into a fresh independent transport, never sharing a prior response cookie jar.
    /// # Errors
    /// Rejects invalid addresses and snapshots bound to a different normalized base URL.
    pub fn from_snapshot(
        address: &str,
        snapshot: &crate::CredentialSnapshot,
    ) -> Result<Self, Error> {
        Self::with_cookies(address, false, Some(snapshot))
    }

    /// Restores a fresh transport with the literal-loopback Secure-cookie exception.
    /// # Errors
    /// Rejects non-loopback addresses and invalid or differently scoped snapshots.
    pub fn loopback_from_snapshot(
        address: &str,
        snapshot: &crate::CredentialSnapshot,
    ) -> Result<Self, Error> {
        Self::with_cookies(address, true, Some(snapshot))
    }

    fn with_cookies(
        address: &str,
        insecure_loopback: bool,
        snapshot: Option<&crate::CredentialSnapshot>,
    ) -> Result<Self, Error> {
        let base = validated_base(address, insecure_loopback)?;
        let cookies = Arc::new(match snapshot {
            Some(snapshot) => snapshot.restore(&base, insecure_loopback)?,
            None => CookieJar::new(insecure_loopback),
        });
        let client = reqwest::Client::builder()
            .cookie_provider(Arc::clone(&cookies))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| Error::Transport)?;
        let anonymous = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| Error::Transport)?;
        Ok(Self {
            client,
            anonymous,
            cookies,
            base,
            refusals: Arc::default(),
        })
    }

    pub(crate) fn endpoint(&self, path: &str) -> Result<url::Url, Error> {
        self.base
            .join(path.trim_start_matches('/'))
            .map_err(|_| Error::Address)
    }

    pub(crate) fn gateway_cookie(&self) -> Option<reqwest::header::HeaderValue> {
        self.cookies.cookies(&self.endpoint("ws").ok()?)
    }

    pub(crate) fn request(&self, method: Method, path: &str) -> Result<RequestBuilder, Error> {
        Ok(self.client.request(method, self.endpoint(path)?))
    }

    pub(crate) fn anonymous_request(
        &self,
        method: Method,
        path: &str,
    ) -> Result<RequestBuilder, Error> {
        Ok(self.anonymous.request(method, self.endpoint(path)?))
    }

    /// Calls `observer` whenever a request on this transport or any clone is refused (401)
    /// while the jar still holds the session cookie the request was sent with: a refusal
    /// that renewing the cookie may cure, which a refusal of an older cookie is not. The
    /// API never acts on it. One observer per jar; returns false if one was already set.
    pub fn observe_refusals(&self, observer: impl Fn() + Send + Sync + 'static) -> bool {
        self.refusals.set(Box::new(observer)).is_ok()
    }

    pub(crate) async fn response(&self, request: RequestBuilder) -> Result<Response, Error> {
        let sent_with = self.cookies.session_changes();
        let result = Self::response_inner(&self.client, request).await;
        if matches!(
            result,
            Err(Error::Http { status: 401 } | Error::Problem { status: 401, .. })
        ) && self.cookies.session_changes() == sent_with
            && let Some(observer) = self.refusals.get()
        {
            observer();
        }
        result
    }

    pub(crate) async fn anonymous_response(
        &self,
        request: RequestBuilder,
    ) -> Result<Response, Error> {
        Self::response_inner(&self.anonymous, request).await
    }

    async fn response_inner(
        client: &reqwest::Client,
        request: RequestBuilder,
    ) -> Result<Response, Error> {
        let request = request.build().map_err(|_| Error::NotDispatched)?;
        let response = client.execute(request).await.map_err(|error| {
            if error.is_connect() {
                Error::NotDispatched
            } else {
                Error::Transport
            }
        })?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let status = status.as_u16();
        match response.json::<Problem>().await {
            Ok(problem) => Err(Error::Problem {
                status,
                problem: Box::new(problem),
            }),
            Err(_) => Err(Error::Http { status }),
        }
    }

    pub(crate) async fn json<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
    ) -> Result<T, Error> {
        self.response(request)
            .await?
            .json()
            .await
            .map_err(|_| Error::Decode)
    }

    pub(crate) async fn anonymous_json<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
    ) -> Result<T, Error> {
        self.anonymous_response(request)
            .await?
            .json()
            .await
            .map_err(|_| Error::Decode)
    }

    pub(crate) fn route_request(
        &self,
        route: &Route,
        values: &[String],
    ) -> Result<RequestBuilder, Error> {
        self.request(route.method.clone(), &route.url(values))
    }

    pub(crate) fn anonymous_route_request(
        &self,
        route: &Route,
        values: &[String],
    ) -> Result<RequestBuilder, Error> {
        self.anonymous_request(route.method.clone(), &route.url(values))
    }

    pub(crate) async fn post<B: Serialize, T: DeserializeOwned>(
        &self,
        route: &Route,
        values: &[String],
        body: &B,
    ) -> Result<T, Error> {
        self.json(self.route_request(route, values)?.json(body))
            .await
    }

    /// Reads public discovery metadata.
    /// # Errors
    /// Returns transport, problem or decoding failures.
    pub async fn server(&self) -> Result<Server, Error> {
        self.json(self.route_request(&routes::GET_SERVER, &[])?)
            .await
    }
    /// Creates the initial server.
    /// # Errors
    /// Returns transport, problem or decoding failures.
    pub async fn create_server(
        &self,
        request: &CreateServerRequest,
    ) -> Result<CreateServerResponse, Error> {
        self.post(&routes::POST_SERVER, &[], request).await
    }
    /// Lists authorized channels without advancing read positions.
    /// # Errors
    /// Returns transport, problem or decoding failures.
    pub async fn channels(&self) -> Result<ChannelList, Error> {
        self.json(self.route_request(&routes::GET_CHANNELS, &[])?)
            .await
    }
    /// Creates a channel using the backend's supported create fields.
    /// # Errors
    /// Returns transport, problem or decoding failures.
    pub async fn create_channel(&self, request: &CreateChannelRequest) -> Result<Channel, Error> {
        self.post(&routes::POST_CHANNELS, &[], request).await
    }
    /// Updates a channel.
    /// # Errors
    /// Returns transport, problem or decoding failures.
    pub async fn update_channel(
        &self,
        id: Uuid,
        request: &UpdateChannelRequest,
    ) -> Result<Channel, Error> {
        self.json(
            self.route_request(&routes::PUT_CHANNELS_CHANNEL_ID, &[id.to_string()])?
                .json(request),
        )
        .await
    }
    /// Deletes a channel.
    /// # Errors
    /// Returns transport or backend rejection.
    pub async fn delete_channel(&self, id: Uuid) -> Result<(), Error> {
        self.response(self.route_request(&routes::DELETE_CHANNELS_CHANNEL_ID, &[id.to_string()])?)
            .await
            .map(|_| ())
    }
    /// Fetches one page with a strict, exact tuple cursor. Never marks messages read.
    /// # Errors
    /// Returns transport, problem or decoding failures.
    pub async fn messages(
        &self,
        channel: Uuid,
        query: &HistoryQuery<'_>,
    ) -> Result<MessageListResponse, Error> {
        self.json(
            self.route_request(
                &routes::GET_CHANNELS_CHANNEL_ID_MESSAGES,
                &[channel.to_string()],
            )?
            .query(&query.parameters()),
        )
        .await
    }
    /// Edits a message once.
    /// # Errors
    /// Returns transport, problem or decoding failures.
    pub async fn update_message(
        &self,
        id: Uuid,
        request: &UpdateMessageRequest,
    ) -> Result<Message, Error> {
        self.json(
            self.route_request(&routes::PUT_MESSAGES_MESSAGE_ID, &[id.to_string()])?
                .json(request),
        )
        .await
    }
    /// Deletes a message once.
    /// # Errors
    /// Returns transport or backend rejection.
    pub async fn delete_message(&self, id: Uuid) -> Result<(), Error> {
        self.response(self.route_request(&routes::DELETE_MESSAGES_MESSAGE_ID, &[id.to_string()])?)
            .await
            .map(|_| ())
    }
}

/// Validates and normalizes the sole server scope used by transports and snapshots.
pub(crate) fn validated_base(address: &str, insecure_loopback: bool) -> Result<url::Url, Error> {
    let mut base = url::Url::parse(address).map_err(|_| Error::Address)?;
    if !matches!(base.scheme(), "http" | "https")
        || base.host_str().is_none()
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
        || (insecure_loopback
            && !base.host_str().is_some_and(|host| {
                host.trim_matches(['[', ']'])
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
            }))
    {
        return Err(Error::Address);
    }
    base.set_path(&format!("{}/", base.path().trim_end_matches('/')));
    Ok(base)
}
