# Admin UI configuration

Configuration is a single TOML file passed via `--config` or `ADMIN_UI_CONFIG`.

## Example

```toml
listen_addr = "0.0.0.0:8095"
public_base_url = "http://localhost:8095"
broker_base_url = "http://localhost:8080"
ads_base_url = "http://localhost:8090"
ads_dac_api_key = "dev-ads-api-key"
duo_base_url = "http://localhost:8082"
visa_registry_base_url = "http://localhost:8081"
service_registry_base_url = "http://localhost:8083"
agreement_registry_base_url = "http://localhost:8086"
service_registry_registration_key = "dev-service-registry-key"
broker_config_path = "docker/config/broker.toml"
session_secret = "change-me-to-at-least-32-random-characters"
session_ttl_hours = 24
admin_claim = "groups"
admin_claim_value = "ga4gh-infra-admins"
```

Copy from `config/admin-ui.example.toml` for local development.

## Fields

| Field | Required | Description |
|-------|----------|-------------|
| `listen_addr` | yes | Socket address (e.g. `0.0.0.0:8095`) |
| `public_base_url` | yes | External URL of admin-ui (used in broker return URL and callback fetch) |
| `broker_base_url` | yes | AAI broker base URL for server-side calls (JWKS, health). In Docker use the internal service name (`http://aai-broker:8080`) |
| `broker_public_url` | no | Browser-facing broker URL for login redirects. Set to `http://localhost:8080` in Docker when `broker_base_url` is internal |
| `ads_base_url` | yes | Access Decision Service base URL |
| `ads_dac_api_key` | yes | DAC API key for server-side ADS calls |
| `duo_base_url` | yes | DUO service base URL (dataset form term picker) |
| `visa_registry_base_url` | yes | Visa registry base URL (health probe) |
| `service_registry_base_url` | yes | Service registry base URL (health probe) |
| `agreement_registry_base_url` | no | Agreement registry HTTP service (default `http://localhost:8086`) |
| `service_registry_registration_key` | no | API key for Admin service registry register/delete |
| `broker_config_path` | no | Broker config path hint on System page (default `docker/config/broker.toml`) |
| `signing_key_rotation_due` | no | Optional RFC 3339 date; dashboard warns Admin when within 30 days |
| `session_secret` | yes | HMAC secret for session cookie (min 32 chars) |
| `session_ttl_hours` | no | Session lifetime (default `24`) |
| `admin_claim` | no | OIDC claim for group list (default `groups`) |
| `admin_claim_value` | no | Group value for Admin role (default `ga4gh-infra-admins`) |
| `dac_operator_groups` | no | IdP groups allowed to operate the DAC queue (empty = admin only) |
| `environment` | no | `development` / `dev` / `prod` — documented bootstrap secrets are rejected outside development |
| `secure_cookies` | no | Override; defaults to true when `public_base_url` is `https://` |
| `static_dir` | no | Override path to static assets (default: crate `static/`) |
| `silent_sso` | no | Default `true`. `/login` first asks the broker for a silent sign-in (`prompt=none`); someone signed in at the IdP comes straight back signed in, everyone else sees the sign-in page. Sign-out also ends the IdP session through the broker `/logout`. Needs ga4gh-infra 0.2.16+ broker and the admin `…/login?sso=0&state=out` URL in the IdP client's post-logout redirect URIs. Set `false` for the old button-only flow. |

## Languages

The UI speaks English, German and French. The language comes from `?lang=en|de|fr` (also stored in the `admin_lang` cookie), then that cookie, then the browser's `Accept-Language`; anything else is English. The links at the bottom of the sidebar and on the sign-in page switch it. Templates stay English; a response layer translates the rendered HTML from `src/i18n_catalog.rs`, and a test fails when a template text has no entry. Data (names, IDs, DUO labels, JSON in `<code>`, `<pre>`, `<textarea>`) is not translated.

## Environment

When using the standalone binary:

```bash
export ADMIN_UI_CONFIG=/path/to/admin-ui.toml
admin-ui
```

Via combined CLI:

```bash
ga4gh-infra admin-ui --config config/admin-ui.example.toml
```

## Docker

Docker Compose mounts `docker/config/admin-ui.toml` at `/config/admin-ui.toml`. Override secrets (especially `session_secret` and `ads_dac_api_key`) for non-dev deployments.

## Security notes

- Use HTTPS in production; set `public_base_url` to the TLS URL so session cookies get the `Secure` flag.
- Rotate `session_secret` and `ads_dac_api_key` independently.
- List admin-ui's origin on the broker `allowed_return_url_origins`.
- The callback flow reads the access token from the URL **fragment** (not logged server-side by the broker redirect).
