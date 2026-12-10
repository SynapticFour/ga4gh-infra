// SPDX-License-Identifier: Apache-2.0

//! OpenAPI document for the routes this service registers.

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
    use crate::app::{build_router, registered_paths, AppState};
    use crate::config::{DuoServiceConfig, ServerConfig};

    #[tokio::test]
    async fn openapi_document_matches_the_router() {
        let state = AppState::initialize(DuoServiceConfig {
            server: ServerConfig {
                host: "127.0.0.1".to_string(),
                port: 8082,
                external_url: "https://duo.example.org".to_string(),
                environment: "test".to_string(),
            },
        })
        .expect("duo state");
        let app = build_router(state);
        let paths = registered_paths();
        let doc = ga4gh_http::check_openapi(&app, Some(&paths))
            .await
            .expect("openapi");
        assert_eq!(doc["info"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(doc["paths"].as_object().expect("paths").len(), paths.len());
        assert!(doc["paths"].get("/service-info").is_some());
    }
}
