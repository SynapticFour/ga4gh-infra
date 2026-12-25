// SPDX-License-Identifier: Apache-2.0

//! Introspection decides per resource and honours the broker's revocation list.

use std::time::{SystemTime, UNIX_EPOCH};

use access_decision_service::{build_router, AdsConfig, AppState};
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use rand_chacha::rand_core::SeedableRng;
use rsa::pkcs8::EncodePrivateKey;
use rsa::traits::PublicKeyParts;
use serde_json::{json, Value};
use tower::ServiceExt;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SUB: &str = "researcher@example.org";
const API_KEY: &str = "introspect-test-key";

struct Stack {
    app: Router,
    broker: MockServer,
    key: EncodingKey,
    _dir: tempfile::TempDir,
}

impl Stack {
    async fn start(revoked: &[&str]) -> Self {
        let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(11);
        let private = rsa::PrivateKey::new(&mut rng, 2048).expect("key");
        let pem = private
            .to_pkcs8_pem(rsa::pkcs8::LineEnding::LF)
            .expect("pem");
        let public = private.to_public_key();
        let broker = MockServer::start().await;
        let jwks = json!({"keys": [{
            "kty": "RSA", "kid": "k1", "use": "sig", "alg": "RS256",
            "n": URL_SAFE_NO_PAD.encode(public.n().to_be_bytes_trimmed_vartime()),
            "e": URL_SAFE_NO_PAD.encode(public.e().to_be_bytes_trimmed_vartime()),
        }]});
        for (route, body) in [
            ("/jwks.json", jwks),
            ("/revoked-passports", json!({ "jtis": revoked })),
        ] {
            Mock::given(method("GET"))
                .and(path(route))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .mount(&broker)
                .await;
        }

        let dir = tempfile::tempdir().expect("tempdir");
        std::env::set_var("TEST_ADS_INTROSPECT_BOOTSTRAP", API_KEY);
        let toml = format!(
            r#"
            [server]
            host = "127.0.0.1"
            port = 8090
            external_url = "http://localhost:8090"
            environment = "development"
            [database]
            driver = "sqlite"
            url = "sqlite://{db}"
            auto_migrate = true
            [[oidc.trusted_brokers]]
            issuer = "{issuer}"
            jwks_uri = "{issuer}/jwks.json"
            [auth]
            bootstrap_api_key_env = "TEST_ADS_INTROSPECT_BOOTSTRAP"
            "#,
            db = dir.path().join("ads.sqlite").display(),
            issuer = broker.uri(),
        );
        let config: AdsConfig = config::Config::builder()
            .add_source(config::File::from_str(&toml, config::FileFormat::Toml))
            .build()
            .expect("config")
            .try_deserialize()
            .expect("parse");
        Self {
            app: build_router(AppState::initialize(config).await.expect("state")),
            broker,
            key: EncodingKey::from_rsa_pem(pem.as_bytes()).expect("encoding key"),
            _dir: dir,
        }
    }

    fn passport(&self, jti: &str) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_secs();
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some("k1".to_string());
        let claims = json!({
            "sub": SUB, "iss": self.broker.uri(), "iat": now, "exp": now + 600,
            "jti": jti, "ga4gh_passport_v1": [],
        });
        encode(&header, &claims, &self.key).expect("sign")
    }

    async fn call(
        &self,
        verb: &str,
        uri: &str,
        auth: (&str, &str),
        body: Value,
    ) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(verb)
            .uri(format!("/ads/v1{uri}"))
            .header(auth.0, auth.1)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("request");
        let response = self.app.clone().oneshot(request).await.expect("response");
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn post(&self, uri: &str, auth: (&str, &str), body: Value) -> Value {
        let (status, body) = self.call("POST", uri, auth, body).await;
        assert_eq!(status, StatusCode::OK, "POST {uri}: {body}");
        body
    }

    /// Create a dataset and an approved grant for it. Returns the dataset id.
    async fn granted_dataset(&self, token: &str, external_id: Option<&str>) -> String {
        let bearer = format!("Bearer {token}");
        let key = ("x-api-key", API_KEY);
        let bearer = ("authorization", bearer.as_str());
        let sync = json!({"sub": SUB, "claims": {}, "affiliations": []});
        self.post("/researchers/sync", key, sync).await;
        let dataset = json!({"name": "d", "duo_codes": ["GRU"], "external_id": external_id});
        let dataset = self.post("/datasets", key, dataset).await;
        let project = json!({"researcher_id": SUB, "name": "p", "duo_codes": ["GRU"]});
        let project = self.post("/projects", bearer, project).await;
        let request = json!({
            "researcher_id": SUB, "dataset_id": dataset["id"], "project_id": project["id"],
            // The service refuses a request that states no purpose, so the fixture states one.
            "justification": "Replicating the published cohort analysis on this dataset.",
        });
        let request = self.post("/access-requests", bearer, request).await;
        let id = request["id"].as_str().expect("request id");
        let approve = format!("/dac/requests/{id}/approve");
        self.post(&approve, key, json!({"reason": "ok"})).await;
        dataset["id"].as_str().expect("dataset id").to_string()
    }

    async fn active(&self, token: &str, resource: &str) -> bool {
        let body = json!({"token": token, "resource": resource});
        let body = self.post("/introspect", ("x-api-key", API_KEY), body).await;
        body["active"].as_bool().expect("active")
    }
}

#[tokio::test]
async fn grant_for_one_dataset_does_not_open_another() {
    let stack = Stack::start(&[]).await;
    let token = stack.passport("jti-live");

    let plain = stack.granted_dataset(&token, None).await;
    assert!(stack.active(&token, &plain).await);
    assert!(!stack.active(&token, "never-granted").await);

    stack.granted_dataset(&token, Some("ds1")).await;
    assert!(stack.active(&token, "ds1").await);
    assert!(!stack.active(&token, "ds10").await);
    assert!(!stack.active(&token, "secret-ds1").await);
}

#[tokio::test]
async fn revoked_passport_is_inactive_and_unauthorized() {
    let stack = Stack::start(&["jti-revoked"]).await;
    let live = stack.passport("jti-live");
    stack.granted_dataset(&live, Some("ds1")).await;
    assert!(stack.active(&live, "ds1").await);

    let revoked = stack.passport("jti-revoked");
    assert!(!stack.active(&revoked, "ds1").await);
    let bearer = format!("Bearer {revoked}");
    let (status, _) = stack
        .call("GET", "/me/grants", ("authorization", &bearer), Value::Null)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
