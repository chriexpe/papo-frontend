//! Owns the test controls over session tokens: the server's clock, bans, and what refresh
//! and reuse did; the token rules themselves stay with `auth`.

use crate::TestServer;

impl TestServer {
    /// Sets the server's clock, in Unix seconds, for issuing and judging session tokens.
    /// Until this is called the server follows the system clock.
    pub async fn set_clock(&self, unix_secs: u64) {
        self.state.lock().await.auth.sessions.set_clock(unix_secs);
    }

    /// Bans a registered user: every request of theirs is refused with `403 banned`, and a
    /// refresh revokes all their sessions. Returns false for an unknown username.
    pub async fn ban(&self, username: &str) -> bool {
        let mut state = self.state.lock().await;
        let Some(user) = state.auth.user_of(username).map(str::to_owned) else {
            return false;
        };
        state.auth.sessions.ban(&user);
        true
    }

    /// `POST /auth/refresh` requests the handler answered since this fixture started.
    pub async fn refresh_requests(&self) -> u64 {
        self.state.lock().await.auth.sessions.refreshes
    }

    /// How many sessions of `username` the server still accepts (not replaced, revoked or
    /// ended by reuse).
    pub async fn active_sessions(&self, username: &str) -> usize {
        let state = self.state.lock().await;
        state
            .auth
            .user_of(username)
            .map_or(0, |user| state.auth.sessions.active(user).len())
    }

    /// Whether a replaced token of `username` was presented after its grace minute, which
    /// revoked every session of theirs (the backend's `connection_violation`).
    pub async fn connection_violation(&self, username: &str) -> bool {
        let state = self.state.lock().await;
        state
            .auth
            .user_of(username)
            .is_some_and(|user| state.auth.sessions.violated(user))
    }
}
