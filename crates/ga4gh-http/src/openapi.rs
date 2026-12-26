// SPDX-License-Identifier: Apache-2.0

//! `GET /openapi.json` and a small Swagger UI page at `GET /docs`.

use std::collections::BTreeSet;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, MethodRouter};
use axum::{Json, Router};
use serde_json::Value;
use tower::ServiceExt;

const SWAGGER_HTML: &str = include_str!("swagger.html");

/// Router under construction, plus the path templates it registers.
///
/// Axum path params stay in `:name` form. OpenAPI `{name}` matches the same template.
#[must_use]
pub struct Routed<S> {
    router: Router<S>,
    paths: Vec<String>,
}

impl<S> Default for Routed<S>
where
    S: Clone + Send + Sync + 'static,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<S> Routed<S>
where
    S: Clone + Send + Sync + 'static,
{
    /// Empty router.
    pub fn new() -> Self {
        Self {
            router: Router::new(),
            paths: Vec::new(),
        }
    }

    /// Paths registered so far, in Axum syntax.
    pub fn paths(&self) -> &[String] {
        &self.paths
    }

    /// Finish building and return the Axum router. State is still unset.
    pub fn into_router(self) -> Router<S> {
        self.router
    }

    /// Register one path. Several HTTP methods may share that path.
    pub fn route(mut self, path: &'static str, method_router: MethodRouter<S>) -> Self {
        self.paths.push(path.to_string());
        self.router = self.router.route(path, method_router);
        self
    }

    /// Nest a child router and prefix its recorded paths.
    pub fn nest(mut self, prefix: &str, child: Routed<S>) -> Self {
        let prefix = prefix.trim_end_matches('/');
        for path in child.paths {
            self.paths.push(format!("{prefix}{path}"));
        }
        self.router = self.router.nest(prefix, child.router);
        self
    }

    /// Serve `document` at `GET /openapi.json` and the Swagger UI at `GET /docs`.
    pub fn with_openapi(mut self, document: &'static Value) -> Self {
        self.paths.push("/openapi.json".to_string());
        self.paths.push("/docs".to_string());
        self.router = self.router.merge(openapi_routes(document));
        self
    }
}

/// Routes that serve one OpenAPI document and the page that loads it.
pub fn openapi_routes<S>(document: &'static Value) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/openapi.json",
            get(move || async move { Json(document.clone()) }),
        )
        .route("/docs", get(swagger_ui))
}

async fn swagger_ui() -> impl IntoResponse {
    (
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        )],
        SWAGGER_HTML,
    )
}

/// Compare an OpenAPI path or an Axum path as `{param}` templates.
pub fn canonical_template(path: &str) -> String {
    path.split('/')
        .map(|segment| {
            if let Some(name) = segment.strip_prefix(':') {
                format!("{{{name}}}")
            } else {
                segment.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Check that `app` serves OpenAPI 3 JSON and the docs page.
///
/// When `registered` is set, every documented path — joined with the document's
/// server path — must be one of those router templates. `/service-info` must be
/// documented when the server path is `/` and the router registers it. Each
/// registered path must answer an unknown method with 405, so the recorded
/// templates are the routes the router actually has.
pub async fn check_openapi(app: &Router, registered: Option<&[String]>) -> Result<Value, String> {
    let document = read_openapi(app).await?;
    let version = document
        .get("openapi")
        .and_then(Value::as_str)
        .ok_or_else(|| "openapi field must be a string".to_string())?;
    if !version.starts_with("3.") {
        return Err(format!("openapi version must be 3.x, got {version}"));
    }
    if !document
        .get("paths")
        .and_then(Value::as_object)
        .is_some_and(|paths| !paths.is_empty())
    {
        return Err("openapi document has no paths".to_string());
    }
    read_docs(app).await?;

    if let Some(registered) = registered {
        let documented = documented_templates(&document)?;
        let registered_set: BTreeSet<String> = registered
            .iter()
            .map(|path| canonical_template(path))
            .collect();
        for path in &documented {
            if !registered_set.contains(path) {
                return Err(format!(
                    "{path} is documented but the router does not register it"
                ));
            }
        }
        // And the other way round. Without this, a route can ship undocumented for as
        // long as nobody notices: clients built from the document never learn it
        // exists, and the document looks complete, because nothing is missing from it
        // that it claims to have. That is the failure this check exists to prevent.
        //
        // Scope is the document's own base URL. A service may register routes outside
        // it -- /health and /service-info sit at the root while the API lives under
        // /ads/v1 -- and a document based at /ads/v1 has no way to describe those, so
        // requiring it would be asking for something unexpressible. /openapi.json and
        // /docs are the document's own plumbing and describe themselves.
        let server = server_path(&document);
        let base = server.trim_end_matches('/');
        // All of them, not the first: reporting one at a time turns documenting a
        // service into as many build-and-run cycles as it has gaps.
        let undocumented: Vec<&String> = registered_set
            .iter()
            .filter(|path| path.as_str() != "/openapi.json" && path.as_str() != "/docs")
            .filter(|path| {
                base.is_empty() || path.starts_with(&format!("{base}/")) || *path == base
            })
            .filter(|path| !documented.contains(*path))
            .collect();
        if !undocumented.is_empty() {
            let names: Vec<&str> = undocumented.iter().map(|p| p.as_str()).collect();
            return Err(format!(
                "{} registered but not in the document: {}",
                undocumented.len(),
                names.join(", ")
            ));
        }
        if (server.is_empty() || server == "/")
            && registered_set.contains("/service-info")
            && !documented.contains("/service-info")
        {
            return Err("service-info is registered but not documented".to_string());
        }
        let answered = allowed_methods(app, registered).await?;
        let mut wrong: Vec<String> = Vec::new();
        for (path, methods) in &answered {
            if path == "/openapi.json" || path == "/docs" || methods.is_empty() {
                continue;
            }
            let Some(entry) = document
                .get("paths")
                .and_then(Value::as_object)
                .and_then(|paths| {
                    paths
                        .iter()
                        .find(|(key, _)| canonical_template(&join_server(&server, key)) == *path)
                })
                .and_then(|(_, entry)| entry.as_object())
            else {
                continue; // paths outside the document's base are out of its scope
            };
            let described: BTreeSet<String> = entry
                .keys()
                .map(|key| key.to_ascii_lowercase())
                .filter(|key| matches!(key.as_str(), "get" | "put" | "post" | "delete" | "patch"))
                .collect();
            let missing: Vec<&str> = methods.difference(&described).map(String::as_str).collect();
            if !missing.is_empty() {
                wrong.push(format!(
                    "{path} answers {} but the document does not describe {}",
                    methods.iter().cloned().collect::<Vec<_>>().join("/"),
                    missing.join("/")
                ));
            }
        }
        if !wrong.is_empty() {
            return Err(wrong.join("; "));
        }
    }
    Ok(document)
}

/// Unknown-method probe. A missing route is 404. A registered route is 405.
pub async fn assert_routes_exist(app: &Router, paths: &[String]) -> Result<(), String> {
    allowed_methods(app, paths).await.map(|_| ())
}

/// The methods each path answers, read from the `Allow` header of a 405.
///
/// A path can be documented and still be wrong about what it does: /permission-mappings
/// listed only `post` while the router answered `get` too, so a reader of the document
/// had no way to know the collection could be read at all. Axum names the methods it
/// accepts in `Allow` when it refuses one, which makes the truth readable without
/// teaching the router to describe itself.
pub async fn allowed_methods(
    app: &Router,
    paths: &[String],
) -> Result<std::collections::BTreeMap<String, BTreeSet<String>>, String> {
    let mut out = std::collections::BTreeMap::new();
    for path in paths {
        let uri = concrete_path(path);
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(
                        axum::http::Method::from_bytes(b"PROPFIND")
                            .expect("PROPFIND is a valid method token"),
                    )
                    .uri(&uri)
                    .body(Body::empty())
                    .expect("probe request"),
            )
            .await
            .expect("router error is infallible");
        if response.status() == StatusCode::NOT_FOUND {
            return Err(format!(
                "{path} is not registered (probe {uri} returned 404)"
            ));
        }
        if response.status() != StatusCode::METHOD_NOT_ALLOWED {
            return Err(format!(
                "{path} probe {uri} returned {}, expected 405",
                response.status()
            ));
        }
        let allow = response
            .headers()
            .get(header::ALLOW)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .split(',')
            .map(|method| method.trim().to_ascii_lowercase())
            .filter(|method| !method.is_empty() && method != "head" && method != "options")
            .collect::<BTreeSet<String>>();
        out.insert(canonical_template(path), allow);
    }
    Ok(out)
}

async fn read_openapi(app: &Router) -> Result<Value, String> {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .expect("openapi request"),
        )
        .await
        .expect("router error is infallible");
    if response.status() != StatusCode::OK {
        return Err(format!("GET /openapi.json returned {}", response.status()));
    }
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !content_type.starts_with("application/json") {
        return Err(format!("GET /openapi.json content-type is {content_type}"));
    }
    let bytes = axum::body::to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .map_err(|err| format!("read /openapi.json: {err}"))?;
    serde_json::from_slice(&bytes).map_err(|err| format!("/openapi.json is not JSON: {err}"))
}

async fn read_docs(app: &Router) -> Result<(), String> {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/docs")
                .body(Body::empty())
                .expect("docs request"),
        )
        .await
        .expect("router error is infallible");
    if response.status() != StatusCode::OK {
        return Err(format!("GET /docs returned {}", response.status()));
    }
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !content_type.starts_with("text/html") {
        return Err(format!("GET /docs content-type is {content_type}"));
    }
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .map_err(|err| format!("read /docs: {err}"))?;
    let html = String::from_utf8_lossy(&bytes);
    if !html.contains("/openapi.json") {
        return Err("GET /docs does not load /openapi.json".to_string());
    }
    Ok(())
}

fn documented_templates(document: &Value) -> Result<BTreeSet<String>, String> {
    let paths = document
        .get("paths")
        .and_then(Value::as_object)
        .ok_or_else(|| "openapi paths must be an object".to_string())?;
    let prefix = server_path(document);
    let mut documented = BTreeSet::new();
    for path in paths.keys() {
        if !path.starts_with('/') {
            return Err(format!("openapi path {path} must start with /"));
        }
        documented.insert(canonical_template(&join_server(&prefix, path)));
    }
    Ok(documented)
}

fn server_path(document: &Value) -> String {
    let raw = document
        .get("servers")
        .and_then(Value::as_array)
        .and_then(|servers| servers.first())
        .and_then(|server| server.get("url"))
        .and_then(Value::as_str)
        .unwrap_or("/");
    if let Some(rest) = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
    {
        rest.find('/')
            .map(|index| rest[index..].to_string())
            .unwrap_or_else(|| "/".to_string())
    } else if raw.starts_with('/') {
        raw.to_string()
    } else {
        "/".to_string()
    }
}

fn join_server(prefix: &str, path: &str) -> String {
    let prefix = prefix.trim_end_matches('/');
    if prefix.is_empty() || prefix == "/" {
        path.to_string()
    } else {
        format!("{prefix}{path}")
    }
}

fn concrete_path(path: &str) -> String {
    path.split('/')
        .map(|segment| {
            if segment.starts_with(':')
                || (segment.starts_with('{') && segment.ends_with('}') && segment.len() > 2)
            {
                "probe"
            } else {
                segment
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Set `info.version`. Callers pass their own `env!("CARGO_PKG_VERSION")`.
pub fn stamp_version(mut document: Value, version: &str) -> Value {
    if let Some(info) = document.get_mut("info") {
        info["version"] = Value::String(version.to_string());
    }
    document
}

/// Parse an OpenAPI JSON document and set `info.version`.
pub fn load_spec(json: &str, version: &str) -> Value {
    let document = serde_json::from_str(json).expect("openapi json");
    stamp_version(document, version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    fn sample_document() -> &'static Value {
        static DOC: OnceLock<Value> = OnceLock::new();
        DOC.get_or_init(|| {
            serde_json::json!({
                "openapi": "3.0.3",
                "info": { "title": "Example", "version": "0.0.0" },
                "servers": [{ "url": "/" }],
                "paths": {
                    "/health": { "get": { "responses": { "200": { "description": "ok" } } } },
                    "/service-info": { "get": { "responses": { "200": { "description": "info" } } } },
                    "/widgets/{id}": { "get": { "responses": { "200": { "description": "one" } } } }
                }
            })
        })
    }

    fn app() -> Router {
        Router::new()
            .route("/health", get(|| async { "ok" }))
            .route("/service-info", get(|| async { "info" }))
            .route("/widgets/:id", get(|| async { "widget" }))
            .merge(openapi_routes(sample_document()))
    }

    #[tokio::test]
    async fn document_matches_registered_routes() {
        let registered = vec![
            "/health".to_string(),
            "/service-info".to_string(),
            "/widgets/:id".to_string(),
            "/openapi.json".to_string(),
            "/docs".to_string(),
        ];
        let doc = check_openapi(&app(), Some(&registered))
            .await
            .expect("openapi");
        assert_eq!(doc["openapi"], "3.0.3");
        assert!(doc["paths"]["/widgets/{id}"].is_object());
    }

    #[tokio::test]
    async fn rejects_a_path_the_router_does_not_register() {
        let registered = vec![
            "/health".to_string(),
            "/openapi.json".to_string(),
            "/docs".to_string(),
        ];
        let err = check_openapi(&app(), Some(&registered))
            .await
            .expect_err("extra path");
        assert!(err.contains("not register"), "unexpected error: {err}");
    }

    #[test]
    fn server_prefix_joins_ads_paths() {
        assert_eq!(
            join_server("/ads/v1", "/researchers/{id}"),
            "/ads/v1/researchers/{id}"
        );
        assert_eq!(join_server("/", "/health"), "/health");
        assert_eq!(
            canonical_template("/ads/v1/researchers/:id"),
            "/ads/v1/researchers/{id}"
        );
    }
}
