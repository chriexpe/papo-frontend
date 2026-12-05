//! A portal request's answer (`org.freedesktop.portal.Request`): a portal method that asks the
//! person returns a Request object and answers later with its Response signal. The Response is
//! subscribed to at the path the portal will use before the call, so it can't be missed; a
//! portal that answers at another path (an old one) is followed there. The answer can be missed
//! or never come (the portal restarts, or the person leaves the dialog open), so it is waited
//! for at most as long as the caller says.
//!
//! A request no longer wanted is closed ([`close`]): the portal ends its dialog.
//!
//! Owns the subscription, the wait and the close; what is asked, and what the answer means, is
//! each portal's adapter's (`autostart/portal.rs`, `camera_portal.rs`, `screencast_portal.rs`).

use std::collections::HashMap;
use std::time::Duration;

use futures_util::StreamExt;
use zbus::{OwnedObjectPath, OwnedVariant};

#[zbus::proxy(interface = "org.freedesktop.portal.Request")]
trait Request {
    #[zbus(signal)]
    fn response(&self, response: u32, results: HashMap<String, OwnedVariant>) -> zbus::Result<()>;
}

/// What a request's Response said.
pub(crate) struct Answer {
    /// 0 granted, 1 the person declined, anything else a failure.
    pub(crate) response: u32,
    /// What the portal gave back with it.
    pub(crate) results: HashMap<String, OwnedVariant>,
}

/// How a request ended without an answer.
#[derive(Debug)]
pub(crate) enum Unanswered {
    /// The bus or the portal refused the call or the subscription.
    Bus(zbus::Error),
    /// No answer came in time.
    Silent,
}

impl From<zbus::Error> for Unanswered {
    fn from(error: zbus::Error) -> Self {
        Unanswered::Bus(error)
    }
}

/// A request about to be made: its Response is already subscribed to.
pub(crate) struct Pending {
    token: String,
    predicted: String,
    answers: ResponseStream,
}

impl Pending {
    /// Subscribes to the Response of the request `connection` will make with `token`.
    pub(crate) async fn subscribe(
        connection: &zbus::Connection,
        token: impl Into<String>,
    ) -> zbus::Result<Pending> {
        let token = token.into();
        let predicted = request_path(connection, &token);
        let answers = responses(connection, &predicted).await?;
        Ok(Pending {
            token,
            predicted,
            answers,
        })
    }

    /// The `handle_token` to pass with the request.
    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    /// Where the portal will put the request: known before it is made, so it can be closed even
    /// if what made it is given up first.
    pub(crate) fn predicted(&self) -> Option<OwnedObjectPath> {
        OwnedObjectPath::try_from(self.predicted.as_str()).ok()
    }

    /// Waits up to `wait` for the answer to the request the portal returned as `handle`.
    pub(crate) async fn answer(
        mut self,
        connection: &zbus::Connection,
        handle: &OwnedObjectPath,
        wait: Duration,
    ) -> Result<Answer, Unanswered> {
        if handle.as_str() != self.predicted {
            self.answers = responses(connection, handle.as_str()).await?;
        }
        let signal = tokio::time::timeout(wait, self.answers.next())
            .await
            .map_err(|_| Unanswered::Silent)?
            .ok_or(Unanswered::Silent)?;
        let args = signal.args()?;
        Ok(Answer {
            response: *args.response(),
            results: args.results().clone(),
        })
    }
}

/// Closes the request at `handle`: the portal ends its dialog and never answers. A request
/// already answered, or gone, is no longer there to close: nothing to say.
pub(crate) async fn close(connection: &zbus::Connection, handle: &OwnedObjectPath) {
    let closed = connection
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            handle.as_str(),
            Some("org.freedesktop.portal.Request"),
            "Close",
            &(),
        )
        .await;
    if let Err(error) = closed {
        log::debug!("a portal request didn't close: {error}");
    }
}

/// The Response signals of the request at `path`.
async fn responses(connection: &zbus::Connection, path: &str) -> zbus::Result<ResponseStream> {
    let request = RequestProxy::builder(connection)
        .destination("org.freedesktop.portal.Desktop")
        .path(path.to_owned())
        .build()
        .await?;
    request.receive_response().await
}

/// The Request path the portal gives this connection's request with `token`: the sender's
/// unique name without its `:`, dots as underscores.
fn request_path(connection: &zbus::Connection, token: &str) -> String {
    let sender = connection
        .unique_name()
        .map(|name| name.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    format!("/org/freedesktop/portal/desktop/request/{sender}/{token}")
}

/// The Request path a fake portal on a test bus answers `sender`'s request with `options` at.
#[cfg(test)]
pub(crate) fn fake_request_path(
    header: &zbus::message::Header<'_>,
    options: &HashMap<String, OwnedVariant>,
) -> String {
    let sender = header
        .sender()
        .map(|name| name.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let token = options
        .get("handle_token")
        .and_then(|value| String::try_from(value.clone()).ok())
        .unwrap_or_default();
    format!("/org/freedesktop/portal/desktop/request/{sender}/{token}")
}
