// SPDX-License-Identifier: Apache-2.0

//! Serve `docs/ads/openapi.yaml` as `GET /openapi.json`.

use std::str::FromStr;
use std::sync::OnceLock;

use serde_json::{Map, Number, Value};
use yaml_rust2::{Yaml, YamlLoader};

/// OpenAPI document converted from `docs/ads/openapi.yaml`.
pub fn document() -> &'static Value {
    static DOC: OnceLock<Value> = OnceLock::new();
    DOC.get_or_init(|| {
        yaml_to_json(include_str!("../../../docs/ads/openapi.yaml")).expect("ads openapi yaml")
    })
}

fn yaml_to_json(yaml: &str) -> Result<Value, String> {
    let docs = YamlLoader::load_from_str(yaml).map_err(|err| err.to_string())?;
    let doc = docs
        .first()
        .ok_or_else(|| "ADS OpenAPI YAML is empty".to_string())?;
    node_to_json(doc)
}

fn node_to_json(node: &Yaml) -> Result<Value, String> {
    match node {
        Yaml::String(value) => Ok(Value::String(value.clone())),
        Yaml::Integer(value) => Ok(Value::Number(Number::from(*value))),
        Yaml::Real(value) => Number::from_str(value)
            .map(Value::Number)
            .or_else(|_| Ok(Value::String(value.clone()))),
        Yaml::Boolean(value) => Ok(Value::Bool(*value)),
        Yaml::Null => Ok(Value::Null),
        Yaml::Array(items) => Ok(Value::Array(
            items
                .iter()
                .map(node_to_json)
                .collect::<Result<Vec<_>, _>>()?,
        )),
        Yaml::Hash(map) => {
            let mut object = Map::new();
            for (key, value) in map {
                object.insert(yaml_key(key)?, node_to_json(value)?);
            }
            Ok(Value::Object(object))
        }
        Yaml::Alias(_) => Err("ADS OpenAPI YAML aliases are not supported".to_string()),
        Yaml::BadValue => Err("ADS OpenAPI YAML contains a bad value".to_string()),
    }
}

fn yaml_key(key: &Yaml) -> Result<String, String> {
    match key {
        Yaml::String(value) => Ok(value.clone()),
        Yaml::Integer(value) => Ok(value.to_string()),
        other => Err(format!("unsupported YAML key: {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{build_router, registered_paths, AppState};
    use crate::config::{
        AdsConfig, AuthConfig, DatabaseConfig, DatabaseDriver, OidcConfig, ServerConfig,
        TrustedBrokerConfig, VisaExportConfig, WebhookConfig,
    };

    fn test_config() -> AdsConfig {
        AdsConfig {
            server: ServerConfig {
                host: "127.0.0.1".to_string(),
                port: 8090,
                external_url: "https://ads.example.org".to_string(),
                environment: "test".to_string(),
            },
            database: DatabaseConfig {
                driver: DatabaseDriver::Sqlite,
                url: Some("sqlite::memory:".to_string()),
                url_env: "ADS_OPENAPI_TEST_DATABASE_URL".to_string(),
                auto_migrate: true,
            },
            oidc: OidcConfig {
                trusted_brokers: vec![TrustedBrokerConfig {
                    issuer: "https://broker.example.org".to_string(),
                    jwks_uri: "https://broker.example.org/jwks.json".to_string(),
                }],
                jwks_cache_ttl_seconds: 300,
            },
            auth: AuthConfig {
                bootstrap_api_key_env: "ADS_OPENAPI_TEST_API_KEY".to_string(),
                api_key_pepper_env: "ADS_OPENAPI_TEST_PEPPER".to_string(),
            },
            visas: VisaExportConfig::default(),
            visa_registry: None,
            webhooks: WebhookConfig::default(),
        }
    }

    #[test]
    fn yaml_conversion_keeps_openapi_3_strings() {
        let doc = document();
        assert_eq!(doc["openapi"], "3.0.3");
        assert_eq!(doc["info"]["title"], "GA4GH Access Decision Service (ADS)");
        assert!(doc["paths"]["/introspect"]["post"].is_object());
        assert!(doc["paths"]["/researchers/sync"]["post"].is_object());
        assert_eq!(
            doc["components"]["schemas"]["CreateDatasetRequest"]["properties"]
                ["auto_approve_threshold"]["minimum"],
            0
        );
    }

    #[tokio::test]
    async fn serves_the_ads_openapi_document() {
        let state = AppState::initialize(test_config())
            .await
            .expect("ads state");
        let app = build_router(state);
        let served = ga4gh_http::check_openapi(&app, Some(&registered_paths()))
            .await
            .expect("openapi");
        assert_eq!(&served, document());
        assert!(served["paths"]["/permission-mappings"].is_object());
        assert!(served["paths"].get("/service-info").is_none());
    }
}
