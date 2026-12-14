// SPDX-License-Identifier: Apache-2.0

//! RP-initiated logout: end the upstream single sign-on session.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;
use tracing::instrument;
use url::Url;

use crate::app::AppState;
use crate::error::BrokerError;
use crate::handlers::login::validate_return_url;

/// Query for `GET /logout`.
#[derive(Debug, Deserialize)]
pub struct LogoutQuery {
    /// Where the browser lands after the upstream session ended. Same origin
    /// rules as `/login`.
    pub return_url: String,
    /// Upstream ID token from the sign-in (the broker hands it to query-mode
    /// clients). With it Keycloak logs out without a confirmation page.
    pub id_token_hint: Option<String>,
    /// Upstream IdP name; the default IdP when absent.
    pub idp: Option<String>,
}

/// End the upstream session and return to `return_url`.
///
/// Passports already issued stay valid until they expire; apps drop their own
/// session cookie before they call this. When the IdP has no
/// `end_session_endpoint`, the browser goes straight to `return_url`.
#[instrument(skip(state, query), fields(hint = query.id_token_hint.is_some()))]
pub async fn logout(
    State(state): State<Arc<AppState>>,
    Query(query): Query<LogoutQuery>,
) -> Result<Response, BrokerError> {
    let return_url = validate_return_url(
        &query.return_url,
        &state.config.server.allowed_return_url_origins,
        state.config.is_development(),
    )?;
    let idp = match query.idp.as_deref() {
        Some(name) => state.upstream.get(name)?,
        None => state.upstream.default()?,
    };
    let Some(endpoint) = idp.end_session_endpoint.as_deref() else {
        return Ok(Redirect::temporary(&return_url).into_response());
    };
    let mut location = Url::parse(endpoint)
        .map_err(|err| BrokerError::Internal(format!("end_session_endpoint: {err}")))?;
    {
        let mut pairs = location.query_pairs_mut();
        pairs.append_pair("client_id", &idp.config.client_id);
        pairs.append_pair("post_logout_redirect_uri", &return_url);
        if let Some(hint) = query
            .id_token_hint
            .as_deref()
            .filter(|hint| hint.len() <= 8192 && hint.split('.').count() == 3)
        {
            pairs.append_pair("id_token_hint", hint);
        }
    }
    tracing::info!(
        audit = true,
        event = "logout.upstream",
        idp = %idp.name,
        id_token_hint = query.id_token_hint.is_some(),
        "upstream logout requested"
    );
    Ok(Redirect::temporary(location.as_str()).into_response())
}
