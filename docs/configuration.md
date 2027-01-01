# Configuration reference

All services load TOML configuration files. Environment variables override or supplement config via `*_env` fields or the `REGISTRY__` / service-specific prefixes documented in each crate.

Example files live in [`config/`](../config/). Docker uses [`docker/config/`](../docker/config/).

Each public service also serves its HTTP interface as OpenAPI 3 at `GET /openapi.json`. `GET /docs` is a page that loads that document. The access decision service serves [`docs/ads/openapi.yaml`](ads/openapi.yaml). The other services describe the routes they register.

---

## aai-broker

File: `broker.toml` — see [`config/broker.example.toml`](../config/broker.example.toml)

### `[server]`

| Field | Type | Description |
|-------|------|-------------|
| `host` | string | Bind address (e.g. `0.0.0.0`) |
| `port` | u16 | Listen port (default stack: `8080`) |
| `external_url` | string | Public base URL, no trailing slash; used as Passport JWT `iss` |
| `environment` | string | `prod`, `test`, `dev`, `staging`, or `development` — controls trace logging policy and whether documented development secrets are accepted. Default `prod`: without this field the strict rules apply |
| `allowed_return_url_origins` | string[] | Origins (scheme + host + port) permitted as OAuth `return_url`. Empty rejects all `return_url` values outside development |
| `login_rate_limit_per_minute` | u32 | Max `/login` and `/callback` attempts per client IP per minute (`0` disables; default `20`) |
| `admin_api_key_env` | string | Env var for `POST /revoke-passports` (`X-API-Key`; default `BROKER_ADMIN_API_KEY`) |
| `passport_ledger_path` | path | Optional JSON file for Passport issue/revoke persistence (shared volume when running replicas) |

### `[signing]`

| Field | Type | Description |
|-------|------|-------------|
| `private_key_pem` | path | RS256 PKCS#8 PEM for Passport signing |
| `previous_key_pems` | path[] | Extra PEMs (public or private) published in JWKS during key rotation overlap |
| `passport_lifetime_seconds` | u64 | Passport JWT `exp` offset from issuance (use `900` in production so revocation is observed promptly) |
| `token_lifetime_seconds` | u64 | OAuth access token lifetime for `/userinfo` |

### `[session]`

| Field | Type | Description |
|-------|------|-------------|
| `cookie_secret_env` | string | Env var holding HMAC secret for RP session cookies |
| `session_lifetime_seconds` | u64 | RP session cookie TTL |

### `[[upstream_idps]]`

| Field | Type | Description |
|-------|------|-------------|
| `name` | string | Short name for `/login/:idp_name` |
| `issuer` | URL | Upstream OIDC issuer (`iss`) |
| `client_id` | string | OAuth client ID registered at the IdP |
| `client_secret_env` | string | Env var for client secret |
| `scopes` | string[] | OIDC scopes (must include `openid`) |
| `subject_prefix` | string | Passport `sub` becomes `{subject_prefix}:{sub}`. Letters, digits, `.`, `_`, `-`. With several IdPs at most one may leave it unset, or the broker refuses to start |
| `trust_groups` | bool | Whether this IdP may assign groups and feed ADS permission mappings. Default: `true` for the only IdP and for the one without a prefix, otherwise `false` |

See [several IdPs](idp-integration.md#several-idps).

#### `[upstream_idps.claim_mapping]`

Maps upstream JWT claim names to GA4GH identity fields (`sub`, `email`, `affiliation`, etc.).

### `[[visa_sources]]`

| Field | Type | Description |
|-------|------|-------------|
| `name` | string | Label for logs |
| `url` | URL | Visa registry base URL (`GET /visas?sub=`) |
| `api_key_env` | string | Env var for `X-API-Key` (default: `REGISTRY_BOOTSTRAP_API_KEY`) |
| `required` | bool | When true (default), a failed fetch aborts Passport issuance |

### `[ads]` (optional)

| Field | Type | Description |
|-------|------|-------------|
| `url` | URL | Access Decision Service base URL |
| `sync_api_key_env` | string | Env var for DAC API key (default: `ADS_DAC_API_KEY`) |

When configured, the broker calls `POST /ads/v1/researchers/sync` after upstream login and merges signed visas from `GET /ads/v1/researchers/:id/signed-visas` into the Passport.

### `[passport]` (optional)

Controls whether Visa JWTs are embedded in the access token. See [ADR-005](DECISIONS.md) and [PASSPORT-SIZE.md](PASSPORT-SIZE.md).

| Field | Type | Description |
|-------|------|-------------|
| `embed_visas` | bool | Default **`true`**. When `true`, Visa JWTs are placed in `ga4gh_passport_v1` inside the access token (self-contained; large `Authorization`). When `false`, `ga4gh_passport_v1` is empty in the token and `GET /userinfo` returns the Visas from an in-memory store (TTL = Passport `exp`; max 10 000 entries / 64 MiB; restart → 401 until re-login; 401 from `/userinfo` means the token is unknown or revoked, never "no Visas", ADR-007). In-repo **ga4gh-clearinghouse** / **sample-resource** fetch UserInfo when the claim is empty (ADR-006; proposed `ga4gh-infra-v0.2.8`). See [PASSPORT-SIZE.md](PASSPORT-SIZE.md) before flipping to `false` |

```toml
[passport]
embed_visas = true
```

### `[token_claims]` (optional)

Default off. Off leaves passport bytes as they are today: `groups` comes from the verified upstream ID token, `aud` is omitted, and visa JWTs are embedded without a signature check. See [ADR-004](DECISIONS.md).

| Field | Type | Description |
|-------|------|-------------|
| `enabled` | bool | Default `false`. When `true`, `claim_name` is filled only from signature-checked visas |
| `claim_name` | string | Passport claim for those values. Default `groups` |
| `visa_type` | string | `ga4gh_visa_v1.type` to copy. Default `AffiliationAndRole` |
| `audiences` | string[] | At most one. Empty omits `aud`. Written only when `enabled` is true. More than one refuses startup even when `enabled` is false |
| `jwks_file` | path | Visa-issuer JWKS. Required when `enabled` or `verify_embedded_visas` is true, unless `jwks_url` is set |
| `jwks_url` | URL | Same JWKS fetched at startup. An issuer that refuses connections is retried for about 10 seconds, then startup fails. Read again, at most every 30 seconds, when a visa names an unknown `kid`. Not fetched when both switches are off |
| `verify_embedded_visas` | bool | Default `false`. When `true`, visas that fail the same check are dropped before embedding and logged. Example configs turn this on with the registry JWKS. Only one JWKS is supported: leave it off if a second visa source signs with its own key |

One audience is shared by every resource server that accepts it. A token valid for one of them is valid for the others. The check is RS256 against that JWKS. The visa `jku` header is ignored. A visa whose `sub` is not the passport subject contributes nothing. Upstream ID token groups are not copied into the flat claim while `enabled` is true.

---

## visa-registry

File: `visa-registry.toml` — see [`config/visa-registry.example.toml`](../config/visa-registry.example.toml)

### `[server]`

Same shape as broker (`host`, `port`, `external_url`, `environment`).

### `[signing]`

| Field | Type | Description |
|-------|------|-------------|
| `private_key_pem` | path | RS256 PEM for visa JWT signing |
| `visa_lifetime_seconds` | u64 | Default visa JWT lifetime |

### `[database]`

| Field | Type | Description |
|-------|------|-------------|
| `driver` | string | `postgres` (default) or `sqlite` |
| `url` | string | Optional inline connection URL |
| `url_env` | string | Env var for URL when `url` omitted (default: `REGISTRY_DATABASE_URL`) |
| `auto_migrate` | bool | Run migrations on startup (PostgreSQL only; SQLite always migrates) |

**SQLite example:**

```toml
[database]
driver = "sqlite"
url = "sqlite:///var/lib/ga4gh/visa_registry.sqlite"
```

**PostgreSQL example:**

```toml
[database]
driver = "postgres"
url_env = "REGISTRY_DATABASE_URL"
auto_migrate = true
```

### `[auth]`

| Field | Type | Description |
|-------|------|-------------|
| `bootstrap_api_key_env` | string | Env var; registered on first startup if no API keys exist |
| `api_key_pepper_env` | string | Env var for HMAC pepper (default `GA4GH_API_KEY_PEPPER`). Empty in development keeps legacy SHA-256 hashes |

DAC requests use header `X-API-Key`.

---

## duo-service

File: `duo-service.toml` — see [`config/duo-service.example.toml`](../config/duo-service.example.toml)

### `[server]`

`host`, `port`, `external_url`, `environment` only. DUO catalog is embedded at build time.

---

## service-registry

File: `service-registry.toml` — see [`config/service-registry.example.toml`](../config/service-registry.example.toml)

### `[server]`

| Field | Type | Description |
|-------|------|-------------|
| `host`, `port`, `external_url`, `environment` | | Same as other services |
| `read_only` | bool | When `true`, reject registration writes (public production mode) |
| `stale_after_seconds` | number, optional | When set, `GET /services` sets `stale: true` on a row whose server `updatedAt` is older than this many seconds. Unset leaves `stale` false. Use at least twice the heartbeat interval of the services that register. Rows are not deleted |

### `[database]`

| Field | Type | Description |
|-------|------|-------------|
| `url_env` | string | PostgreSQL URL env (default: `SERVICE_REGISTRY_DATABASE_URL`) |

### `[auth]`

| Field | Type | Description |
|-------|------|-------------|
| `registration_api_key_env` | string | Env var for write API key |

---

## access-decision-service (ADS)

File: `ads.toml` — see [`config/ads.example.toml`](../config/ads.example.toml). Full design docs: [`docs/ads/`](ads/README.md).

### `[server]`

| Field | Type | Description |
|-------|------|-------------|
| `host`, `port`, `external_url`, `environment` | | Standard server block (default port `8090`) |

### `[database]`

Same shape as visa-registry (`driver`, `url`, `url_env`, `auto_migrate`). Default env: `ADS_DATABASE_URL`.

### `[oidc]`

| Field | Type | Description |
|-------|------|-------------|
| `jwks_cache_ttl_seconds` | u64 | JWKS cache TTL |
| `trusted_brokers` | array | Broker issuers trusted for researcher Bearer JWTs |

### `[auth]`

| Field | Type | Description |
|-------|------|-------------|
| `bootstrap_api_key_env` | string | DAC/admin API key env (default: `ADS_DAC_API_KEY`) |
| `api_key_pepper_env` | string | Env var for HMAC pepper (default `GA4GH_API_KEY_PEPPER`) |

### `[visas]`

| Field | Type | Description |
|-------|------|-------------|
| `default_source_url` | URL | `source` claim on ADS-issued visa exports |

### `[visa_registry]` (optional)

| Field | Type | Description |
|-------|------|-------------|
| `url` | URL | Visa registry used to sign exported claims |
| `api_key_env` | string | DAC API key for `POST /visas` (default: `REGISTRY_BOOTSTRAP_API_KEY`) |

### `[webhooks]` (optional)

| Field | Type | Description |
|-------|------|-------------|
| `urls` | string[] | HTTP endpoints that receive POSTed audit events |

Researcher routes use Bearer JWT; DAC/admin routes use `X-API-Key`. OpenAPI: [`docs/ads/openapi.yaml`](ads/openapi.yaml), served at `GET /openapi.json`. `GET /docs` loads that document.

---

## sample-resource

File: `sample-resource.toml` — see [`config/sample-resource.example.toml`](../config/sample-resource.example.toml)

### `[server]`

Standard server block.

### `[clearinghouse]`

| Field | Type | Description |
|-------|------|-------------|
| `jwks_cache_ttl_seconds` | u64 | JWKS cache TTL for passport/visa validation |

### `[[clearinghouse.trusted_issuers]]`

| Field | Type | Description |
|-------|------|-------------|
| `issuer` | URL | Expected JWT `iss` |
| `jwks_uri` | URL | JWKS document URL |

### `[duo_service]`

| Field | Type | Description |
|-------|------|-------------|
| `url` | URL | Base URL of duo-service for `/match` calls |

### `[[datasets]]`

| Field | Type | Description |
|-------|------|-------------|
| `id` | string | Dataset identifier in URL paths |
| `name`, `description` | string | Display metadata |
| `duo` | string[] | Required DUO codes for the dataset |
| `default_intended_use` | string[] | Default intended-use codes when header absent |

### `[ads]` (optional)

| Field | Type | Description |
|-------|------|-------------|
| `url` | URL | ADS base URL for `POST /ads/v1/introspect` |
| `api_key_env` | string | Env var for service API key (default: `ADS_DAC_API_KEY`) |

When configured, dataset handlers call ADS introspection before falling back to clearinghouse visa policy checks.

---

## ga4gh-infra all-in-one

File: `all-in-one.toml` — see [`config/all-in-one.example.toml`](../config/all-in-one.example.toml)

Nested sections mirror standalone configs:

- `[broker]` — full broker config
- `[visa_registry]`
- `[duo_service]`
- `[service_registry]`
- `[access_decision_service]`

Written by the installers: [`config/all-in-one.africa.toml.example`](../config/all-in-one.africa.toml.example) (SQLite, built-in demo identity provider, started with `--africa`). For an identity provider of your own without `--africa`: [`config/all-in-one.native.toml.example`](../config/all-in-one.native.toml.example). `{{CONFIG_DIR}}` stands for the absolute path of the configuration folder.

Environment template: [`config/env.native.example`](../config/env.native.example).

---

## Environment variables (development defaults)

| Variable | Used by | Dev default |
|----------|---------|-------------|
| `BROKER_COOKIE_SECRET` | broker | `dev-broker-cookie-secret` |
| `MOCK_IDP_CLIENT_SECRET` | broker → mock-idp | `mock-client-secret` |
| `REGISTRY_DATABASE_URL` | visa-registry | Postgres in Docker stack |
| `REGISTRY_BOOTSTRAP_API_KEY` | visa-registry, broker `[[visa_sources]]` | `dev-visa-api-key` |
| `SERVICE_REGISTRY_DATABASE_URL` | service-registry | Postgres in Docker stack |
| `SERVICE_REGISTRY_REGISTRATION_KEY` | service-registry | `dev-service-registry-key` |
| `ADS_DATABASE_URL` | access-decision-service | Postgres in Docker stack |
| `ADS_DAC_API_KEY` | access-decision-service, broker `[ads]` | `dev-ads-api-key` |

Override via `REGISTRY__` prefix for visa-registry config (double underscore nesting).

See [deployment-scenarios.md](deployment-scenarios.md) for production guidance on `external_url` vs internal Docker hostnames.
