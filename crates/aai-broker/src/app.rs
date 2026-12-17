// SPDX-License-Identifier: Apache-2.0

//! Application state and HTTP router construction.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::routing::{get, post};
use axum::Router;
use tower_http::trace::TraceLayer;

use crate::ads::AdsClient;
use crate::auth_codes::AuthCodeStore;
use crate::config::BrokerConfig;
use crate::handlers;
use crate::keys::SigningKeys;
use crate::passport_ledger::PassportLedger;
use crate::profile::ProfileStore;
use crate::session::SessionManager;
use crate::upstream::{build_http_client, UpstreamRegistry};
use crate::visa_documents::VisaDocumentStore;
use crate::visas::VisaSourceClient;
use ga4gh_http::SlidingWindowLimiter;
use reqwest::Client;

/// Shared application state for all HTTP handlers.
pub struct AppState {
    /// Loaded broker configuration.
    pub config: BrokerConfig,
    /// Passport signing keys and JWKS material.
    pub keys: SigningKeys,
    /// RP login session cookie manager.
    pub sessions: SessionManager,
    /// Discovered upstream IdP clients.
    pub upstream: UpstreamRegistry,
    /// Visa source HTTP clients.
    pub visa_sources: Vec<VisaSourceClient>,
    /// Optional ADS client for researcher sync and signed visas.
    pub ads: Option<AdsClient>,
    /// Cached researcher profiles for `/userinfo`.
    pub profiles: ProfileStore,
    /// Visa documents for access tokens that omit embedded visas (ADR-005).
    pub visa_documents: VisaDocumentStore,
    /// Shared HTTP client for upstream OIDC requests.
    pub http_client: Client,
    /// Sliding-window limiter for `/login` and `/callback`.
    pub login_limiter: SlidingWindowLimiter,
    /// Issued and revoked Passport JTIs.
    pub passport_ledger: PassportLedger,
    /// Visa-issuer keys. Present only when a token-claims switch is on.
    pub visa_verifier: Option<crate::visa_verify::VisaVerifier>,
    /// One-time codes for `response_mode=query` BFF clients.
    pub auth_codes: AuthCodeStore,
}

impl AppState {
    /// Build application state from configuration, discovering upstream IdPs on startup.
    pub async fn initialize(config: BrokerConfig) -> Result<Arc<Self>, crate::error::BrokerError> {
        let cookie_secret = config.cookie_secret().map_err(|err| {
            crate::error::BrokerError::Config(format!("missing cookie secret: {err}"))
        })?;
        config
            .reject_insecure_bootstrap_secrets()
            .map_err(crate::error::BrokerError::Config)?;
        config
            .validate_upstream_idps()
            .map_err(crate::error::BrokerError::Config)?;
        config
            .validate_token_claims()
            .map_err(crate::error::BrokerError::Config)?;
        let keys = SigningKeys::from_pem_file(&config.signing.private_key_pem)?;
        let mut keys = keys;
        keys.merge_previous_pems(&config.signing.previous_key_pems)?;
        ga4gh_http::reject_published_signing_keys(keys.jwks())
            .map_err(crate::error::BrokerError::Config)?;
        if let Some(path) = config.tls.extra_ca_bundle.as_deref() {
            tracing::info!(path, "adding extra CA bundle to bundled webpki roots");
        }
        let http_client = build_http_client(
            config
                .tls
                .extra_ca_bundle
                .as_deref()
                .map(std::path::Path::new),
        )?;
        let upstream = UpstreamRegistry::discover_all(&config, &http_client).await?;
        let visa_sources = {
            let mut sources = Vec::new();
            for source in &config.visa_sources {
                match VisaSourceClient::new(source) {
                    Ok(client) => sources.push(client),
                    Err(err) if source.required => return Err(err),
                    Err(err) => tracing::warn!(
                        source = %source.name,
                        error = %err,
                        "skipping optional visa source"
                    ),
                }
            }
            sources
        };
        let ads = config.ads.as_ref().map(AdsClient::new).transpose()?;
        let login_limiter = SlidingWindowLimiter::new(
            config.server.login_rate_limit_per_minute,
            Duration::from_secs(60),
        );
        let passport_ledger = PassportLedger::new(
            config
                .server
                .passport_ledger_path
                .as_ref()
                .map(std::path::PathBuf::from),
        );
        let visa_verifier = if config.token_claims.needs_verifier() {
            Some(
                crate::visa_verify::VisaVerifier::load(
                    config.token_claims.jwks_file.as_deref(),
                    config.token_claims.jwks_url.as_deref(),
                    &http_client,
                )
                .await?,
            )
        } else {
            None
        };

        Ok(Arc::new(Self {
            sessions: SessionManager::new(
                &cookie_secret,
                config.session.session_lifetime_seconds,
                config.secure_cookies(),
            ),
            config,
            keys,
            upstream,
            visa_sources,
            ads,
            profiles: ProfileStore::default(),
            visa_documents: VisaDocumentStore::default(),
            http_client,
            login_limiter,
            passport_ledger,
            visa_verifier,
            auth_codes: AuthCodeStore::default(),
        }))
    }
}

fn http_routes() -> ga4gh_http::Routed<Arc<AppState>> {
    ga4gh_http::Routed::new()
        .route("/login", get(handlers::login_default))
        .route("/login/:idp_name", get(handlers::login_named))
        .route("/callback", get(handlers::callback))
        .route("/logout", get(handlers::logout))
        .route("/oauth/token", post(handlers::oauth_token))
        .route(
            "/.well-known/openid-configuration",
            get(handlers::openid_configuration),
        )
        .route("/jwks.json", get(handlers::jwks))
        .route("/revoked-passports", get(handlers::list_revoked_passports))
        .route("/revoke-passports", post(handlers::revoke_passports))
        .route("/userinfo", get(handlers::userinfo))
        .route("/service-info", get(handlers::service_info))
        .route("/health", get(ga4gh_http::health))
        .with_openapi(crate::openapi::document())
}

/// Path templates this service registers, in Axum syntax.
pub fn registered_paths() -> Vec<String> {
    http_routes().paths().to_vec()
}

/// Build the broker HTTP router.
pub fn build_router(state: Arc<AppState>) -> Router {
    http_routes()
        .into_router()
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .layer(middleware::from_fn(ga4gh_http::security_headers))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
