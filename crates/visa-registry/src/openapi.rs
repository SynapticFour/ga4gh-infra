// SPDX-License-Identifier: Apache-2.0

//! OpenAPI document for the routes this registry registers.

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
    use std::collections::HashMap;
    use std::sync::Arc;

    use crate::app::{build_router, registered_paths, AppState};
    use crate::config::{
        AuthConfig, DatabaseConfig, DatabaseDriver, RegistryConfig, ServerConfig, SigningConfig,
    };
    use crate::keys::SigningKeys;
    use crate::store::VisaStore;
    use tokio::sync::RwLock;

    async fn test_state() -> Arc<AppState> {
        let store = VisaStore::connect(
            &DatabaseConfig {
                driver: DatabaseDriver::Sqlite,
                url: Some("sqlite::memory:".to_string()),
                url_env: "VISA_OPENAPI_TEST_DATABASE_URL".to_string(),
                auto_migrate: true,
            },
            "sqlite::memory:",
        )
        .await
        .expect("sqlite");
        Arc::new(AppState {
            config: RegistryConfig {
                server: ServerConfig {
                    host: "127.0.0.1".to_string(),
                    port: 8081,
                    external_url: "https://visas.example.org".to_string(),
                    environment: "test".to_string(),
                },
                signing: SigningConfig {
                    private_key_pem: "/unused".to_string(),
                    previous_key_pems: vec![],
                    visa_lifetime_seconds: 3600,
                },
                database: DatabaseConfig {
                    driver: DatabaseDriver::Sqlite,
                    url: Some("sqlite::memory:".to_string()),
                    url_env: "VISA_OPENAPI_TEST_DATABASE_URL".to_string(),
                    auto_migrate: true,
                },
                auth: AuthConfig {
                    bootstrap_api_key_env: "VISA_OPENAPI_TEST_API_KEY".to_string(),
                    api_key_pepper_env: "VISA_OPENAPI_TEST_PEPPER".to_string(),
                },
            },
            keys: SigningKeys::from_pem(crate::test_support::test_signing_key_pem())
                .expect("signing keys"),
            store,
            visa_jwts: RwLock::new(HashMap::new()),
        })
    }

    #[tokio::test]
    async fn openapi_document_matches_the_router() {
        let app = build_router(test_state().await);
        let paths = registered_paths();
        let doc = ga4gh_http::check_openapi(&app, Some(&paths))
            .await
            .expect("openapi");
        assert_eq!(doc["info"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(doc["paths"].as_object().expect("paths").len(), paths.len());
        assert!(doc["paths"].get("/service-info").is_some());
    }
}
