// SPDX-License-Identifier: Apache-2.0

//! Application state and HTTP router construction.

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use axum::Router;
use tokio::sync::RwLock;
use tower_http::trace::TraceLayer;

use crate::config::AgreementRegistryConfig;
use crate::demo_profiles::register_demo_profiles;
use crate::handlers;
use crate::http_error::AgreementRegistryHttpError;
use crate::registry::InMemoryRegistry;

/// Shared application state.
pub struct AppState {
    pub config: AgreementRegistryConfig,
    pub registry: Arc<RwLock<InMemoryRegistry>>,
    /// Opens `POST /profiles`. Without it nobody can register a profile.
    pub registration_key: Option<String>,
}

/// Environment variable with the key for `POST /profiles`.
pub const REGISTRATION_KEY_ENV: &str = "AGREEMENT_REGISTRATION_KEY";

impl AppState {
    pub fn initialize(
        config: AgreementRegistryConfig,
    ) -> Result<Arc<Self>, AgreementRegistryHttpError> {
        let registration_key = std::env::var(REGISTRATION_KEY_ENV)
            .ok()
            .filter(|key| !key.trim().is_empty());
        ga4gh_http::reject_published_secrets(
            &config.server.environment,
            [(REGISTRATION_KEY_ENV, registration_key.clone())],
        )
        .map_err(AgreementRegistryHttpError::Config)?;
        let mut registry = InMemoryRegistry::new()
            .with_seed_templates()
            .map_err(AgreementRegistryHttpError::Registry)?;
        register_demo_profiles(&mut registry);
        Ok(Arc::new(Self {
            config,
            registry: Arc::new(RwLock::new(registry)),
            registration_key,
        }))
    }
}

fn http_routes() -> ga4gh_http::Routed<Arc<AppState>> {
    ga4gh_http::Routed::new()
        .route("/service-info", get(handlers::service_info))
        .route("/health", get(ga4gh_http::health))
        .route("/templates", get(handlers::list_templates))
        .route("/templates/:id", get(handlers::get_template))
        .route(
            "/profiles",
            get(handlers::list_profiles).post(handlers::register_profile),
        )
        .route("/profiles/:id", get(handlers::get_profile))
        .route("/compatibility-check", post(handlers::compatibility_check))
        .route("/decisions", get(handlers::list_decisions))
        .with_openapi(crate::openapi::document())
}

/// Path templates this service registers, in Axum syntax.
pub fn registered_paths() -> Vec<String> {
    http_routes().paths().to_vec()
}

pub fn build_router(state: Arc<AppState>) -> Router {
    http_routes()
        .into_router()
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .layer(axum::middleware::from_fn(ga4gh_http::security_headers))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
