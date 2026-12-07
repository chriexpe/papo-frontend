//! Owns session tokens as the pinned backend issues and judges them; HTTP routes and
//! cookies stay with `auth`.
//!
//! Tokens are JWT-shaped (`exp = iat + lifetime`) so clients read their deadline as they
//! would the backend's, but they are judged by this table, never by a signature. As in
//! the backend: an expired token is refused everywhere but refresh; refresh rotates a
//! token into a new connection and answers a replaced token with the chain's tip; a
//! replaced token is still accepted for the grace minute, and presenting it after that
//! revokes every session of the user; a banned user's refresh revokes everything.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::SystemTime,
};

use base64::Engine as _;
use serde_json::json;

/// How long a rotated token is still accepted (`storage.RefreshGracePeriod`).
pub(crate) const GRACE_SECS: u64 = 60;

/// The backend's session lifetime (`utils.JWTExpiration`).
pub(crate) const DEFAULT_LIFETIME_SECS: u64 = 24 * 60 * 60;

struct Token {
    user: String,
    connection: String,
    issued_at: u64,
    lifetime_secs: u64,
    end: Option<End>,
}

enum End {
    /// Rotated by refresh into `by`, at `at` (Unix seconds).
    Replaced { at: u64, by: String },
    /// Ended by logout, a dropped connection, a password reset, a ban or reuse.
    Revoked,
}

/// What an authenticated route makes of a cookie.
pub(crate) enum Admission {
    User(String),
    /// Missing, unknown, expired or revoked: `401 unauthorized`.
    Refused,
    /// A replaced token past its grace minute: every session of the user is now revoked.
    Reused,
    /// `403 banned`.
    Banned,
}

/// Why a refresh was refused.
pub(crate) enum Refusal {
    Unauthorized,
    Banned,
}

/// An active token of a user.
pub(crate) struct Active {
    pub(crate) token: String,
    pub(crate) connection: String,
    pub(crate) expires_at: u64,
}

/// A rotation's result: the token now current and its connection.
pub(crate) struct Rotated {
    pub(crate) token: String,
    pub(crate) connection: String,
    pub(crate) expires_at: u64,
}

#[derive(Default)]
pub(crate) struct Sessions {
    tokens: BTreeMap<String, Token>,
    /// Unix seconds a test set; the system clock otherwise.
    clock: Option<u64>,
    banned: BTreeSet<String>,
    violations: BTreeSet<String>,
    /// `POST /auth/refresh` requests that reached the handler.
    pub(crate) refreshes: u64,
}

impl Sessions {
    pub(crate) fn now(&self) -> u64 {
        self.clock.unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs())
        })
    }

    pub(crate) fn set_clock(&mut self, unix_secs: u64) {
        self.clock = Some(unix_secs);
    }

    pub(crate) fn issue(&mut self, user: &str, connection: String, lifetime_secs: u64) -> Rotated {
        let issued_at = self.now();
        let expires_at = issued_at.saturating_add(lifetime_secs);
        let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let claims = json!({"sub": user, "jti": connection, "iat": issued_at, "exp": expires_at});
        let token = format!(
            "{}.{}.{}",
            engine.encode(r#"{"alg":"HS256","typ":"JWT"}"#),
            engine.encode(claims.to_string()),
            engine.encode(format!("test-signature-{}", self.tokens.len())),
        );
        self.tokens.insert(
            token.clone(),
            Token {
                user: user.to_owned(),
                connection: connection.clone(),
                issued_at,
                lifetime_secs,
                end: None,
            },
        );
        Rotated {
            token,
            connection,
            expires_at,
        }
    }

    /// The user a non-refresh request with `token` acts as, without side effects.
    pub(crate) fn user(&self, token: &str) -> Option<&str> {
        let entry = self.tokens.get(token)?;
        let now = self.now();
        let accepted = match &entry.end {
            None => true,
            Some(End::Replaced { at, .. }) => now.saturating_sub(*at) <= GRACE_SECS,
            Some(End::Revoked) => false,
        };
        let unexpired = now < entry.issued_at.saturating_add(entry.lifetime_secs);
        (accepted && unexpired && !self.banned.contains(&entry.user)).then_some(&entry.user)
    }

    /// Judges `token` as the backend's middleware does, revoking on reuse or ban.
    pub(crate) fn admit(&mut self, token: Option<&str>) -> Admission {
        let Some(token) = token else {
            return Admission::Refused;
        };
        let Some(entry) = self.tokens.get(token) else {
            return Admission::Refused;
        };
        let user = entry.user.clone();
        let reused = matches!(entry.end, Some(End::Replaced { at, .. })
            if self.now().saturating_sub(at) > GRACE_SECS);
        if self.banned.contains(&user) {
            self.revoke_user(&user);
            return Admission::Banned;
        }
        if reused {
            self.revoke_user(&user);
            self.violations.insert(user);
            return Admission::Reused;
        }
        self.user(token)
            .map_or(Admission::Refused, |user| Admission::User(user.to_owned()))
    }

    /// Rotates `token`, expired or not, or answers a replaced one with its chain's tip.
    pub(crate) fn refresh(
        &mut self,
        token: &str,
        replacement: String,
        lifetime_secs: u64,
    ) -> Result<Rotated, Refusal> {
        self.refreshes = self.refreshes.saturating_add(1);
        let user = self
            .tokens
            .get(token)
            .ok_or(Refusal::Unauthorized)?
            .user
            .clone();
        if self.banned.contains(&user) {
            self.revoke_user(&user);
            return Err(Refusal::Banned);
        }
        let mut current = token.to_owned();
        loop {
            let entry = self.tokens.get(&current).ok_or(Refusal::Unauthorized)?;
            match &entry.end {
                None => break,
                Some(End::Replaced { by, .. }) => current = by.clone(),
                Some(End::Revoked) => return Err(Refusal::Unauthorized),
            }
        }
        if current != token {
            let tip = &self.tokens[&current];
            return Ok(Rotated {
                token: current.clone(),
                connection: tip.connection.clone(),
                expires_at: tip.issued_at.saturating_add(tip.lifetime_secs),
            });
        }
        let rotated = self.issue(&user, replacement, lifetime_secs);
        let at = self.now();
        if let Some(entry) = self.tokens.get_mut(token) {
            entry.end = Some(End::Replaced {
                at,
                by: rotated.token.clone(),
            });
        }
        Ok(rotated)
    }

    /// Logout: an active token is revoked; a replaced one past its grace is reuse.
    pub(crate) fn logout(&mut self, token: &str) {
        match self.admit(Some(token)) {
            Admission::User(_) => {
                if let Some(entry) = self.tokens.get_mut(token)
                    && entry.end.is_none()
                {
                    entry.end = Some(End::Revoked);
                }
            }
            Admission::Refused | Admission::Reused | Admission::Banned => {}
        }
    }

    /// Active (not replaced, not revoked) tokens of `user`.
    pub(crate) fn active(&self, user: &str) -> Vec<Active> {
        self.tokens
            .iter()
            .filter(|(_, entry)| entry.user == user && entry.end.is_none())
            .map(|(token, entry)| Active {
                token: token.clone(),
                connection: entry.connection.clone(),
                expires_at: entry.issued_at.saturating_add(entry.lifetime_secs),
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn connection(&self, token: &str) -> Option<&str> {
        self.tokens
            .get(token)
            .map(|entry| entry.connection.as_str())
    }

    pub(crate) fn revoke(&mut self, token: &str) {
        if let Some(entry) = self.tokens.get_mut(token)
            && entry.end.is_none()
        {
            entry.end = Some(End::Revoked);
        }
    }

    pub(crate) fn revoke_user(&mut self, user: &str) -> usize {
        let mut revoked = 0;
        for entry in self.tokens.values_mut() {
            if entry.user == user && entry.end.is_none() {
                entry.end = Some(End::Revoked);
                revoked += 1;
            }
        }
        revoked
    }

    pub(crate) fn ban(&mut self, user: &str) {
        self.banned.insert(user.to_owned());
    }

    pub(crate) fn violated(&self, user: &str) -> bool {
        self.violations.contains(user)
    }
}

#[cfg(test)]
mod tests {
    //! The backend's token rules on a set clock; no sockets.

    use super::*;

    fn sessions_at(now: u64) -> (Sessions, String) {
        let mut sessions = Sessions::default();
        sessions.set_clock(now);
        let token = sessions.issue("user", "c1".into(), 100).token;
        (sessions, token)
    }

    #[test]
    fn an_expired_token_is_refused_but_still_refreshes() {
        let (mut sessions, token) = sessions_at(1_000);
        sessions.set_clock(1_100);
        assert!(matches!(sessions.admit(Some(&token)), Admission::Refused));
        let rotated = sessions.refresh(&token, "c2".into(), 100).ok().unwrap();
        assert_eq!(rotated.expires_at, 1_200);
        assert!(matches!(
            sessions.admit(Some(&rotated.token)),
            Admission::User(_)
        ));
    }

    #[test]
    fn a_replaced_token_works_for_the_grace_minute_and_then_is_reuse() {
        let (mut sessions, token) = sessions_at(1_000);
        let rotated = sessions.refresh(&token, "c2".into(), 100).ok().unwrap();
        sessions.set_clock(1_000 + GRACE_SECS);
        assert!(matches!(sessions.admit(Some(&token)), Admission::User(_)));
        sessions.set_clock(1_001 + GRACE_SECS);
        assert!(matches!(sessions.admit(Some(&token)), Admission::Reused));
        assert!(sessions.violated("user"));
        assert!(matches!(
            sessions.admit(Some(&rotated.token)),
            Admission::Refused
        ));
    }

    #[test]
    fn refreshing_a_replaced_token_gets_the_tip_without_rotating_again() {
        let (mut sessions, token) = sessions_at(1_000);
        let first = sessions.refresh(&token, "c2".into(), 100).ok().unwrap();
        sessions.set_clock(5_000);
        let again = sessions.refresh(&token, "c3".into(), 100).ok().unwrap();
        assert_eq!(again.connection, first.connection);
        assert_eq!(sessions.active("user").len(), 1);
    }

    #[test]
    fn a_banned_user_cannot_refresh_and_loses_every_session() {
        let (mut sessions, token) = sessions_at(1_000);
        sessions.ban("user");
        assert!(matches!(
            sessions.refresh(&token, "c2".into(), 100),
            Err(Refusal::Banned)
        ));
        assert!(sessions.active("user").is_empty());
    }

    #[test]
    fn a_revoked_token_cannot_refresh() {
        let (mut sessions, token) = sessions_at(1_000);
        sessions.revoke(&token);
        assert!(matches!(
            sessions.refresh(&token, "c2".into(), 100),
            Err(Refusal::Unauthorized)
        ));
    }
}
