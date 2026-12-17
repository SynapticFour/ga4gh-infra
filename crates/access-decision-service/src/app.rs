// SPDX-License-Identifier: Apache-2.0

//! Application state and HTTP router construction.

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, post};
use axum::Router;
use ga4gh_clearinghouse::{JwksCache, TrustedBroker};
use tower_http::trace::TraceLayer;

use crate::config::AdsConfig;
use crate::error::AdsError;
use crate::handlers;
use crate::store::AdsStore;
use crate::visa_registry_client::VisaRegistryClient;

/// Shared application state for all HTTP handlers.
pub struct AppState {
    pub config: AdsConfig,
    pub store: AdsStore,
    pub jwks: Arc<JwksCache>,
    pub visa_registry: Option<VisaRegistryClient>,
}

impl AppState {
    pub async fn initialize(config: AdsConfig) -> Result<Arc<Self>, AdsError> {
        config
            .reject_published_secrets()
            .map_err(AdsError::Config)?;
        let database_url = config
            .database_url()
            .map_err(|err| AdsError::Config(format!("missing database URL: {err}")))?;
        let store = AdsStore::connect_with_pepper(
            &config.database,
            &database_url,
            config.webhooks.urls.clone(),
            config.api_key_pepper(),
        )
        .await?;
        let jwks = Arc::new(
            JwksCache::new(
                config
                    .oidc
                    .trusted_brokers
                    .clone()
                    .into_iter()
                    .map(TrustedBroker::from)
                    .collect(),
                config.jwks_cache_ttl(),
            )
            .map_err(|err| AdsError::Config(err.to_string()))?,
        );

        if let Ok(bootstrap_key) = config.bootstrap_api_key() {
            store
                .ensure_bootstrap_api_key(&bootstrap_key, "bootstrap-dac")
                .await?;
        }

        let visa_registry = match (&config.visa_registry, config.visa_registry_api_key()) {
            (Some(cfg), Ok(Some(api_key))) => Some(VisaRegistryClient::new(cfg, api_key)?),
            (Some(_), Ok(None)) => {
                return Err(AdsError::Config(
                    "visa_registry configured but API key env var is unset".to_string(),
                ));
            }
            (Some(_), Err(err)) => {
                return Err(AdsError::Config(format!(
                    "visa_registry API key env error: {err}"
                )));
            }
            (None, _) => None,
        };

        Ok(Arc::new(Self {
            config,
            store,
            jwks,
            visa_registry,
        }))
    }
}

fn http_routes() -> ga4gh_http::Routed<Arc<AppState>> {
    let api = ga4gh_http::Routed::new()
        .route("/researchers/sync", post(handlers::sync_researcher_handler))
        .route("/researchers/:id", get(handlers::get_researcher))
        .route(
            "/researchers/:id/signed-visas",
            get(handlers::get_researcher_signed_visas),
        )
        .route(
            "/researchers/:id/visas",
            get(handlers::get_researcher_visas),
        )
        .route(
            "/datasets",
            post(handlers::create_dataset).get(handlers::list_datasets),
        )
        .route(
            "/datasets/:id",
            get(handlers::get_dataset).put(handlers::update_dataset),
        )
        .route("/catalog/datasets", get(handlers::list_catalog_datasets))
        .route("/me/projects", get(handlers::list_my_projects))
        .route(
            "/me/access-requests",
            get(handlers::list_my_access_requests),
        )
        .route("/me/grants", get(handlers::list_my_grants))
        .route(
            "/projects",
            post(handlers::create_project).get(handlers::list_projects),
        )
        .route(
            "/projects/:id",
            get(handlers::get_project).put(handlers::update_project),
        )
        .route("/duo/evaluate", post(handlers::evaluate_duo))
        .route("/access-requests", post(handlers::create_access_request))
        .route("/access-requests/:id", get(handlers::get_access_request))
        .route("/dac/requests", get(handlers::list_dac_requests))
        .route("/dac/requests/:id/approve", post(handlers::dac_approve))
        .route("/dac/requests/:id/reject", post(handlers::dac_reject))
        .route("/dac/requests/:id/escalate", post(handlers::dac_escalate))
        .route("/grants", get(handlers::list_grants))
        .route(
            "/grants/:id",
            get(handlers::get_grant).delete(handlers::revoke_grant),
        )
        .route("/audit/events", get(handlers::list_audit_events))
        .route("/introspect", post(handlers::introspect))
        .route(
            "/permission-sources",
            get(handlers::list_permission_sources).post(handlers::create_permission_source),
        )
        .route(
            "/permission-mappings",
            get(handlers::list_permission_mappings).post(handlers::create_permission_mapping),
        )
        .route(
            "/permission-mappings/:id",
            delete(handlers::delete_permission_mapping),
        );

    ga4gh_http::Routed::new()
        .nest("/ads/v1", api)
        .route("/service-info", get(handlers::service_info))
        .route("/health", get(ga4gh_http::health))
        .with_openapi(crate::openapi::document())
}

/// Path templates this service registers, in Axum syntax.
pub fn registered_paths() -> Vec<String> {
    http_routes().paths().to_vec()
}

/// Build the ADS HTTP router under `/ads/v1`.
pub fn build_router(state: Arc<AppState>) -> Router {
    http_routes()
        .into_router()
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .layer(axum::middleware::from_fn(ga4gh_http::security_headers))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
