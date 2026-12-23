// SPDX-License-Identifier: Apache-2.0

//! The node profile in `config/ads.node.example.toml` is a working deployment.
//!
//! A node that holds its own data runs this profile to decide about it: SQLite
//! instead of Postgres, no visa-registry, no broker of its own. These tests
//! load the example file the documentation points at -- not a copy of it -- so
//! that an example which has drifted fails here rather than at the institute
//! that followed it.

use access_decision_service::{build_router, AdsConfig, AppState};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use tower::ServiceExt;

const API_KEY: &str = "node-profile-test-key";

/// The example file, with only the two values a test cannot share overridden:
/// where the database goes, and which environment variable holds the key.
async fn node_app(dir: &std::path::Path) -> Router {
    let example = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/ads.node.example.toml"
    );
    std::env::set_var("TEST_ADS_NODE_BOOTSTRAP", API_KEY);
    let overrides = format!(
        r#"
        [database]
        url = "sqlite://{db}?mode=rwc"
        [auth]
        bootstrap_api_key_env = "TEST_ADS_NODE_BOOTSTRAP"
        "#,
        db = dir.join("ads.sqlite").display(),
    );
    let config: AdsConfig = config::Config::builder()
        .add_source(config::File::with_name(example))
        .add_source(config::File::from_str(&overrides, config::FileFormat::Toml))
        .build()
        .expect("the example config parses")
        .try_deserialize()
        .expect("the example config has every field the service needs");
    build_router(
        AppState::initialize(config)
            .await
            .expect("the node profile starts: SQLite migrates, no Postgres is contacted"),
    )
}

/// The service key goes in `x-api-key`. An `Authorization: Bearer` is a researcher's
/// token, not a service key, and sending one there produces a refusal for a different
/// reason -- which would make these tests pass without proving anything.
async fn status(app: &Router, verb: &str, uri: &str, key: Option<&str>, body: &str) -> StatusCode {
    let mut request = Request::builder().method(verb).uri(uri);
    if let Some(key) = key {
        request = request.header("x-api-key", key);
    }
    if verb == "POST" {
        request = request.header("content-type", "application/json");
    }
    app.clone()
        .oneshot(request.body(Body::from(body.to_string())).expect("request"))
        .await
        .expect("response")
        .status()
}

#[tokio::test]
async fn the_node_profile_serves_the_endpoints_a_resource_server_needs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = node_app(dir.path()).await;

    // The migration really ran: an empty catalogue is an answer, a 500 is not.
    assert_eq!(
        status(&app, "GET", "/ads/v1/catalog/datasets", None, "").await,
        StatusCode::OK,
    );
    // Introspection is what a resource server asks before it hands out data,
    // and it is not open: without the key there is no decision to be had.
    assert_eq!(
        status(&app, "POST", "/ads/v1/introspect", None, r#"{"token":"x"}"#).await,
        StatusCode::UNAUTHORIZED,
    );
    // With the key, the service gets as far as the token and finds it unusable. The body
    // is the one Ferrum sends, dataset_id included: the ADS takes a UUID there, so a node
    // whose dataset ids are human-readable names would see every request refused for
    // failing to parse rather than for lacking a grant.
    assert_eq!(
        status(
            &app,
            "POST",
            "/ads/v1/introspect",
            Some(API_KEY),
            r#"{"token":"not-a-jwt","resource":"drs:obj1","action":"read",
                "dataset_id":"6f1e9d1c-0b5a-4a7e-9c2f-2a3b4c5d6e7f"}"#
        )
        .await,
        StatusCode::BAD_REQUEST,
    );

    // A dataset id that is not a UUID does not reach the decision at all. This is the
    // mistake an operator makes first, and it is worth it failing loudly in a test here
    // rather than quietly at a node where every reader is turned away.
    assert_eq!(
        status(
            &app,
            "POST",
            "/ads/v1/introspect",
            Some(API_KEY),
            r#"{"token":"not-a-jwt","resource":"drs:obj1","dataset_id":"pathogen-za-2026"}"#
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
    );
}

#[tokio::test]
async fn the_node_profile_says_plainly_that_it_cannot_sign_visas() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = node_app(dir.path()).await;

    // The profile leaves [visa_registry] out, so signed visas are unavailable. The
    // deployment is not broken, and the answer must not suggest it is: before this
    // test the handler returned 500 and "an internal error occurred", which sends an
    // operator looking for a fault that does not exist. 501 says the request was
    // understood and this deployment does not implement it.
    let code = status(
        &app,
        "GET",
        "/ads/v1/researchers/someone@example.org/signed-visas",
        Some(API_KEY),
        "",
    )
    .await;
    assert_eq!(
        code,
        StatusCode::NOT_IMPLEMENTED,
        "a node without a registry must say so, not look broken",
    );
}
