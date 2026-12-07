//! Owns cookie rotation, connection records and one-use reset links; sockets stay with the gateway.

#[cfg(test)]
mod tests;

use serde::Deserialize;
use serde_json::json;

use super::{Auth, CREATED_AT, SESSION_COOKIE_MAX_AGE_SECS, sessions::Refusal};
use crate::{
    Config,
    response::{Reply, problem},
};

#[derive(Deserialize)]
struct DropRequest {
    connection_id: String,
}

#[derive(Deserialize)]
struct ResetRequest {
    token: String,
    password: String,
}

impl Auth {
    pub(super) fn refresh(&mut self, config: &Config, path: &str, cookie: Option<&str>) -> Reply {
        let Some(token) = cookie else {
            return problem(401, "unauthorized", path).clear_cookie();
        };
        let replacement = self.id();
        match self
            .sessions
            .refresh(token, replacement, config.session_lifetime_secs)
        {
            Ok(rotated) => Reply::json(
                200,
                json!({"connection": connection_record(&rotated.connection, rotated.expires_at)}),
            )
            .with_cookie(&rotated.token, SESSION_COOKIE_MAX_AGE_SECS),
            Err(Refusal::Unauthorized) => problem(401, "unauthorized", path).clear_cookie(),
            Err(Refusal::Banned) => problem(403, "banned", path).clear_cookie(),
        }
    }

    pub(super) fn devices(&self, path: &str, cookie: Option<&str>) -> Reply {
        let Some(user) = self.user_id(cookie) else {
            return problem(401, "unauthorized", path);
        };
        let connections: Vec<_> = self
            .sessions
            .active(user)
            .into_iter()
            .map(|active| connection_record(&active.connection, active.expires_at))
            .collect();
        Reply::json(200, json!({"connections": connections}))
    }

    pub(super) fn drop_connection(
        &mut self,
        path: &str,
        cookie: Option<&str>,
        body: &[u8],
    ) -> Reply {
        let Some(user) = self.user_id(cookie).map(str::to_owned) else {
            return problem(401, "unauthorized", path);
        };
        let Ok(request) = serde_json::from_slice::<DropRequest>(body) else {
            return problem(400, "invalid-param", path);
        };
        let all = request.connection_id.eq_ignore_ascii_case("ALL");
        if !all && !valid_id(&request.connection_id) {
            return problem(400, "invalid-param", path);
        }
        let tokens: Vec<_> = self
            .sessions
            .active(&user)
            .into_iter()
            .filter(|active| all || active.connection == request.connection_id)
            .map(|active| active.token)
            .collect();
        if tokens.is_empty() && !all {
            return problem(404, "not-found", path);
        }
        let clear = cookie.is_some_and(|cookie| tokens.iter().any(|token| token == cookie));
        for token in &tokens {
            self.sessions.revoke(token);
        }
        let reply = Reply::json(200, json!({"dropped": tokens.len()}));
        if clear { reply.clear_cookie() } else { reply }
    }

    pub(crate) fn issue_password_reset(&mut self, username: &str) -> Option<String> {
        let user = self.users.get(username)?.id.clone();
        let token = self.id();
        self.resets.insert(token.clone(), user);
        Some(token)
    }

    pub(super) fn password_reset(&mut self, config: &Config, path: &str, body: &[u8]) -> Reply {
        let Ok(request) = serde_json::from_slice::<ResetRequest>(body) else {
            return problem(400, "invalid-param", path);
        };
        if request.token.is_empty() || !valid_password(config, &request.password) {
            return problem(400, "invalid-param", path);
        }
        let Some(user_id) = self.resets.remove(&request.token) else {
            return problem(410, "reset-link-invalid", path);
        };
        let Some(user) = self.users.values_mut().find(|user| user.id == user_id) else {
            return problem(410, "reset-link-invalid", path);
        };
        user.password = request.password;
        self.sessions.revoke_user(&user_id);
        Reply::json(200, json!({"response": "Password updated successfully"}))
    }
}

/// A connection as the backend shows it: `expires_at` is its token's `exp`.
fn connection_record(id: &str, expires_at: u64) -> serde_json::Value {
    let expires_at = i64::try_from(expires_at)
        .ok()
        .and_then(|seconds| chrono::DateTime::from_timestamp(seconds, 0))
        .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    json!({"id": id, "created_at": CREATED_AT, "expires_at": expires_at})
}

fn valid_password(config: &Config, password: &str) -> bool {
    let chars = password.chars().count();
    (config.min_password_chars..=config.max_password_chars).contains(&chars)
        && password.chars().any(char::is_uppercase)
        && password
            .chars()
            .any(|character| !character.is_alphanumeric())
}

fn valid_id(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| {
            if [8, 13, 18, 23].contains(&index) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}
