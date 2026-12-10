// SPDX-License-Identifier: Apache-2.0

//! OpenAPI document for the routes this broker registers.

use std::sync::OnceLock;

use serde_json::Value;

pub fn document() -> &'static Value {
    static DOC: OnceLock<Value> = OnceLock::new();
    DOC.get_or_init(|| {
        ga4gh_http::openapi::load_spec(include_str!("../openapi.json"), env!("CARGO_PKG_VERSION"))
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use crate::app::{build_router, registered_paths, AppState};
    use crate::auth_codes::AuthCodeStore;
    use crate::config::BrokerConfig;
    use crate::keys::SigningKeys;
    use crate::passport_ledger::PassportLedger;
    use crate::profile::ProfileStore;
    use crate::session::SessionManager;
    use crate::upstream::{build_http_client, UpstreamRegistry};
    use crate::visa_documents::VisaDocumentStore;

    fn test_config() -> BrokerConfig {
        config::Config::builder()
            .add_source(config::File::from_str(
                r#"
                upstream_idps = []

                [server]
                host = "127.0.0.1"
                port = 8080
                external_url = "http://127.0.0.1:8080"
                environment = "test"

                [signing]
                private_key_pem = "/unused"
                passport_lifetime_seconds = 900
                token_lifetime_seconds = 900

                [session]
                cookie_secret_env = "BROKER_OPENAPI_TEST_COOKIE"
                session_lifetime_seconds = 600
                "#,
                config::FileFormat::Toml,
            ))
            .build()
            .expect("config")
            .try_deserialize()
            .expect("broker config")
    }

    fn test_state() -> Arc<AppState> {
        Arc::new(AppState {
            config: test_config(),
            keys: SigningKeys::from_pem(crate::test_support::test_signing_key_pem())
                .expect("signing keys"),
            sessions: SessionManager::new("openapi-test-secret", 600, false),
            upstream: UpstreamRegistry::empty(),
            visa_sources: Vec::new(),
            ads: None,
            profiles: ProfileStore::default(),
            visa_documents: VisaDocumentStore::default(),
            http_client: build_http_client(None).expect("http client"),
            login_limiter: ga4gh_http::SlidingWindowLimiter::new(0, Duration::from_secs(60)),
            passport_ledger: PassportLedger::new(None),
            visa_verifier: None,
            auth_codes: AuthCodeStore::default(),
        })
    }

    #[tokio::test]
    async fn openapi_document_matches_the_router() {
        let app = build_router(test_state());
        let paths = registered_paths();
        let doc = ga4gh_http::check_openapi(&app, Some(&paths))
            .await
            .expect("openapi");
        assert_eq!(doc["info"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(doc["paths"].as_object().expect("paths").len(), paths.len());
        assert!(doc["paths"].get("/service-info").is_some());
    }
}
