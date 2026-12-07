//! Owns clock-free handler lifecycle tests; leaves cookie transport to integration tests.

use super::*;

fn credentials() -> Vec<u8> {
    let password: String = std::iter::once('A')
        .chain((0_u8..16).map(|index| char::from(b'a' + index)))
        .chain(std::iter::once('!'))
        .collect();
    serde_json::to_vec(&json!({"username": "tester", "password": password})).unwrap()
}

#[test]
fn registration_does_not_create_a_session() {
    let mut auth = Auth::new();
    let reply = auth.handle(
        &Config::default(),
        "POST",
        "/auth/register",
        None,
        &credentials(),
    );
    assert_eq!(
        (
            reply.status,
            reply.cookie.is_none(),
            auth.sessions.active(auth.user_of("tester").unwrap()).len()
        ),
        (201, true, 0)
    );
}

#[test]
fn duplicate_registration_is_a_conflict() {
    let mut auth = Auth::new();
    auth.handle(
        &Config::default(),
        "POST",
        "/auth/register",
        None,
        &credentials(),
    );
    assert_eq!(
        auth.handle(
            &Config::default(),
            "POST",
            "/auth/register",
            None,
            &credentials()
        )
        .status,
        409
    );
}

#[test]
fn private_server_requires_temporary_not_user_authorization() {
    let mut auth = Auth::new();
    let config = Config {
        public: false,
        ..Config::default()
    };
    assert_eq!(
        auth.handle(&config, "POST", "/auth/register", None, &credentials())
            .status,
        401
    );
}

#[test]
fn unknown_user_has_invalid_credentials_problem() {
    let mut auth = Auth::new();
    let reply = auth.handle(
        &Config::default(),
        "POST",
        "/auth/login",
        None,
        &credentials(),
    );
    assert_eq!(reply.body.unwrap()["type"], "/errors/invalid-credentials");
}

#[test]
fn malformed_json_is_rejected_before_private_server_gate() {
    let mut auth = Auth::new();
    let config = Config {
        public: false,
        ..Config::default()
    };
    assert_eq!(
        auth.handle(&config, "POST", "/auth/login", None, b"{")
            .status,
        400
    );
}

#[test]
fn discovery_is_public_and_tracks_registered_member_count() {
    let mut auth = Auth::new();
    auth.handle(
        &Config::default(),
        "POST",
        "/auth/register",
        None,
        &credentials(),
    );
    let reply = auth.handle(&Config::default(), "GET", "/server", None, b"");
    assert_eq!(reply.body.unwrap()["member_count"], 1);
}

#[test]
fn absent_server_discovery_returns_not_found() {
    let config = Config {
        server_exists: false,
        ..Config::default()
    };
    assert_eq!(
        Auth::new()
            .handle(&config, "GET", "/server", None, b"")
            .status,
        404
    );
}
