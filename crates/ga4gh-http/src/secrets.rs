// SPDX-License-Identifier: Apache-2.0

//! Startup guard against published secrets and signing keys.

use serde_json::Value;

/// Set to `1`, `true` or `yes` to accept documented development secrets outside
/// development. For CI. It never allows a published signing key.
pub const ALLOW_DEV_SECRETS_ENV: &str = "GA4GH_ALLOW_DEV_SECRETS";

/// Environment assumed when a config does not name one. The strict side, so a
/// forgotten field does not switch the guards off.
pub fn default_environment() -> String {
    "prod".to_string()
}

/// Whether `environment` is explicitly a development label.
pub fn is_development(environment: &str) -> bool {
    matches!(environment, "development" | "dev" | "local")
}

/// Values that appear in this repository's development stack.
const DEVELOPMENT_SECRETS: &[&str] = &[
    "dev-broker-cookie-secret",
    "dev-visa-api-key",
    "dev-ads-api-key",
    "dev-service-registry-key",
    "dev-admin-ui-session-secret-min-32-chars",
    "mock-client-secret",
    "ga4gh",
    "secret",
    "password",
];

/// How the placeholders in the example files start (compared in lower case with
/// `_` read as `-`).
const PLACEHOLDER_PREFIXES: &[&str] = &[
    "change-me",
    "changeme",
    "set-via-secret",
    "from-keycloak-or-entra-client",
];

/// Key ids (base64url SHA-256 of the modulus) of the private keys that were
/// committed under `docker/secrets/` in `e669a58`. Anyone can sign with them.
const PUBLISHED_KEY_IDS: &[&str] = &[
    "sIGPkMV625KCQYMj4Up0L9Eo7eLrgU1FKkoXgCKVBEc", // broker_rs256.pem
    "6GGNLvCx-xZL_nqr6DMAU0sevhDwiMpiSIBedc3h0c0", // registry_rs256.pem
    "RZkWi4oiYKHcU-RZ3V35Oa1NulrV2Vvlf3lCRiac7co", // mock_idp_rs256.pem
];

fn is_published_secret(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase().replace('_', "-");
    value.is_empty()
        || DEVELOPMENT_SECRETS.contains(&value.as_str())
        || PLACEHOLDER_PREFIXES
            .iter()
            .any(|prefix| value.starts_with(prefix))
}

/// Password part of a `scheme://user:password@host` URL.
fn url_password(url: &str) -> Option<&str> {
    let (userinfo, _) = url.split_once("://")?.1.rsplit_once('@')?;
    Some(userinfo.split_once(':')?.1)
}

fn override_enabled(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes"
        )
    })
}

/// Refuse documented development values and unfilled placeholders outside
/// development. `secrets` pairs a name for the message with the value; `None`
/// means unset and is not judged. A database URL is judged by its password.
/// The message names the setting, never the value.
pub fn reject_published_secrets<'a>(
    environment: &str,
    secrets: impl IntoIterator<Item = (&'a str, Option<String>)>,
) -> Result<(), String> {
    let allowed = override_enabled(std::env::var(ALLOW_DEV_SECRETS_ENV).ok().as_deref());
    if is_development(environment) || allowed {
        return Ok(());
    }
    let bad: Vec<&str> = secrets
        .into_iter()
        .filter(|(_, value)| {
            value.as_deref().is_some_and(|value| {
                if value.contains("://") {
                    url_password(value).is_some_and(is_published_secret)
                } else {
                    is_published_secret(value)
                }
            })
        })
        .map(|(name, _)| name)
        .collect();
    if bad.is_empty() {
        return Ok(());
    }
    Err(format!(
        "refusing to start with environment `{environment}`: these secrets are empty, a documented development value or an unfilled placeholder: {}",
        bad.join(", ")
    ))
}

/// Refuse a JWKS that holds a signing key published in this repository's git
/// history. Applies in every environment.
pub fn reject_published_signing_keys(jwks: &Value) -> Result<(), String> {
    let published = jwks["keys"].as_array().into_iter().flatten().any(|key| {
        key["kid"]
            .as_str()
            .is_some_and(|kid| PUBLISHED_KEY_IDS.contains(&kid))
    });
    if published {
        return Err(
            "signing key is public: it was committed to the ga4gh-infra git history; generate a new one with `ga4gh-infra keygen`"
                .to_string(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn check(environment: &str, value: &str) -> Result<(), String> {
        reject_published_secrets(environment, [("SOME_SECRET", Some(value.to_string()))])
    }

    #[test]
    fn published_values_are_refused_outside_development_only() {
        for value in [
            "dev-visa-api-key",
            "CHANGE_ME",
            "CHANGE_ME_OPENSSL_RAND_BASE64_32",
            "change-me-visa-api-key",
            "SET_VIA_SECRET_MIN_32_CHARS____________",
            "from-keycloak-or-entra-client",
            "postgres://ga4gh:ga4gh@postgres:5432/visa_registry",
            "postgres://ga4gh_app:CHANGE_ME@postgres:5432/visa_registry",
            " ",
        ] {
            for environment in ["prod", "test", "staging", ""] {
                let err = check(environment, value).expect_err(value);
                assert!(err.contains("SOME_SECRET"));
            }
            assert!(check("development", value).is_ok());
        }
    }

    #[test]
    fn unique_and_unset_values_pass() {
        for value in [
            "q7mJ0bq0mCwz1a2Zb3cYk1n8x5u9r4t6",
            "postgres://ga4gh:q7mJ0bq0@db:5432/visa_registry",
            "postgres://db/visa_registry",
            "sqlite:///data/visa_registry.sqlite",
        ] {
            assert!(check("prod", value).is_ok(), "{value}");
        }
        assert!(reject_published_secrets("prod", [("UNSET", None)]).is_ok());
    }

    #[test]
    fn override_needs_a_true_value() {
        for value in ["1", "true", "YES"] {
            assert!(override_enabled(Some(value)));
        }
        for value in [None, Some(""), Some("0"), Some("false")] {
            assert!(!override_enabled(value));
        }
    }

    #[test]
    fn published_signing_keys_are_refused_anywhere_in_the_jwks() {
        let jwks = json!({"keys": [{"kid": "fresh"}, {"kid": PUBLISHED_KEY_IDS[1]}]});
        assert!(reject_published_signing_keys(&jwks).is_err());
        assert!(reject_published_signing_keys(&json!({"keys": [{"kid": "fresh"}]})).is_ok());
    }

    #[test]
    fn missing_environment_is_not_development() {
        assert!(!is_development(&default_environment()));
    }
}
