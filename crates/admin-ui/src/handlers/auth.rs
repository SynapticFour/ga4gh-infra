use askama::Template;
use askama_axum::IntoResponse;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Redirect, Response};
use axum::Form;
use serde::Deserialize;

use crate::handlers::SharedState;
use crate::session::{clear_session_cookie, set_session_cookie, RequireAuth, UserSession};

#[derive(Template)]
#[template(path = "auth/login.html")]
struct LoginTemplate {
    broker_login_url: String,
    signed_out: bool,
}

#[derive(Debug, Deserialize)]
pub struct LoginQuery {
    /// `0` skips the silent sign-in (set after `login_required` and after sign-out).
    pub sso: Option<String>,
    /// `out` after sign-out: show the "signed out" line.
    pub state: Option<String>,
}

#[derive(Template)]
#[template(path = "auth/callback.html")]
struct CallbackTemplate {
    public_base_url: String,
}

#[derive(Debug, Deserialize)]
pub struct ReturnUrlQuery {
    pub return_url: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SessionForm {
    pub access_token: String,
}

fn broker_login_url(state: &SharedState, prompt: Option<&str>) -> String {
    let return_url = format!(
        "{}/auth/callback",
        state.config.public_base_url.trim_end_matches('/')
    );
    let mut url = format!(
        "{}/login?return_url={}",
        state.config.broker_public_url().trim_end_matches('/'),
        urlencoding::encode(&return_url)
    );
    if let Some(prompt) = prompt {
        url.push_str("&prompt=");
        url.push_str(prompt);
    }
    url
}

/// Sign-in page. With `silent_sso`, first ask the broker for a silent sign-in:
/// someone already signed in at the IdP comes straight back signed in; otherwise
/// the callback returns `login_required` and lands here with `sso=0`.
pub async fn login_page(
    State(state): State<SharedState>,
    Query(query): Query<LoginQuery>,
) -> Response {
    let skip_silent = query.sso.as_deref() == Some("0");
    if state.config.silent_sso && !skip_silent {
        return Redirect::to(&broker_login_url(&state, Some("none"))).into_response();
    }
    LoginTemplate {
        broker_login_url: broker_login_url(&state, None),
        signed_out: query.state.as_deref() == Some("out"),
    }
    .into_response()
}

pub async fn callback_page(State(state): State<SharedState>) -> impl IntoResponse {
    CallbackTemplate {
        public_base_url: state.config.public_base_url.clone(),
    }
    .into_response()
}

pub async fn establish_session(
    State(state): State<SharedState>,
    Form(form): Form<SessionForm>,
) -> Result<Response, StatusCode> {
    let session =
        UserSession::from_access_token(&form.access_token, &state.config, &state.jwks).await?;
    let token = session
        .encode(&state.config.session_secret)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut headers = HeaderMap::new();
    set_session_cookie(
        &mut headers,
        &token,
        state.config.session_ttl().as_secs(),
        state.config.secure_cookies(),
    );
    headers.insert("HX-Redirect", "/".parse().unwrap());
    Ok((headers, StatusCode::NO_CONTENT).into_response())
}

/// Drop the admin session. With `silent_sso`, also end the IdP session at the
/// broker, or the next visit would sign in silently again.
pub async fn logout(_auth: RequireAuth, State(state): State<SharedState>) -> Response {
    let mut headers = HeaderMap::new();
    clear_session_cookie(&mut headers, state.config.secure_cookies());
    if !state.config.silent_sso {
        return (headers, Redirect::to("/login")).into_response();
    }
    let landing = format!(
        "{}/login?sso=0&state=out",
        state.config.public_base_url.trim_end_matches('/')
    );
    let location = format!(
        "{}/logout?return_url={}",
        state.config.broker_public_url().trim_end_matches('/'),
        urlencoding::encode(&landing)
    );
    (headers, Redirect::to(&location)).into_response()
}
