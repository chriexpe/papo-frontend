//! The Background portal inside Flatpak (`org.freedesktop.portal.Background`):
//! `RequestBackground` with `autostart` and the command line
//! `papo-desktop --at-login`. The answer comes as the Response signal of a
//! Request object.
//!
//! Owns the request and reading its answer. The answer can be missed or
//! never come (the portal restarts, or the person leaves the dialog open),
//! so it is waited for at most [`ANSWER_WAIT`].

use std::collections::HashMap;
use std::time::Duration;

use futures_util::StreamExt;
use zbus::{OwnedObjectPath, OwnedVariant, Variant};

use super::{AT_LOGIN_ARG, AutostartError};

/// How long the portal's answer is waited for; long enough for a person to
/// read its dialog.
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(300);

/// The token the request's object path ends in.
const REQUEST_TOKEN: &str = "papo_autostart";

/// The binary the portal starts inside the sandbox (the manifest's
/// `command`).
const SANDBOX_COMMAND: &str = "papo-desktop";

#[zbus::proxy(
    interface = "org.freedesktop.portal.Background",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait Background {
    fn request_background(
        &self,
        parent_window: &str,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;
}

#[zbus::proxy(interface = "org.freedesktop.portal.Request")]
trait Request {
    #[zbus(signal)]
    fn response(&self, response: u32, results: HashMap<String, OwnedVariant>) -> zbus::Result<()>;
}

/// The Response signals of the request at `path`.
async fn responses(
    connection: &zbus::Connection,
    path: &str,
) -> Result<ResponseStream, AutostartError> {
    let request = RequestProxy::builder(connection)
        .destination("org.freedesktop.portal.Desktop")
        .path(path.to_owned())
        .build()
        .await?;
    Ok(request.receive_response().await?)
}

/// Asks the Background portal to start Papo at login (`on`) or not; what it
/// granted. A person who declines leaves it off.
///
/// The Response is subscribed to at the path the portal will use before the
/// call, so it can't be missed. A portal that answers at another path (an
/// old one) is followed there.
pub(super) async fn request_background(
    connection: &zbus::Connection,
    on: bool,
) -> Result<bool, AutostartError> {
    request_background_within(connection, on, ANSWER_WAIT).await
}

/// [`request_background`], waiting `wait` for the answer.
async fn request_background_within(
    connection: &zbus::Connection,
    on: bool,
    wait: Duration,
) -> Result<bool, AutostartError> {
    let predicted = request_path(connection);
    let mut answers = responses(connection, &predicted).await?;
    let commandline = vec![SANDBOX_COMMAND.to_owned(), AT_LOGIN_ARG.to_owned()];
    let options = HashMap::from([
        ("handle_token", Variant::from(REQUEST_TOKEN)),
        ("autostart", Variant::from(on)),
        ("commandline", Variant::from(commandline)),
        ("dbus-activatable", Variant::from(false)),
    ]);
    let handle = BackgroundProxy::new(connection)
        .await?
        .request_background("", options)
        .await?;
    if handle.as_str() != predicted {
        answers = responses(connection, handle.as_str()).await?;
    }
    let answer = tokio::time::timeout(wait, answers.next())
        .await
        .map_err(|_| AutostartError::PortalSilent)?
        .ok_or(AutostartError::PortalSilent)?;
    granted(&answer.args()?)
}

/// The Request path the portal gives this connection's request: the
/// sender's unique name without its `:`, dots as underscores.
fn request_path(connection: &zbus::Connection) -> String {
    let sender = connection
        .unique_name()
        .map(|name| name.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    format!("/org/freedesktop/portal/desktop/request/{sender}/{REQUEST_TOKEN}")
}

/// What a Response says holds: 0 is granted (with what holds), 1 the
/// person declined (off), anything else a failure.
fn granted(answer: &ResponseArgs<'_>) -> Result<bool, AutostartError> {
    match *answer.response() {
        0 => answer
            .results()
            .get("autostart")
            .and_then(|value| bool::try_from(value).ok())
            .ok_or(AutostartError::PortalFailed),
        1 => Ok(false),
        _ => Err(AutostartError::PortalFailed),
    }
}

#[cfg(test)]
mod tests {
    //! The portal on a private bus.

    use super::*;
    use crate::private_bus::PrivateBus;

    /// How the fake portal answers.
    #[derive(Clone, Copy)]
    enum Answer {
        /// Grants what was asked.
        Grant,
        /// Grants, without saying what holds.
        GrantSilently,
        /// The person declined.
        Decline,
        /// The request failed.
        Fail,
        /// No Response at all.
        Never,
    }

    /// The Background portal: it answers each request through the request's
    /// own object, as xdg-desktop-portal does.
    struct FakePortal {
        answer: Answer,
    }

    #[zbus::interface(name = "org.freedesktop.portal.Background")]
    impl FakePortal {
        async fn request_background(
            &self,
            #[zbus(header)] header: zbus::message::Header<'_>,
            #[zbus(connection)] connection: &zbus::Connection,
            parent_window: &str,
            options: HashMap<String, OwnedVariant>,
        ) -> OwnedObjectPath {
            // A request from the settings, which has no window handle to give.
            assert_eq!(parent_window, "");
            let sender = header
                .sender()
                .map(|name| name.trim_start_matches(':').replace('.', "_"))
                .unwrap_or_default();
            let token = options
                .get("handle_token")
                .and_then(|value| String::try_from(value.clone()).ok())
                .unwrap_or_default();
            let autostart = options
                .get("autostart")
                .and_then(|value| bool::try_from(value).ok())
                .unwrap_or(false);
            let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
            let reply = match self.answer {
                Answer::Grant => Some((0u32, Some(autostart))),
                Answer::GrantSilently => Some((0, None)),
                Answer::Decline => Some((1, None)),
                Answer::Fail => Some((2, None)),
                Answer::Never => None,
            };
            if let Some((response, holds)) = reply {
                let results: HashMap<&str, Variant<'_>> = holds
                    .map(|holds| ("autostart", Variant::from(holds)))
                    .into_iter()
                    .collect();
                connection
                    .emit_signal(
                        header.sender(),
                        path.as_str(),
                        "org.freedesktop.portal.Request",
                        "Response",
                        &(response, results),
                    )
                    .await
                    .unwrap();
            }
            OwnedObjectPath::try_from(path).unwrap()
        }
    }

    async fn ask(answer: Answer, on: bool) -> Result<bool, AutostartError> {
        ask_within(answer, on, ANSWER_WAIT).await
    }

    async fn ask_within(answer: Answer, on: bool, wait: Duration) -> Result<bool, AutostartError> {
        let bus = PrivateBus::start();
        let _portal = bus
            .builder()
            .name("org.freedesktop.portal.Desktop")
            .serve_at("/org/freedesktop/portal/desktop", FakePortal { answer })
            .build()
            .await
            .unwrap();
        let app = bus.connect().await;
        request_background_within(&app, on, wait).await
    }

    #[tokio::test]
    async fn what_the_portal_grants_is_what_holds() {
        assert!(ask(Answer::Grant, true).await.unwrap());
        assert!(!ask(Answer::Grant, false).await.unwrap());
    }

    #[tokio::test]
    async fn a_declined_request_leaves_it_off() {
        assert!(!ask(Answer::Decline, true).await.unwrap());
    }

    #[tokio::test]
    async fn a_failed_request_or_a_grant_that_says_nothing_is_a_failure() {
        assert!(matches!(
            ask(Answer::Fail, true).await,
            Err(AutostartError::PortalFailed)
        ));
        assert!(matches!(
            ask(Answer::GrantSilently, true).await,
            Err(AutostartError::PortalFailed)
        ));
    }

    #[tokio::test]
    async fn a_portal_that_never_answers_is_given_up_on() {
        // The fake never answers, so the outcome doesn't hang on the clock;
        // the wait is short only to end the test soon.
        assert!(matches!(
            ask_within(Answer::Never, true, Duration::from_millis(50)).await,
            Err(AutostartError::PortalSilent)
        ));
    }
}
