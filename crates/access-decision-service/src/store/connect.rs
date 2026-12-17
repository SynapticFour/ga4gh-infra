// SPDX-License-Identifier: Apache-2.0

use super::*;

impl AdsStore {
    pub async fn connect(
        database: &DatabaseConfig,
        url: &str,
        webhook_urls: Vec<String>,
    ) -> Result<Self, AdsError> {
        Self::connect_with_pepper(database, url, webhook_urls, String::new()).await
    }

    pub async fn connect_with_pepper(
        database: &DatabaseConfig,
        url: &str,
        webhook_urls: Vec<String>,
        api_key_pepper: String,
    ) -> Result<Self, AdsError> {
        match database.driver {
            #[cfg(feature = "postgres")]
            DatabaseDriver::Postgres => {
                let pool = PgPool::connect(url).await.map_err(map_db_err)?;
                if database.auto_migrate {
                    sqlx::migrate!().run(&pool).await.map_err(map_db_err)?;
                }
                Ok(Self {
                    pool: DbPool::Postgres(pool),
                    webhook_urls: Arc::new(webhook_urls),
                    http: webhook_http_client()?,
                    api_key_pepper,
                })
            }
            #[cfg(feature = "sqlite")]
            DatabaseDriver::Sqlite => Self::connect_sqlite(url, webhook_urls, api_key_pepper).await,
            #[cfg(not(feature = "postgres"))]
            DatabaseDriver::Postgres => Err(AdsError::Config(
                "ADS was built without the `postgres` feature".to_string(),
            )),
            #[cfg(not(feature = "sqlite"))]
            DatabaseDriver::Sqlite => Err(AdsError::Config(
                "ADS was built without the `sqlite` feature".to_string(),
            )),
        }
    }

    #[cfg(feature = "sqlite")]
    async fn connect_sqlite(
        url: &str,
        webhook_urls: Vec<String>,
        api_key_pepper: String,
    ) -> Result<Self, AdsError> {
        use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
        use std::str::FromStr;

        let options = SqliteConnectOptions::from_str(url)
            .map_err(|err| AdsError::Database(format!("invalid SQLite URL: {err}")))?
            .create_if_missing(true);

        if !options.get_filename().as_os_str().is_empty() {
            if let Some(parent) = options.get_filename().parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|err| {
                        AdsError::Database(format!(
                            "creating SQLite directory `{}`: {err}",
                            parent.display()
                        ))
                    })?;
                }
            }
        }

        let pool = SqlitePoolOptions::new()
            .connect_with(options)
            .await
            .map_err(map_db_err)?;
        sqlx::migrate!().run(&pool).await.map_err(map_db_err)?;
        Ok(Self {
            pool: DbPool::Sqlite(pool),
            webhook_urls: Arc::new(webhook_urls),
            http: webhook_http_client()?,
            api_key_pepper,
        })
    }

    /// Make `raw_key` the active key named `name`.
    ///
    /// An already active key changes nothing. A different one replaces the keys of
    /// that name, so changing the environment variable and restarting rotates the
    /// key. Keys stored under other names stay valid. Setting a replaced key again
    /// re-activates it, so a rollback works.
    pub async fn ensure_bootstrap_api_key(
        &self,
        raw_key: &str,
        name: &str,
    ) -> Result<(), AdsError> {
        let hashes = ga4gh_http::lookup_hashes(raw_key, &self.api_key_pepper);
        let current = ga4gh_http::hash_api_key(raw_key, &self.api_key_pepper);
        let id = Uuid::new_v4().to_string();
        let now = unix_now();
        let replaced = with_pool!(self, pool, {
            let mut tx = pool.begin().await.map_err(map_db_err)?;
            let mut active = false;
            for hash in &hashes {
                active |= sqlx::query(
                    "SELECT 1 FROM api_keys WHERE key_hash = $1 AND revoked_at IS NULL",
                )
                .bind(hash)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_db_err)?
                .is_some();
            }
            if !active {
                sqlx::query(
                    "INSERT INTO api_keys (id, name, key_hash, created_at)
                     VALUES ($1, $2, $3, $4)
                     ON CONFLICT (key_hash) DO UPDATE SET revoked_at = NULL, name = excluded.name",
                )
                .bind(&id)
                .bind(name)
                .bind(&current)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(map_db_err)?;
            }
            let replaced = sqlx::query(
                "UPDATE api_keys SET revoked_at = $1
                 WHERE name = $2 AND revoked_at IS NULL AND key_hash <> $3 AND key_hash <> $4",
            )
            .bind(now)
            .bind(name)
            .bind(&hashes[0])
            .bind(&hashes[hashes.len() - 1])
            .execute(&mut *tx)
            .await
            .map_err(map_db_err)?
            .rows_affected();
            tx.commit().await.map_err(map_db_err)?;
            Ok::<u64, AdsError>(replaced)
        })?;
        if replaced > 0 {
            tracing::info!(
                audit = true,
                event = "api_key.rotated",
                name,
                replaced,
                "bootstrap API key replaced"
            );
        }
        Ok(())
    }

    pub async fn verify_api_key(&self, raw_key: &str) -> Result<Option<String>, AdsError> {
        for key_hash in ga4gh_http::lookup_hashes(raw_key, &self.api_key_pepper) {
            let name = with_pool!(self, pool, {
                sqlx::query("SELECT name FROM api_keys WHERE key_hash = $1 AND revoked_at IS NULL")
                    .bind(&key_hash)
                    .fetch_optional(pool)
                    .await
                    .map_err(map_db_err)
                    .map(|row| row.map(|row| row.get("name")))
            })?;
            if name.is_some() {
                return Ok(name);
            }
        }
        Ok(None)
    }
}
