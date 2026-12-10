// SPDX-License-Identifier: Apache-2.0

//! OpenAPI document for the routes this resource registers.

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
    use crate::config::SampleResourceConfig;

    fn test_config() -> SampleResourceConfig {
        config::Config::builder()
            .add_source(config::File::from_str(
                r#"
                [server]
                host = "127.0.0.1"
                port = 8084
                external_url = "http://localhost:8084"
                environment = "development"

                [clearinghouse]
                jwks_cache_ttl_seconds = 300

                [[clearinghouse.trusted_issuers]]
                issuer = "http://localhost:8080"
                jwks_uri = "http://127.0.0.1:9/jwks.json"

                [duo_service]
                url = "http://127.0.0.1:9"

                [[datasets]]
                id = "dataset-registered-access-demo"
                name = "Demo"
                duo = ["GRU"]
                default_intended_use = ["HMB"]
                "#,
                config::FileFormat::Toml,
            ))
            .build()
            .expect("config")
            .try_deserialize()
            .expect("sample resource config")
    }

    #[tokio::test]
    async fn openapi_document_matches_the_router() {
        let state = AppState::initialize(test_config())
            .await
            .expect("sample resource state");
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
