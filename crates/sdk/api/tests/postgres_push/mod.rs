//! Owner-scoped push deletion and token replacement against the pinned isolated backend.
//! Synthetic registrations never start a relay or contact a provider; SDK recovery is tested separately.

use papo_api::{
    Error, ProblemKind, RestClient,
    wire::{LoginRequest, PushDeviceRequest, RegisterRequest},
};

pub(super) async fn verify(owner: &RestClient) {
    let address = std::env::var("PAPO_BACKEND_PROOF_ADDRESS").unwrap();
    let password = std::env::var("PAPO_PROOF_PASSWORD").unwrap();
    let peer = RestClient::loopback(&address).unwrap();
    peer.register(&RegisterRequest {
        username: "push-owner-peer".into(),
        password: password.clone(),
    })
    .await
    .unwrap();
    peer.login(&LoginRequest {
        username: "push-owner-peer".into(),
        password,
    })
    .await
    .unwrap();
    assert_ne!(
        owner.whoami().await.unwrap().id.unwrap(),
        peer.whoami().await.unwrap().id.unwrap(),
    );

    let shared = registration("synthetic-r5-shared");
    owner.register_push_device(&shared).await.unwrap();
    owner_scoped_missing(peer.delete_push_device(&shared).await);
    // Token uniqueness transfers this row to the independently authenticated peer.
    peer.register_push_device(&shared).await.unwrap();
    owner_scoped_missing(owner.delete_push_device(&shared).await);
    // The old owner's rejection left the peer's registration intact.
    peer.delete_push_device(&shared).await.unwrap();
    owner_scoped_missing(peer.delete_push_device(&shared).await);

    let previous = registration("synthetic-r5-before-rotation");
    let rotated = registration("synthetic-r5-after-rotation");
    owner.register_push_device(&previous).await.unwrap();
    owner.register_push_device(&rotated).await.unwrap();
    owner.delete_push_device(&previous).await.unwrap();
    owner_scoped_missing(owner.delete_push_device(&previous).await);
    owner.delete_push_device(&rotated).await.unwrap();

    let original = registration("synthetic-r5-metadata");
    owner.register_push_device(&original).await.unwrap();
    let replacement = PushDeviceRequest {
        platform: Some("ios".into()),
        device_name: Some("replacement".into()),
        ..original.clone()
    };
    owner.register_push_device(&replacement).await.unwrap();
    let token_only_identity = PushDeviceRequest {
        platform: Some("ignored-on-delete".into()),
        provider: Some("ignored-provider".into()),
        app_id: Some("unserved-app".into()),
        device_name: Some("original-metadata-is-not-a-version".into()),
        ..original
    };
    owner
        .delete_push_device(&token_only_identity)
        .await
        .unwrap();
    owner_scoped_missing(owner.delete_push_device(&replacement).await);
    // Provider/app/platform metadata cannot fence a same-user/same-token replacement.
    // The SDK must keep its old-write fence; this backend exposes no registration CAS.
    peer.logout().await.unwrap();
}

fn registration(token: &str) -> PushDeviceRequest {
    PushDeviceRequest {
        token: token.into(),
        platform: Some("android".into()),
        device_name: None,
        provider: Some("fcm".into()),
        app_id: Some("synthetic-proof-app".into()),
    }
}

fn owner_scoped_missing(result: Result<(), Error>) {
    assert!(matches!(
        result,
        Err(Error::Problem { status: 404, problem })
            if problem.kind() == ProblemKind::NotFound
    ));
}
