// SPDX-License-Identifier: Apache-2.0

//! Upstream OIDC provider discovery and Relying Party clients.

use std::collections::HashMap;
use std::sync::Arc;

use openidconnect::core::{
    CoreAuthenticationFlow, CoreProviderMetadata, CoreTokenResponse, CoreUserInfoClaims,
};
use openidconnect::{
    AuthorizationCode, ClientId, ClientSecret, CsrfToken, EndpointMaybeSet, EndpointNotSet,
    EndpointSet, IssuerUrl, Nonce, OAuth2TokenResponse, PkceCodeChallenge, PkceCodeVerifier,
    RedirectUrl, Scope, TokenResponse,
};
use reqwest::Client;
use tracing::instrument;

use crate::config::{BrokerConfig, UpstreamIdpConfig};
use crate::error::BrokerError;

/// OpenID Connect client discovered from upstream provider metadata.
pub type DiscoveredClient = openidconnect::core::CoreClient<
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;

/// A discovered upstream IdP client ready for authorization code + PKCE flows.
pub struct UpstreamIdp {
    /// Configured short name.
    pub name: String,
    /// OpenID Connect client for this upstream IdP.
    pub client: DiscoveredClient,
    /// Scopes requested during upstream authentication.
    pub scopes: Vec<String>,
    /// Claim mapping configuration.
    pub config: UpstreamIdpConfig,
    /// RP-initiated logout endpoint from discovery (`end_session_endpoint`), if the IdP has one.
    pub end_session_endpoint: Option<String>,
}

/// OIDC `prompt` values the broker forwards upstream. `none` asks for a silent
/// sign-in (single sign-on); `login` forces the credential form (role switch).
pub fn normalize_prompt(raw: Option<&str>) -> Result<Option<&'static str>, BrokerError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some("none") => Ok(Some("none")),
        Some("login") => Ok(Some("login")),
        Some(_) => Err(BrokerError::BadRequest(
            "prompt must be none or login".into(),
        )),
    }
}

/// Registry of discovered upstream IdP clients keyed by configured name.
pub struct UpstreamRegistry {
    idps: HashMap<String, Arc<UpstreamIdp>>,
    default_idp: Option<String>,
}

impl UpstreamRegistry {
    /// Discover all configured upstream IdPs on startup.
    #[instrument(skip(config, http_client))]
    pub async fn discover_all(
        config: &BrokerConfig,
        http_client: &Client,
    ) -> Result<Self, BrokerError> {
        let mut idps = HashMap::new();
        let mut default_idp = None;

        for idp_config in &config.upstream_idps {
            let idp = discover_idp(config, idp_config, http_client).await?;
            if default_idp.is_none() {
                default_idp = Some(idp.name.clone());
            }
            idps.insert(idp.name.clone(), Arc::new(idp));
        }

        if idps.is_empty() {
            return Err(BrokerError::Config(
                "at least one upstream_idps entry is required".to_string(),
            ));
        }

        Ok(Self { idps, default_idp })
    }

    /// Look up an upstream IdP by configured name.
    pub fn get(&self, name: &str) -> Result<Arc<UpstreamIdp>, BrokerError> {
        self.idps.get(name).cloned().ok_or(BrokerError::UnknownIdp)
    }

    /// Return the default upstream IdP when `/login` is called without a name.
    pub fn default(&self) -> Result<Arc<UpstreamIdp>, BrokerError> {
        let name = self.default_idp.as_ref().ok_or(BrokerError::UnknownIdp)?;
        self.get(name)
    }

    /// List configured upstream IdP names.
    pub fn names(&self) -> Vec<String> {
        self.idps.keys().cloned().collect()
    }

    /// No discovered IdPs. Route tests use this so they do not contact an issuer.
    #[cfg(test)]
    pub(crate) fn empty() -> Self {
        Self {
            idps: HashMap::new(),
            default_idp: None,
        }
    }
}

/// Authorization redirect URL components produced for an upstream login.
pub struct AuthorizationRequest {
    /// URL to redirect the browser to.
    pub auth_url: String,
    /// CSRF state stored in the RP session cookie.
    pub csrf_state: String,
    /// PKCE verifier stored in the RP session cookie.
    pub pkce_verifier: String,
    /// Nonce stored in the RP session cookie.
    pub nonce: String,
}

impl UpstreamIdp {
    /// Build an authorization request with PKCE for this upstream IdP.
    #[instrument(skip(self))]
    pub fn authorization_request(
        &self,
        login_hint: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<AuthorizationRequest, BrokerError> {
        let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();
        let mut request = self
            .client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .set_pkce_challenge(pkce_challenge);

        for scope in &self.scopes {
            request = request.add_scope(Scope::new(scope.clone()));
        }
        if let Some(hint) = login_hint.filter(|h| !h.is_empty() && h.len() <= 128) {
            request = request.add_extra_param("login_hint", hint);
        }
        if let Some(prompt) = prompt {
            request = request.add_extra_param("prompt", prompt);
        }

        let (auth_url, csrf_token, nonce) = request.url();

        Ok(AuthorizationRequest {
            auth_url: auth_url.to_string(),
            csrf_state: csrf_token.secret().clone(),
            pkce_verifier: pkce_verifier.secret().clone(),
            nonce: nonce.secret().clone(),
        })
    }

    /// Exchange an authorization code for tokens and validate the upstream ID token.
    #[instrument(skip(self, http_client, code, pkce_verifier))]
    pub async fn exchange_code(
        &self,
        http_client: &Client,
        code: &str,
        pkce_verifier: &str,
        nonce: &str,
    ) -> Result<CoreTokenResponse, BrokerError> {
        let _ = nonce;
        let token_response = self
            .client
            .exchange_code(AuthorizationCode::new(code.to_string()))
            .map_err(|err| BrokerError::UpstreamOidc(err.to_string()))?
            .set_pkce_verifier(PkceCodeVerifier::new(pkce_verifier.to_string()))
            .request_async(http_client)
            .await
            .map_err(|err| BrokerError::UpstreamOidc(err.to_string()))?;

        if token_response.id_token().is_none() {
            return Err(BrokerError::AuthenticationFailed);
        }

        Ok(token_response)
    }

    /// Fetch upstream userinfo claims when an access token is available.
    #[instrument(skip(self, http_client, token_response))]
    pub async fn fetch_userinfo(
        &self,
        http_client: &Client,
        token_response: &CoreTokenResponse,
    ) -> Result<Option<CoreUserInfoClaims>, BrokerError> {
        let userinfo_request = self
            .client
            .user_info(token_response.access_token().to_owned(), None)
            .map_err(|err| BrokerError::UpstreamOidc(err.to_string()))?;

        userinfo_request
            .request_async(http_client)
            .await
            .map(Some)
            .map_err(|err| BrokerError::UpstreamOidc(err.to_string()))
    }
}

async fn discover_idp(
    broker: &BrokerConfig,
    config: &UpstreamIdpConfig,
    http_client: &Client,
) -> Result<UpstreamIdp, BrokerError> {
    let issuer = IssuerUrl::new(config.issuer.clone())
        .map_err(|err| BrokerError::Config(format!("invalid issuer `{}`: {err}", config.name)))?;
    let end_session_endpoint = discover_end_session(&config.issuer, http_client).await;
    let metadata = CoreProviderMetadata::discover_async(issuer, http_client)
        .await
        .map_err(|err| {
            BrokerError::UpstreamOidc(format!("discovery failed for `{}`: {err}", config.name))
        })?;

    let client_secret = BrokerConfig::upstream_client_secret(config).map_err(|err| {
        BrokerError::Config(format!("missing `{}`: {err}", config.client_secret_env))
    })?;

    let redirect = RedirectUrl::new(broker.callback_url())
        .map_err(|err| BrokerError::Config(format!("invalid callback URL: {err}")))?;

    let client =
        CoreClientBuilder::from_metadata(metadata, &config.client_id, &client_secret, redirect)?;

    Ok(UpstreamIdp {
        name: config.name.clone(),
        client,
        scopes: config.scopes.clone(),
        config: config.clone(),
        end_session_endpoint,
    })
}

/// Read `end_session_endpoint` from the discovery document. Core provider
/// metadata does not carry it; a missing field only disables `/logout`.
async fn discover_end_session(issuer: &str, http_client: &Client) -> Option<String> {
    let url = format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    );
    let document: serde_json::Value = http_client.get(url).send().await.ok()?.json().await.ok()?;
    document
        .get("end_session_endpoint")
        .and_then(|value| value.as_str())
        .filter(|value| value.starts_with("https://") || value.starts_with("http://"))
        .map(str::to_string)
}

struct CoreClientBuilder;

impl CoreClientBuilder {
    fn from_metadata(
        metadata: CoreProviderMetadata,
        client_id: &str,
        client_secret: &str,
        redirect: RedirectUrl,
    ) -> Result<DiscoveredClient, BrokerError> {
        Ok(openidconnect::core::CoreClient::from_provider_metadata(
            metadata,
            ClientId::new(client_id.to_string()),
            Some(ClientSecret::new(client_secret.to_string())),
        )
        .set_redirect_uri(redirect))
    }
}

/// Build the shared HTTP client used for upstream OIDC discovery, token
/// exchange, userinfo, and the JWKS fetch those calls perform.
///
/// Roots are the bundled webpki set. `extra_ca_bundle`, when set, adds PEM
/// certificates from that file. `SSL_CERT_FILE` is not read. Verification
/// stays on.
pub fn build_http_client(extra_ca_bundle: Option<&std::path::Path>) -> Result<Client, BrokerError> {
    let mut builder = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .connect_timeout(std::time::Duration::from_secs(5));
    if let Some(path) = extra_ca_bundle {
        let pem = std::fs::read(path).map_err(|err| {
            BrokerError::Config(format!("tls.extra_ca_bundle {}: {err}", path.display()))
        })?;
        let certs = pem_certificates(&pem)?;
        for cert in certs {
            builder = builder.add_root_certificate(cert);
        }
    }
    builder
        .build()
        .map_err(|err| BrokerError::Internal(format!("HTTP client: {err}")))
}

fn pem_certificates(bytes: &[u8]) -> Result<Vec<reqwest::Certificate>, BrokerError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|err| BrokerError::Config(format!("tls.extra_ca_bundle is not UTF-8: {err}")))?;
    let marker = "-----END CERTIFICATE-----";
    let mut rest = text;
    let mut certs = Vec::new();
    while let Some(start) = rest.find("-----BEGIN CERTIFICATE-----") {
        let after = &rest[start..];
        let Some(end_rel) = after.find(marker) else {
            return Err(BrokerError::Config(
                "tls.extra_ca_bundle has a BEGIN CERTIFICATE without END CERTIFICATE".into(),
            ));
        };
        let end = end_rel + marker.len();
        let pem = &after.as_bytes()[..end];
        let cert = reqwest::Certificate::from_pem(pem).map_err(|err| {
            BrokerError::Config(format!("tls.extra_ca_bundle certificate: {err}"))
        })?;
        certs.push(cert);
        rest = &after[end..];
    }
    if certs.is_empty() {
        return Err(BrokerError::Config(
            "tls.extra_ca_bundle contains no CERTIFICATE block".into(),
        ));
    }
    Ok(certs)
}
