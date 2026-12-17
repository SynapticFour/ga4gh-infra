// SPDX-License-Identifier: Apache-2.0

//! Service registry configuration loaded from TOML and environment variables.

use std::path::Path;

use serde::Deserialize;

/// Top-level service registry configuration.
#[derive(Debug, Clone, Deserialize)]
pub struct RegistryConfig {
    /// HTTP server settings.
    pub server: ServerConfig,
    /// Database connection settings.
    pub database: DatabaseConfig,
    /// Internal registration authentication settings.
    pub auth: AuthConfig,
}

/// HTTP server configuration.
#[derive(Debug, Clone, Deserialize)]
pub struct ServerConfig {
    /// Bind address host.
    pub host: String,
    /// Bind port.
    pub port: u16,
    /// Public base URL of this registry (no trailing slash).
    pub external_url: String,
    /// Deployment environment label.
    #[serde(default = "default_environment")]
    pub environment: String,
    /// When true, registration write endpoints are disabled.
    #[serde(default)]
    pub read_only: bool,
    /// Age in seconds after which `GET` marks a row `stale`. Unset means every row is fresh.
    /// Set this to at least twice the heartbeat interval of the services that register here.
    /// Rows are not deleted.
    #[serde(default)]
    pub stale_after_seconds: Option<u64>,
}

fn default_environment() -> String {
    ga4gh_http::default_environment()
}

/// Supported database backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DatabaseDriver {
    /// PostgreSQL (production default).
    #[default]
    Postgres,
    /// SQLite file database (desktop / Africa-mode).
    Sqlite,
}

/// Database persistence configuration.
#[derive(Debug, Clone, Deserialize)]
pub struct DatabaseConfig {
    /// Database driver (`postgres` or `sqlite`).
    #[serde(default)]
    pub driver: DatabaseDriver,
    /// Inline connection URL (`postgres://...` or `sqlite:///path/to/db.sqlite`).
    #[serde(default)]
    pub url: Option<String>,
    /// Environment variable holding the connection URL when `url` is not set inline.
    #[serde(default = "default_url_env")]
    pub url_env: String,
    /// Run embedded migrations on startup (PostgreSQL only; SQLite always migrates).
    #[serde(default)]
    pub auto_migrate: bool,
}

fn default_url_env() -> String {
    "SERVICE_REGISTRY_DATABASE_URL".to_string()
}

/// Internal service registration authentication configuration.
#[derive(Debug, Clone, Deserialize)]
pub struct AuthConfig {
    /// Environment variable holding the shared registration API key.
    pub registration_api_key_env: String,
}

impl RegistryConfig {
    /// Load configuration from a TOML file, with optional `SERVICE_REGISTRY__` overrides.
    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Self, config::ConfigError> {
        let path = path.as_ref();
        let settings = config::Config::builder()
            .add_source(config::File::from(path))
            .add_source(config::Environment::with_prefix("SERVICE_REGISTRY").separator("__"))
            .build()?;
        settings.try_deserialize()
    }

    /// Resolve the database connection URL from inline config or environment.
    pub fn database_url(&self) -> Result<String, crate::error::RegistryError> {
        if let Some(url) = &self.database.url {
            if url.trim().is_empty() {
                return Err(crate::error::RegistryError::Config(
                    "database.url must not be empty".to_string(),
                ));
            }
            return Ok(url.clone());
        }

        std::env::var(&self.database.url_env).map_err(|err| {
            crate::error::RegistryError::Config(format!(
                "missing database URL env `{}`: {err}",
                self.database.url_env
            ))
        })
    }

    /// Whether embedded migrations should run on startup.
    pub fn should_auto_migrate(&self) -> bool {
        match self.database.driver {
            DatabaseDriver::Sqlite => true,
            DatabaseDriver::Postgres => self.database.auto_migrate,
        }
    }

    /// Resolve the internal registration API key from the configured environment variable.
    pub fn registration_api_key(&self) -> Result<String, std::env::VarError> {
        std::env::var(&self.auth.registration_api_key_env)
    }

    /// Refuse documented development secrets and placeholders outside development.
    pub fn reject_published_secrets(&self) -> Result<(), String> {
        ga4gh_http::reject_published_secrets(
            &self.server.environment,
            [
                (
                    self.auth.registration_api_key_env.as_str(),
                    self.registration_api_key().ok(),
                ),
                ("database URL", self.database_url().ok()),
            ],
        )
    }

    /// Public base URL for registry metadata.
    pub fn external_url(&self) -> &str {
        self.server.external_url.trim_end_matches('/')
    }

    /// Returns `true` when the deployment is explicitly marked as development.
    pub fn is_development(&self) -> bool {
        ga4gh_http::is_development(&self.server.environment)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_example_config_shape() {
        let toml = r#"
            [server]
            host = "0.0.0.0"
            port = 8083
            external_url = "https://registry.example.org"
            environment = "test"
            read_only = true

            [database]
            driver = "sqlite"
            url = "sqlite:///tmp/service_registry.sqlite"

            [auth]
            registration_api_key_env = "SERVICE_REGISTRY_REGISTRATION_KEY"
        "#;

        let config: RegistryConfig = config::Config::builder()
            .add_source(config::File::from_str(toml, config::FileFormat::Toml))
            .build()
            .expect("build config")
            .try_deserialize()
            .expect("parse config");

        assert!(config.server.read_only);
        assert!(config.server.stale_after_seconds.is_none());
        assert_eq!(config.external_url(), "https://registry.example.org");
        assert_eq!(config.database.driver, DatabaseDriver::Sqlite);
        assert_eq!(
            config.database_url().expect("url"),
            "sqlite:///tmp/service_registry.sqlite"
        );
    }
}
