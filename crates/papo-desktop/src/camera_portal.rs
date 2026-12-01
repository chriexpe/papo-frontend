//! The Camera portal (`org.freedesktop.portal.Camera`, `docs/design.md` §17 Open "Linux
//! plumbing"): access to the cameras, which the portal asks the person for once and then
//! remembers. Asked only on a press that needs a camera (turning it on, Join with it, Test camera,
//! the camera list), never by opening a page or a conversation. Granted, the portal opens a
//! `PipeWire` remote that shows only the cameras; its fd is what `camera_source` opens them
//! through.
//!
//! Owns the request and what its answer means; holding the remote is `camera_source`'s.

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::time::Duration;

use zbus::{OwnedObjectPath, Variant};

use crate::portal_request::{Pending, Unanswered};

/// How long the portal's answer is waited for; long enough for a person to read its dialog.
const ANSWER_WAIT: Duration = Duration::from_secs(300);

/// The token the request's object path ends in.
const REQUEST_TOKEN: &str = "papo_camera";

#[zbus::proxy(
    interface = "org.freedesktop.portal.Camera",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait Camera {
    fn access_camera(&self, options: HashMap<&str, Variant<'_>>) -> zbus::Result<OwnedObjectPath>;

    fn open_pipe_wire_remote(
        &self,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<zbus::OwnedFd>;

    #[zbus(property)]
    fn is_camera_present(&self) -> zbus::Result<bool>;
}

/// What asking for the cameras came to.
#[derive(Debug)]
pub(crate) enum CameraAccess {
    /// Granted: the `PipeWire` remote that shows the cameras.
    Granted(OwnedFd),
    /// The person said no (the portal remembers it; asking again answers the same at once).
    Declined,
    /// The portal sees no camera.
    NoCamera,
    /// There is no Camera portal on this desktop.
    NoPortal,
    /// The portal failed, or gave no answer in time.
    Failed,
}

/// Asks the Camera portal for the cameras over `connection`.
pub(crate) async fn ask(connection: &zbus::Connection) -> CameraAccess {
    ask_within(connection, ANSWER_WAIT).await
}

/// [`ask`], waiting `wait` for the person's answer.
async fn ask_within(connection: &zbus::Connection, wait: Duration) -> CameraAccess {
    let Ok(portal) = CameraProxy::new(connection).await else {
        return CameraAccess::NoPortal;
    };
    // An unreadable property is a desktop without the Camera portal (or without any portal).
    match portal.is_camera_present().await {
        Ok(true) => {}
        Ok(false) => return CameraAccess::NoCamera,
        Err(error) => {
            log::info!("no Camera portal: {error}");
            return CameraAccess::NoPortal;
        }
    }
    match granted(connection, &portal, wait).await {
        Ok(true) => {}
        Ok(false) => return CameraAccess::Declined,
        Err(error) => {
            log::warn!("the Camera portal failed: {error:?}");
            return CameraAccess::Failed;
        }
    }
    match portal.open_pipe_wire_remote(HashMap::new()).await {
        Ok(remote) => CameraAccess::Granted(remote.into()),
        Err(error) => {
            log::warn!("the Camera portal's PipeWire remote didn't open: {error}");
            CameraAccess::Failed
        }
    }
}

/// Whether the person granted the cameras: `AccessCamera` and its Response (0 granted, 1
/// declined, anything else a failure).
async fn granted(
    connection: &zbus::Connection,
    portal: &CameraProxy<'_>,
    wait: Duration,
) -> Result<bool, Unanswered> {
    let pending = Pending::subscribe(connection, REQUEST_TOKEN).await?;
    let options = HashMap::from([("handle_token", Variant::from(pending.token()))]);
    let handle = portal.access_camera(options).await?;
    let answer = pending.answer(connection, &handle, wait).await?;
    match answer.response {
        0 => Ok(true),
        1 => Ok(false),
        other => {
            log::warn!("the Camera portal answered {other}");
            Err(Unanswered::Silent)
        }
    }
}

#[cfg(test)]
mod tests {
    //! The portal on a private bus.

    use super::*;
    use crate::private_bus::PrivateBus;
    use std::os::fd::AsFd;
    use std::os::unix::net::UnixStream;
    use zbus::OwnedVariant;

    /// How the fake portal answers.
    #[derive(Clone, Copy)]
    enum Answer {
        Grant,
        Decline,
        Fail,
        Never,
    }

    struct FakePortal {
        present: bool,
        answer: Answer,
        /// The remote handed out: one end of a socket pair.
        remote: UnixStream,
    }

    #[zbus::interface(name = "org.freedesktop.portal.Camera")]
    impl FakePortal {
        async fn access_camera(
            &self,
            #[zbus(header)] header: zbus::message::Header<'_>,
            #[zbus(connection)] connection: &zbus::Connection,
            options: HashMap<String, OwnedVariant>,
        ) -> OwnedObjectPath {
            let path = crate::portal_request::fake_request_path(&header, &options);
            let response = match self.answer {
                Answer::Grant => Some(0u32),
                Answer::Decline => Some(1),
                Answer::Fail => Some(2),
                Answer::Never => None,
            };
            if let Some(response) = response {
                let results: HashMap<&str, Variant<'_>> = HashMap::new();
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

        #[expect(
            clippy::needless_pass_by_value,
            reason = "zbus hands an interface method its arguments by value"
        )]
        fn open_pipe_wire_remote(&self, options: HashMap<String, OwnedVariant>) -> zbus::OwnedFd {
            assert!(options.is_empty(), "Papo asks for the remote as it comes");
            self.remote.as_fd().try_clone_to_owned().unwrap().into()
        }

        #[zbus(property)]
        fn is_camera_present(&self) -> bool {
            self.present
        }
    }

    async fn ask_portal(present: bool, answer: Answer, wait: Duration) -> CameraAccess {
        let bus = PrivateBus::start();
        let remote = UnixStream::pair().unwrap().0;
        let _portal = bus
            .builder()
            .name("org.freedesktop.portal.Desktop")
            .serve_at(
                "/org/freedesktop/portal/desktop",
                FakePortal {
                    present,
                    answer,
                    remote,
                },
            )
            .build()
            .await
            .unwrap();
        let app = bus.connect().await;
        ask_within(&app, wait).await
    }

    #[tokio::test]
    async fn granted_the_portal_hands_over_the_cameras_remote() {
        let access = ask_portal(true, Answer::Grant, ANSWER_WAIT).await;
        assert!(matches!(access, CameraAccess::Granted(_)), "{access:?}");
    }

    #[tokio::test]
    async fn declined_failed_or_silent_gives_no_remote() {
        assert!(matches!(
            ask_portal(true, Answer::Decline, ANSWER_WAIT).await,
            CameraAccess::Declined
        ));
        assert!(matches!(
            ask_portal(true, Answer::Fail, ANSWER_WAIT).await,
            CameraAccess::Failed
        ));
        // The fake never answers, so the outcome doesn't hang on the clock; the wait is short
        // only to end the test soon.
        assert!(matches!(
            ask_portal(true, Answer::Never, Duration::from_millis(50)).await,
            CameraAccess::Failed
        ));
    }

    #[tokio::test]
    async fn without_a_camera_nothing_is_asked() {
        // The fake would grant: no camera means the person is never asked.
        assert!(matches!(
            ask_portal(false, Answer::Grant, ANSWER_WAIT).await,
            CameraAccess::NoCamera
        ));
    }

    #[tokio::test]
    async fn a_desktop_without_the_portal_says_so() {
        let bus = PrivateBus::start();
        let app = bus.connect().await;
        assert!(matches!(
            ask_within(&app, ANSWER_WAIT).await,
            CameraAccess::NoPortal
        ));
    }
}
