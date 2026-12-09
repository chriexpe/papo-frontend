//! Owns deterministic registration, cookie sessions and discovery; leaves sockets and script timing outside.

mod connections;
mod sessions;

pub(crate) use sessions::{Admission, DEFAULT_LIFETIME_SECS};

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    Config,
    response::{Reply, problem},
};

const CREATED_AT: &str = "2026-01-01T00:00:00Z";

/// The `Auth` cookie's retention (`utils.SessionCookieMaxAge`), not the token's lifetime.
const SESSION_COOKIE_MAX_AGE_SECS: u64 = 30 * 24 * 60 * 60;

/// Routes the backend serves without its JWT middleware: a cookie sent to them is never
/// judged, so a stale one there is not reuse.
const PUBLIC_ROUTES: [(&str, &str); 7] = [
    ("GET", "/server"),
    ("POST", "/auth/register"),
    ("POST", "/auth/login"),
    ("POST", "/auth/login_server"),
    ("POST", "/auth/password_reset"),
    ("POST", "/auth/refresh"),
    ("POST", "/auth/logout"),
];

struct User {
    id: String,
    username: String,
    nickname: Option<String>,
    password: String,
}

pub(crate) struct Auth {
    pub(crate) setup: Option<crate::server_setup::Access>,
    users: BTreeMap<String, User>,
    pub(crate) sessions: sessions::Sessions,
    resets: BTreeMap<String, String>,
    temporary: Vec<String>,
    next_id: u64,
}

#[derive(Deserialize)]
struct Credentials {
    username: String,
    password: String,
}

impl Auth {
    pub(crate) fn new() -> Self {
        Self {
            setup: None,
            users: BTreeMap::new(),
            sessions: sessions::Sessions::default(),
            resets: BTreeMap::new(),
            temporary: Vec::new(),
            next_id: 1,
        }
    }

    fn id(&mut self) -> String {
        let value = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        format!("00000000-0000-4000-8000-{value:012x}")
    }

    pub(crate) fn user_id(&self, cookie: Option<&str>) -> Option<&str> {
        self.sessions.user(cookie?)
    }

    /// Judges the cookie of a `method` `path` request as the backend's middleware would:
    /// public routes never judge it; the others may revoke on reuse or ban.
    pub(crate) fn admit(&mut self, method: &str, path: &str, cookie: Option<&str>) -> Admission {
        if PUBLIC_ROUTES.contains(&(method, path)) {
            return self
                .user_id(cookie)
                .map_or(Admission::Refused, |user| Admission::User(user.to_owned()));
        }
        self.sessions.admit(cookie)
    }

    /// The user id of a registered `username`.
    pub(crate) fn user_of(&self, username: &str) -> Option<&str> {
        self.users.get(username).map(|user| user.id.as_str())
    }

    pub(crate) fn server_exists(&self, config: &Config) -> bool {
        self.setup
            .as_ref()
            .map_or(config.server_exists, |setup| setup.exists)
    }

    fn server_public(&self, config: &Config) -> bool {
        self.setup
            .as_ref()
            .map_or(config.public, |setup| setup.public)
    }

    pub(crate) fn has_active_sessions(&self) -> bool {
        self.users
            .values()
            .any(|user| !self.sessions.active(&user.id).is_empty())
    }

    pub(crate) fn handle(
        &mut self,
        config: &Config,
        method: &str,
        path: &str,
        cookie: Option<&str>,
        body: &[u8],
    ) -> Reply {
        match (method, path) {
            ("GET", "/server") => self.discovery(config),
            ("POST", "/auth/register" | "/auth/login") => {
                self.credentials(config, path, cookie, body)
            }
            ("POST", "/auth/login_server") => self.login_server(config, path, body),
            ("GET", "/auth/whoami") => self.whoami(path, cookie),
            ("POST", "/auth/refresh") => self.refresh(config, path, cookie),
            ("GET", "/auth/connected_devices") => self.devices(path, cookie),
            ("POST", "/auth/drop_connection") => self.drop_connection(path, cookie, body),
            ("POST", "/auth/password_reset") => self.password_reset(config, path, body),
            ("POST", "/auth/logout") => {
                if let Some(cookie) = cookie {
                    self.sessions.logout(cookie);
                }
                Reply::empty().clear_cookie()
            }
            _ => problem(404, "not-found", path),
        }
    }

    fn discovery(&self, config: &Config) -> Reply {
        if !self.server_exists(config) {
            return problem(404, "not-found", "/server");
        }
        Reply::json(
            200,
            json!({
                "id": "00000000-0000-4000-8000-000000000000", "name": config.server_name,
                "icon_blob": null, "icon_format": "", "owner_id": null, "public": self.server_public(config),
                "owner_username": null, "created_at": CREATED_AT, "role_count": 0,
                "member_count": self.users.len(), "channel_count": 0
            }),
        )
    }

    fn credentials(
        &mut self,
        config: &Config,
        path: &str,
        cookie: Option<&str>,
        body: &[u8],
    ) -> Reply {
        let Ok(request) = serde_json::from_slice::<Credentials>(body) else {
            return problem(400, "invalid-param", path);
        };
        let username_chars = request.username.chars().count();
        let password_chars = request.password.chars().count();
        let register = path == "/auth/register";
        if username_chars == 0
            || username_chars > config.max_username_chars
            || password_chars == 0
            || password_chars > config.max_password_chars
            || (register && username_chars < 3)
        {
            return problem(400, "invalid-param", path);
        }
        if self.server_exists(config)
            && !self.server_public(config)
            && !cookie.is_some_and(|value| self.temporary.iter().any(|token| token == value))
        {
            return problem(401, "server-access-required", path);
        }
        if register {
            if password_chars < config.min_password_chars
                || !request.password.chars().any(char::is_uppercase)
                || !request.password.chars().any(|c| !c.is_alphanumeric())
            {
                return problem(400, "invalid-param", path);
            }
            if self.users.contains_key(&request.username) {
                return problem(409, "username-taken", path);
            }
            let id = self.id();
            let reply = Reply::json(
                201,
                json!({"id": id, "username": request.username, "created_at": CREATED_AT}),
            );
            self.users.insert(
                request.username.clone(),
                User {
                    id,
                    username: request.username,
                    nickname: None,
                    password: request.password,
                },
            );
            reply
        } else {
            let Some(user) = self
                .users
                .get(&request.username)
                .filter(|user| user.password == request.password)
            else {
                return problem(401, "invalid-credentials", path);
            };
            let id = user.id.clone();
            let reply = Reply::json(
                200,
                json!({"user": {"id": id, "username": user.username}, "connection_violation": false}),
            );
            let connection = self.id();
            let issued = self
                .sessions
                .issue(&id, connection, config.session_lifetime_secs);
            reply.with_cookie(&issued.token, SESSION_COOKIE_MAX_AGE_SECS)
        }
    }

    fn login_server(&mut self, config: &Config, path: &str, body: &[u8]) -> Reply {
        let Ok(value) = serde_json::from_slice::<Value>(body) else {
            return problem(400, "invalid-param", path);
        };
        let Some(password) = value.get("server_password").and_then(Value::as_str) else {
            return problem(400, "invalid-param", path);
        };
        if password.is_empty() || password.chars().count() > config.max_password_chars {
            return problem(400, "invalid-param", path);
        }
        if !self.server_exists(config) {
            return problem(404, "not-found", path);
        }
        let expected = self
            .setup
            .as_ref()
            .map_or(config.server_password.as_deref(), |setup| {
                setup.password.as_deref()
            });
        if !self.server_public(config) && expected != Some(password) {
            return problem(401, "invalid-credentials", path);
        }
        let token = self.id();
        let reply = Reply::empty().with_cookie(&token, 1_800);
        self.temporary.push(token);
        reply
    }

    /// Renames a registered user and sets its nickname, as an edit on the server would;
    /// sessions stay signed in. Returns false for an unknown or taken username.
    pub(crate) fn rename_user(
        &mut self,
        username: &str,
        new_username: &str,
        nickname: Option<&str>,
    ) -> bool {
        if username != new_username && self.users.contains_key(new_username) {
            return false;
        }
        let Some(mut user) = self.users.remove(username) else {
            return false;
        };
        new_username.clone_into(&mut user.username);
        user.nickname = nickname.map(str::to_owned);
        self.users.insert(new_username.to_owned(), user);
        true
    }

    fn whoami(&self, path: &str, cookie: Option<&str>) -> Reply {
        let Some(user) = self
            .user_id(cookie)
            .and_then(|id| self.users.values().find(|user| user.id == id))
        else {
            return problem(401, "unauthorized", path);
        };
        Reply::json(
            200,
            json!({
                "id": user.id, "username": user.username, "nickname": user.nickname, "avatar_blob": null,
                "avatar_format": "", "status": null, "status_message": null, "typing": null,
                "status_updated_at": null, "created_at": CREATED_AT, "roles": [],
                "settings": {"version": 1, "config": {
                "theme": "system",
                "notifications": {"enabled": true, "messagePreview": true, "sound": true, "mentions": true},
                "display": {"fontSize": "medium", "messageDensity": "normal", "showTimestamps": true, "showAvatars": true}
            }}, "connection_violation": self.sessions.violated(&user.id)
            }),
        )
    }
}

pub(crate) fn cookie_value(headers: &hyper::HeaderMap) -> Option<&str> {
    headers
        .get_all(hyper::header::COOKIE)
        .iter()
        .filter_map(|header| header.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| {
            let (name, value) = pair.trim().split_once('=')?;
            (name == "Auth" && !value.is_empty()).then_some(value)
        })
}

#[cfg(test)]
mod tests;
