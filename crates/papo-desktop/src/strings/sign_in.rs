//! The server and account screens' strings (`docs/design.md` §7), and the
//! "Connected to" pill that follows them. The catalog entries are `sign_in.*`
//! and `toast.*`.

use super::{I18N, Key, catalog};

/// The server step's title.
pub(crate) fn add_server() -> &'static str {
    text!("sign_in.add_server")
}

/// The address field's label.
pub(crate) fn address() -> &'static str {
    text!("sign_in.address")
}

/// The example in the empty address field.
pub(crate) fn address_placeholder() -> &'static str {
    text!("sign_in.address_placeholder")
}

/// The server step's button.
pub(crate) fn connect() -> &'static str {
    text!("sign_in.connect")
}

/// The server step's button while the server is probed.
pub(crate) fn connecting() -> &'static str {
    text!("sign_in.connecting")
}

/// What assistive technology announces for the popup's ✕.
pub(crate) fn close() -> &'static str {
    text!("sign_in.close")
}

/// The server password field's label.
pub(crate) fn server_password() -> &'static str {
    text!("sign_in.server_password")
}

/// The server password step's button.
pub(crate) fn unlock() -> &'static str {
    text!("sign_in.unlock")
}

/// The server password step's button while it is checked.
pub(crate) fn unlocking() -> &'static str {
    text!("sign_in.unlocking")
}

/// The link back to the server step.
pub(crate) fn change_server() -> &'static str {
    text!("sign_in.change_server")
}

/// The username field's label.
pub(crate) fn username() -> &'static str {
    text!("sign_in.username")
}

/// The password field's label.
pub(crate) fn password() -> &'static str {
    text!("sign_in.password")
}

/// The sign-in step's button.
pub(crate) fn sign_in() -> &'static str {
    text!("sign_in.sign_in")
}

/// The sign-in step's button while it signs in.
pub(crate) fn signing_in() -> &'static str {
    text!("sign_in.signing_in")
}

/// The create-account step's button, and the link to it.
pub(crate) fn create_account() -> &'static str {
    text!("sign_in.create_account")
}

/// The create-account step's button while it registers and signs in.
pub(crate) fn creating_account() -> &'static str {
    text!("sign_in.creating_account")
}

/// The link from create account back to sign in.
pub(crate) fn have_account() -> &'static str {
    text!("sign_in.have_account")
}

/// The new password's rules, under its field.
pub(crate) fn password_hint() -> &'static str {
    text!("sign_in.password_hint")
}

/// The button that shows a password's characters.
pub(crate) fn show() -> &'static str {
    text!("sign_in.show")
}

/// The button that hides a password's characters.
pub(crate) fn hide() -> &'static str {
    text!("sign_in.hide")
}

/// What assistive technology announces for Show.
pub(crate) fn show_password() -> &'static str {
    text!("sign_in.show_password")
}

/// What assistive technology announces for Hide.
pub(crate) fn hide_password() -> &'static str {
    text!("sign_in.hide_password")
}

/// A feedback line's action that sends the step again.
pub(crate) fn try_again() -> &'static str {
    text!("sign_in.try_again")
}

/// The already-added line's action.
pub(crate) fn open() -> &'static str {
    text!("sign_in.open")
}

/// The address names a scheme other than HTTP or HTTPS.
pub(crate) fn error_scheme() -> &'static str {
    text!("sign_in.error.scheme")
}

/// The address holds a username or password.
pub(crate) fn error_userinfo() -> &'static str {
    text!("sign_in.error.userinfo")
}

/// The address holds a `?` query.
pub(crate) fn error_query() -> &'static str {
    text!("sign_in.error.query")
}

/// The address holds a `#` fragment.
pub(crate) fn error_fragment() -> &'static str {
    text!("sign_in.error.fragment")
}

/// The address is not an address.
pub(crate) fn error_invalid() -> &'static str {
    text!("sign_in.error.invalid")
}

/// Plain HTTP to a host that is not local.
pub(crate) fn error_unencrypted() -> &'static str {
    text!("sign_in.error.unencrypted")
}

/// The probe got no usable answer.
pub(crate) fn error_unreachable() -> &'static str {
    text!("sign_in.error.unreachable")
}

/// A Papo server that has not been set up.
pub(crate) fn error_not_set_up() -> &'static str {
    text!("sign_in.error.not_set_up")
}

/// Something that is not a Papo server answered.
pub(crate) fn error_not_papo() -> &'static str {
    text!("sign_in.error.not_papo")
}

/// The server rejected its password.
pub(crate) fn error_wrong_server_password() -> &'static str {
    text!("sign_in.error.wrong_server_password")
}

/// The server rejected the username or password.
pub(crate) fn error_wrong_credentials() -> &'static str {
    text!("sign_in.error.wrong_credentials")
}

/// The account is banned.
pub(crate) fn error_banned() -> &'static str {
    text!("sign_in.error.banned")
}

/// Too many attempts.
pub(crate) fn error_rate_limited() -> &'static str {
    text!("sign_in.error.rate_limited")
}

/// An account step got no usable answer.
pub(crate) fn error_no_response() -> &'static str {
    text!("sign_in.error.no_response")
}

/// Create account asked for a taken username.
pub(crate) fn error_name_taken() -> &'static str {
    text!("sign_in.error.name_taken")
}

/// The keyring refused to keep the credentials.
pub(crate) fn error_keyring() -> &'static str {
    text!("sign_in.error.keyring")
}

/// A failure no other line names.
pub(crate) fn error_failed() -> &'static str {
    text!("sign_in.error.failed")
}

/// The server password's access lapsed during sign-in.
pub(crate) fn notice_access_expired() -> &'static str {
    text!("sign_in.notice.access_expired")
}

/// A saved account must sign in again.
pub(crate) fn notice_session_expired() -> &'static str {
    text!("sign_in.notice.session_expired")
}

/// What assistive technology announces for a pill's ✕.
pub(crate) fn dismiss() -> &'static str {
    text!("toast.dismiss")
}

/// The already-added line, naming the saved server.
pub(crate) fn error_already_added(server: &str) -> String {
    template!("sign_in.error.already_added", "server" => server)
}

/// The pill shown once signed in, naming the server.
pub(crate) fn connected_to(server: &str) -> String {
    template!("toast.connected", "server" => server)
}

/// The first-run Appearance step's way on, to the server step (`docs/design.md` §7).
pub(crate) fn first_run_continue() -> &'static str {
    text!("first_run.continue")
}

/// The server step's way back to Appearance on first run; drawn after the `arrow-left` icon.
pub(crate) fn first_run_back_to_appearance() -> &'static str {
    text!("first_run.back_to_appearance")
}
