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
    use std::sync::Arc;

    use crate::app::{build_router, registered_paths, AppState};
    use crate::config::{AuthConfig, DatabaseConfig, DatabaseDriver, RegistryConfig, ServerConfig};

    fn test_state() -> Arc<AppState> {
        Arc::new(AppState {
            config: RegistryConfig {
                server: ServerConfig {
                    host: "127.0.0.1".to_string(),
                    port: 8083,
                    external_url: "https://registry.example.org".to_string(),
                    environment: "test".to_string(),
                    read_only: false,
                    stale_after_seconds: None,
                },
                database: DatabaseConfig {
                    driver: DatabaseDriver::Postgres,
                    url: None,
                    url_env: "SERVICE_REGISTRY_DATABASE_URL".to_string(),
                    auto_migrate: false,
                },
                auth: AuthConfig {
                    registration_api_key_env: "SERVICE_REGISTRY_REGISTRATION_KEY".to_string(),
                },
            },
            store: crate::store::ServiceStore::from_pool_postgres(
                sqlx::PgPool::connect_lazy("postgres://invalid/local").expect("lazy pool"),
            ),
            registration_key: Some("test-key".to_string()),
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
