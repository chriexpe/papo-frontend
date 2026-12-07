//! What the settings show of this machine and app that the settings files don't hold: the
//! tray and start at login (General › System) and the connection and media cache
//! (Diagnostics). Owns the shapes; the shell fills them.

use crate::diagnostics::Link;
use crate::settings::RowId;

/// What General › System shows that the settings files don't hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SystemFacts {
    /// A system tray shows the app's icon now (Close to tray needs one).
    pub(crate) tray_shown: bool,
    /// Whether Papo starts at login, or the value a change on its way asked
    /// for; none where it can't be set.
    pub(crate) start_at_login: Option<bool>,
    /// The line under Start at login while the system asks, or after the
    /// person said no.
    pub(crate) at_login_note: Option<AtLoginNote>,
}

/// What the line under Start at login says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AtLoginNote {
    /// The system is asking the person to allow it.
    Waiting,
    /// The person did not allow it.
    Declined,
}

/// What Diagnostics shows: the panel's account's server and connection,
/// and the media cache.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DiagnosticsFacts {
    /// The server's name; none when no account is signed in.
    pub(crate) server: Option<String>,
    /// Its account's connection, once the SDK said.
    pub(crate) link: Option<Link>,
    pub(crate) storage_usage: Option<crate::diagnostics::StorageUsage>,
    pub(crate) provider_storage: Option<crate::web_view::site_storage::Usage>,
    pub(crate) clearing: bool,
    pub(crate) asking: Option<RowId>,
}
