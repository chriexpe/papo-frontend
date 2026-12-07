//! Reads the session token's own deadline and identity out of the `Auth` cookie; when to renew,
//! and what a renewal changes, belong to the SDK.
//!
//! The backend's session token is a JWT whose `exp` ends every request but `/auth/refresh`.
//! Its claims are read here without verifying the signature: the backend verifies it, and
//! the SDK only schedules by it. The cookie's own retention (Max-Age) is not this deadline.

use std::time::{Duration, SystemTime};

use base64::Engine as _;
use cookie_store::CookieStore;
use serde::Deserialize;

/// The backend's session cookie.
const SESSION_COOKIE: &str = "Auth";

/// When the backend stops accepting the session token, read from the token's own claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionExpiry {
    /// The token's `exp`: from then on every request but refresh is refused.
    pub expires_at: SystemTime,
    /// The token's `iat`, when it has one; with `expires_at` it gives the token's lifetime.
    pub issued_at: Option<SystemTime>,
}

#[derive(Deserialize)]
struct Claims {
    exp: u64,
    #[serde(default)]
    iat: Option<u64>,
}

/// Whether `cookie` is the session cookie, whatever its value.
pub(super) fn is_session(cookie: &cookie_store::Cookie<'_>) -> bool {
    cookie.name() == SESSION_COOKIE
}

/// The session token among `store`'s unexpired cookies.
pub(super) fn token(store: &CookieStore) -> Option<&str> {
    store
        .iter_unexpired()
        .find(|cookie| cookie.name() == SESSION_COOKIE && !cookie.value().is_empty())
        .map(|cookie| cookie.value())
}

/// The deadline in `token`'s claims; `None` for a token that is not a JWT with a numeric
/// `exp` (an opaque or legacy token), which the SDK treats as having no known deadline.
pub(super) fn expiry(token: &str) -> Option<SessionExpiry> {
    let mut parts = token.split('.');
    let (Some(_header), Some(payload), Some(_signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .ok()?;
    let claims: Claims = serde_json::from_slice(&bytes).ok()?;
    let at = |seconds: u64| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds));
    Some(SessionExpiry {
        expires_at: at(claims.exp)?,
        issued_at: claims.iat.and_then(at),
    })
}

#[cfg(test)]
mod tests {
    //! Claim parsing without cookies, networking or a clock.

    use super::*;

    fn jwt(payload: &str) -> String {
        let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        format!(
            "{}.{}.{}",
            engine.encode(r#"{"alg":"HS256","typ":"JWT"}"#),
            engine.encode(payload),
            engine.encode("signature")
        )
    }

    #[test]
    fn a_jwt_gives_its_exp_and_iat() {
        let expiry = expiry(&jwt(r#"{"sub":"u","jti":"c","iat":1000,"exp":87400}"#)).unwrap();
        assert_eq!(
            expiry.expires_at,
            SystemTime::UNIX_EPOCH + Duration::from_secs(87_400)
        );
        assert_eq!(
            expiry.issued_at,
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1000))
        );
    }

    #[test]
    fn a_jwt_without_iat_still_has_a_deadline() {
        let expiry = expiry(&jwt(r#"{"exp":5}"#)).unwrap();
        assert_eq!(expiry.issued_at, None);
    }

    #[test]
    fn opaque_and_malformed_tokens_have_no_known_deadline() {
        for token in [
            "00000000-0000-4000-8000-000000000001".to_owned(),
            "a.b".to_owned(),
            "a.b.c.d".to_owned(),
            "a.!!!.c".to_owned(),
            jwt(r#"{"iat":1}"#),
            jwt(r#"{"exp":"tomorrow"}"#),
            jwt(r#"{"exp":-1}"#),
            jwt("not json"),
        ] {
            assert_eq!(expiry(&token), None, "{token}");
        }
    }
}
