// SPDX-License-Identifier: Apache-2.0

//! Application state and HTTP router construction.

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::get;
use axum::Router;
use tower_http::trace::TraceLayer;

use crate::config::RegistryConfig;
use crate::error::RegistryError;
use crate::handlers;
use crate::store::ServiceStore;

/// Shared application state for all HTTP handlers.
pub struct AppState {
    /// Loaded registry configuration.
    pub config: RegistryConfig,
    /// PostgreSQL-backed service store.
    pub store: ServiceStore,
    /// Shared secret for internal service registration, when configured.
    pub registration_key: Option<String>,
}

impl AppState {
    /// Build application state from configuration.
    pub async fn initialize(config: RegistryConfig) -> Result<Arc<Self>, RegistryError> {
        config
            .reject_published_secrets()
            .map_err(RegistryError::Config)?;
        let database_url = config.database_url()?;
        let store = ServiceStore::connect(&config.database, &database_url).await?;
        let registration_key = config.registration_api_key().ok();

        if !config.server.read_only && registration_key.is_none() {
            return Err(RegistryError::Config(
                "registration API key is required when registry is not read-only".to_string(),
            ));
        }

        Ok(Arc::new(Self {
            config,
            store,
            registration_key,
        }))
    }
}

fn http_routes() -> ga4gh_http::Routed<Arc<AppState>> {
    ga4gh_http::Routed::new()
        .route(
            "/services",
            get(handlers::list_services).post(handlers::register_service),
        )
        .route("/services/types", get(handlers::list_service_types))
        .route(
            "/services/:serviceId",
            get(handlers::get_service).delete(handlers::delete_service),
        )
        .route("/service-info", get(handlers::service_info))
        .route("/health", get(ga4gh_http::health))
        .with_openapi(crate::openapi::document())
}

/// Path templates this service registers, in Axum syntax.
pub fn registered_paths() -> Vec<String> {
    http_routes().paths().to_vec()
}

/// Build the service registry HTTP router.
pub fn build_router(state: Arc<AppState>) -> Router {
    http_routes()
        .into_router()
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .layer(axum::middleware::from_fn(ga4gh_http::security_headers))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
