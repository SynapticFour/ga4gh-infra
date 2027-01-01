// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use ga4gh_types::PolicyProfile;

use crate::app::AppState;
use crate::http_error::AgreementRegistryHttpError;

pub async fn list_profiles(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<PolicyProfile>>, AgreementRegistryHttpError> {
    let registry = state.registry.read().await;
    let profiles = registry.list_profiles().into_iter().cloned().collect();
    Ok(Json(profiles))
}

pub async fn get_profile(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<PolicyProfile>, AgreementRegistryHttpError> {
    let registry = state.registry.read().await;
    let profile = registry.get_profile(&id)?.clone();
    Ok(Json(profile))
}

pub async fn register_profile(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(profile): Json<PolicyProfile>,
) -> Result<Json<PolicyProfile>, AgreementRegistryHttpError> {
    let Some(expected) = state.registration_key.as_deref() else {
        return Err(AgreementRegistryHttpError::Closed);
    };
    let presented = headers
        .get("x-api-key")
        .map_or(&[] as &[u8], |value| value.as_bytes());
    if !same(presented, expected.as_bytes()) {
        return Err(AgreementRegistryHttpError::Unauthorized);
    }
    if profile.id.trim().is_empty() {
        return Err(AgreementRegistryHttpError::BadRequest(
            "profile id is required".to_string(),
        ));
    }
    let mut registry = state.registry.write().await;
    registry.register_profile(profile.clone());
    Ok(Json(profile))
}

/// Compare without telling by the time it takes how much was right.
fn same(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AgreementRegistryConfig, ServerConfig};

    fn profile() -> Json<PolicyProfile> {
        let state = state(None);
        let registry = state.registry.try_read().expect("free");
        let mut one = (*registry.list_profiles().first().expect("a demo profile")).clone();
        one.id = "new".to_string();
        Json(one)
    }

    fn state(key: Option<&str>) -> Arc<AppState> {
        let made = AppState::initialize(AgreementRegistryConfig {
            server: ServerConfig {
                host: "127.0.0.1".to_string(),
                port: 0,
                external_url: "https://agreements.example.org".to_string(),
                environment: "test".to_string(),
            },
        })
        .expect("state");
        Arc::new(AppState {
            config: made.config.clone(),
            registry: made.registry.clone(),
            registration_key: key.map(str::to_string),
        })
    }

    #[tokio::test]
    async fn only_the_key_registers_a_profile() {
        let with = |key: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert("x-api-key", key.parse().expect("header"));
            headers
        };
        for (configured, headers, wanted) in [
            (None, HeaderMap::new(), false),
            (None, with(""), false),
            (Some("right"), HeaderMap::new(), false),
            (Some("right"), with("wrong"), false),
            (Some("right"), with("right"), true),
        ] {
            let state = state(configured);
            let done = register_profile(State(state.clone()), headers, profile()).await;
            assert_eq!(done.is_ok(), wanted, "{configured:?}");
            let stored = state.registry.read().await.get_profile("new").is_ok();
            assert_eq!(stored, wanted, "{configured:?}");
        }
    }
}
