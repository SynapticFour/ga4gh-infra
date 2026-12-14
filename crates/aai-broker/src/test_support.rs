// SPDX-License-Identifier: Apache-2.0

//! Test helpers shared across broker unit tests.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rand_chacha::rand_core::SeedableRng;
use rsa::pkcs8::EncodePrivateKey;
use rsa::PrivateKey as RsaPrivateKey;

use crate::app::AppState;
use crate::auth_codes::AuthCodeStore;
use crate::config::BrokerConfig;
use crate::keys::SigningKeys;
use crate::passport_ledger::PassportLedger;
use crate::profile::ProfileStore;
use crate::session::SessionManager;
use crate::upstream::{build_http_client, UpstreamRegistry};
use crate::visa_documents::VisaDocumentStore;

/// PEM for [`test_signing_keys`]. Generated once per process.
pub fn test_signing_key_pem() -> &'static str {
    static PEM: OnceLock<String> = OnceLock::new();
    PEM.get_or_init(|| {
        let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(42);
        let private_key =
            RsaPrivateKey::new(&mut rng, 2048).expect("generate deterministic test RSA key");
        private_key
            .to_pkcs8_pem(rsa::pkcs8::LineEnding::LF)
            .expect("encode test key")
            .to_string()
    })
    .as_str()
}

/// Return deterministic signing keys for unit tests.
pub fn test_signing_keys() -> &'static SigningKeys {
    static KEYS: OnceLock<SigningKeys> = OnceLock::new();
    KEYS.get_or_init(|| SigningKeys::from_pem(test_signing_key_pem()).expect("test signing keys"))
}

/// Minimal broker config for route tests (no upstream IdPs).
pub fn test_config() -> BrokerConfig {
    config::Config::builder()
        .add_source(config::File::from_str(
            r#"
            upstream_idps = []

            [server]
            host = "127.0.0.1"
            port = 8080
            external_url = "http://127.0.0.1:8080"
            environment = "test"

            [signing]
            private_key_pem = "/unused"
            passport_lifetime_seconds = 900
            token_lifetime_seconds = 900

            [session]
            cookie_secret_env = "BROKER_OPENAPI_TEST_COOKIE"
            session_lifetime_seconds = 600
            "#,
            config::FileFormat::Toml,
        ))
        .build()
        .expect("config")
        .try_deserialize()
        .expect("broker config")
}

/// Router state without upstream IdPs; routes that need one answer `UnknownIdp`.
pub fn test_state() -> Arc<AppState> {
    Arc::new(AppState {
        config: test_config(),
        keys: SigningKeys::from_pem(crate::test_support::test_signing_key_pem())
            .expect("signing keys"),
        sessions: SessionManager::new("openapi-test-secret", 600, false),
        upstream: UpstreamRegistry::empty(),
        visa_sources: Vec::new(),
        ads: None,
        profiles: ProfileStore::default(),
        visa_documents: VisaDocumentStore::default(),
        http_client: build_http_client(None).expect("http client"),
        login_limiter: ga4gh_http::SlidingWindowLimiter::new(0, Duration::from_secs(60)),
        passport_ledger: PassportLedger::new(None),
        visa_verifier: None,
        auth_codes: AuthCodeStore::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_test_keys() {
        let a = test_signing_keys().jwks().clone();
        let b = test_signing_keys().jwks();
        assert_eq!(a, *b);
    }
}
