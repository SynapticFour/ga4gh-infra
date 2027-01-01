# Changelog (workspace)

Identity-plane hardening for institute production. From `ga4gh-infra-v0.2.13` the crate `version` matches the stack tag, because service-info reports `CARGO_PKG_VERSION`. Releases through `0.2.12` kept application crates at `0.1.0`. **Do not install `ga4gh-infra-v0.1.0`.**

## [Unreleased]

## [ga4gh-infra-v0.2.20] - 2027-01-02

Image tags are `:0.2.20`. Crate `version` is `0.2.20`.

### Fixed

Found on 2027-01-01 by following the guides on an empty computer. CI now does it on Linux, macOS
and Windows on every pull request (`native-install.yml`).

- **The installation without Docker starts.** The guide piped the script into `sh`, where it
  stopped at its third line on Debian and Ubuntu; with bash it ended with an error after the
  installation; and the configuration it wrote asked for an identity provider on port 9000 that
  nothing started. It now writes the configuration with the built-in demo identity provider, and
  SQLite for everything.
- **Every installation gets its own secrets.** The file `env` held the same published words for
  everybody, was readable for all accounts of the computer, and did not export them. It now holds
  random ones, for the owner only.
- In the field configuration the broker looked for the visa keys at port 8081 and not 8181, and
  dropped every visa.
- `install.sh` no longer asks the GitHub API for the newest version (60 requests an hour for
  everybody behind one address).

### Security

- **The agreement registry registers a policy profile only with a key.** `POST /profiles` took
  one from anybody who reached the service, and could replace an existing one, which changes what
  `/compatibility-check` answers. It now wants `X-API-Key` with the value of
  `AGREEMENT_REGISTRATION_KEY`, and is closed (403) while that is not set. Nothing in this
  repository registers profiles that way, and in the Compose files the port listens on this
  computer only.

## [ga4gh-infra-v0.2.19] - 2026-12-30

Image tags are `:0.2.19`. Crate `version` is `0.2.19`.

### Fixed

- **The crates say the release they are.** `ga4gh-infra-v0.2.18` and the first cut of
  `ga4gh-infra-v0.2.19` both shipped crates at `0.2.17`. Every service answers
  `CARGO_PKG_VERSION` in its GA4GH `service-info`, so the published `:0.2.18` images
  have been telling callers `0.2.17` since 2026-12-27, against this repository's own
  promise that from `0.2.13` the crate version matches the stack tag. All sixteen
  crates are now `0.2.19`, and `scripts/check-crate-version-matches-tag.sh` refuses a
  tag that disagrees -- and, with no tag to compare against, still refuses crates that
  disagree with each other, since "nothing to compare, so pass" is how this survived
  two releases.

## [0.2.18] - 2026-12-26

### Added
- **Show a reviewer what this committee decided here before.** A queue row names how
  often this dataset was approved and how often refused, says so when it is the first
  request for it, and marks a dataset the committee has split on. A reviewer deciding
  the same question for the fourth time should not have to remember the first three.
- **An escalation leaves a trail.** `dac_escalate` writes a `RequestEscalated` audit
  event; it was the one state change in the queue that left no record. Writing it also
  turned up that `event_type_str` returned `"unknown"` for an unmapped type, which was
  then stored under a name `parse_event_type` refuses -- an event written and
  unreadable. It is fallible now, and a test round-trips every type through the store.

### Changed
- **The admin UI is the same dark as everything else.** Its palette was its own; it is
  the console theme the other interfaces use, with Instrument Sans and JetBrains Mono
  served locally and a `:focus-visible` style, of which there had been none at all.
  The weakest text pair went from 4.68:1 to 5.24:1.

### Fixed
- **The reason is asked for in the field, not in a dialog.** Approving or refusing with
  an empty reason raised a browser `alert()`; it is an inline note on the row now. The
  no-script form also submitted the literal reason "approved via form" -- a sentence no
  reviewer wrote, recorded as if they had.

- **The DAC queue names the DUO codes a project lacks.** A request that only lacked a modifier was shown as "Incompatible — score 100/100". It now reads "For the committee — missing: NPU". If the purpose itself is not permitted, the queue says that and names the codes.

- **Breaking: ADS refuses access requests it cannot pass on** (#75). `POST /access-requests` answers 400 and stores nothing in three cases: `justification` is missing or shorter than 40 characters (it was optional before); the project has no DUO codes; or the project does not satisfy a DUO permission of the dataset, such as `HMB`. The message says what is missing. A request that only lacks a modifier, such as `NPU` or `IRB`, is stored as pending for the committee, as before. **Check before upgrading** that your clients send a justification and that projects carry their DUO codes.

- **A node can run its own ADS.** `config/ads.node.example.toml` and `docker/docker-compose.node-ads.example.yml` deploy the Access Decision Service by itself on SQLite -- no Postgres, no broker, no admin-ui -- for an institute that holds its own data and wants the decisions about it to be its own. Measured at 23 MB resident. `tests/node_profile.rs` loads the example file the documentation points at, so a drifted example fails in CI rather than at the institute. Signed visas stay unavailable without a `[visa_registry]`, and the profile says so instead of failing obscurely. See docs/deployment-scenarios.md.
- **A deliberately absent feature no longer looks like a fault.** `AdsError::NotConfigured` answers **501 Not Implemented** and says what is missing, where `Config` answered 500 with "an internal error occurred". Signed visas on a node with no `[visa_registry]` were the case that found this: the profile documents them as unavailable, and the service now says so instead of sending the operator to look for a broken server.

- Pin Ferrum v0.5.7 (`9fde0000`).

- Pin Ferrum v0.5.6 (`6d32cd11`).

- **Pins: Ferrum v0.5.1, HelixTest v0.2.2** in `VERSIONS.lock`. Ferrum v0.5.1 fixes its built-in RS256/ES256 Passport check and filters the DRS object list by access rules. HelixTest v0.2.2 seeds the edge fixture on Ferrum's `/api/v1/drs` path.

## [ga4gh-infra-v0.2.17] - 2026-12-18

Image tags are `:0.2.17`. Crate `version` is `0.2.17`. Security release: upgrade from every earlier tag, and read the entries marked **Breaking** and **Check before upgrading** first.

- **Security: ADS introspection could open datasets that were never granted.** Without `dataset_id` in the request, a grant for a dataset without `external_id` answered `active: true` for every resource, and a grant with one matched as a substring (`ds1` also opened `ds10`). `sample-resource` asks that way. Now `resource` must be the dataset UUID, its `external_id`, or an id below it after `:` or `/`. Requests that send `dataset_id` behave as before. Upgrade ADS if any resource service calls `/introspect` without `dataset_id`. See [docs/ads/integration.md](docs/ads/integration.md#passports).
- **Security: ADS and admin-ui honour revoked Passports.** Both checked signature and expiry only. ADS `/introspect` now answers `active: false`, Bearer routes answer 401, and admin-ui refuses the sign-in. `JwksCache::verify_unrevoked` is new in `ga4gh-clearinghouse`.
- **Security: no service starts with published secrets.** Outside development, broker, visa-registry, ADS, service-registry, admin-ui, and sample-resource refuse documented development values and unfilled placeholders. Before, only two broker and admin-ui values were checked, and admin-ui started with the session secret from its own template, which let anyone sign an admin session. Broker and visa-registry refuse the signing keys from the git history everywhere.
- **Changing a bootstrap API key now rotates it** (visa-registry, ADS). The new value was ignored and the old key stayed valid. **Check before upgrading** that the configured value is the one your clients use. See [docs/key-rotation.md](docs/key-rotation.md#api-keys).
- **Breaking: a config without `environment` counts as `prod`**, not `dev`. `GA4GH_ALLOW_DEV_SECRETS` needs `1`, `true`, or `yes`; any value, even `0`, used to enable it.
- **Example configs verify visas before embedding** (`verify_embedded_visas = true` with the registry JWKS). The built-in default stays off. The broker waits for a JWKS that is not up yet, reads it again when a visa names an unknown key, and logs dropped visas.
- **Dev Compose ports listen on `127.0.0.1` only.** The stack has public secrets and a mock IdP that signs everyone in as admin.
- **`checks.yml`** runs fmt, clippy, and the workspace tests on pull requests and `main`.
- `ecdsa` 0.17.1 replaces the yanked 0.17.0. Its P-521 bug did not affect this workspace.
- **Security, breaking with several IdPs: subjects are scoped to their IdP.** The same `sub` from a second IdP was the same researcher, with the same visas, and that IdP could name admins. `[[upstream_idps]]` gains `subject_prefix` and `trust_groups`; with more than one entry the broker starts only if at most one has no prefix. Nothing changes with a single IdP. See [docs/idp-integration.md](docs/idp-integration.md#several-idps) and ADR-008.
- **Each visa is in the Passport once.** With a visa registry and ADS configured (the default stack) every visa was embedded twice.
- **Ferrum v0.5.0** (`32515ba6`) in `VERSIONS.lock`. Companion pin only.
- **Suite 2026.12 pins, updated 16 December 2026.** `VERSIONS.lock` names Ferrum v0.4.1 (`dfadea35`) and HelixTest v0.2.1 (`a40d150`). Companion pins only; nothing here builds against them.

## [ga4gh-infra-v0.2.16] - 2026-12-14

Image tags are `:0.2.16`. Crate `version` is `0.2.16`.

- **Broker single sign-on.** `/login` and `/login/{idp}` forward `prompt=none` (silent sign-in) and `prompt=login` (force the form); other values answer 400. After `prompt=none` without an upstream session, the callback returns the browser to `return_url` with `error=login_required` instead of an error page, only when the RP session cookie and state match. New `GET /logout` sends the browser to the upstream `end_session_endpoint` (from discovery) with `client_id`, `post_logout_redirect_uri` and an optional `id_token_hint`. See [docs/idp-integration.md](docs/idp-integration.md#single-sign-on-and-logout).
- **admin-ui in German and French.** `?lang=`, the `admin_lang` cookie or `Accept-Language` pick English, German or French; links in the sidebar and on the sign-in page switch. A response layer translates the rendered HTML from one catalog; a test fails when a template text has no entry.
- **admin-ui single sign-on.** With `silent_sso` (default on) `/login` first tries a silent sign-in at the broker; sign-out also ends the IdP session through `/logout`. See [docs/admin-ui/configuration.md](docs/admin-ui/configuration.md).

## [ga4gh-infra-v0.2.15] - 2026-12-10

Image tags are `:0.2.15`. Crate `version` is `0.2.15`. `0.2.14` is not retagged. Its Docker Release did not publish images: the access decision service and the all-in-one image compile `docs/ads/openapi.yaml`, and those Dockerfiles did not copy `docs/`.

- The access decision service image and the all-in-one image copy `docs/ads` before `cargo build`, so `GET /openapi.json` can embed that document.

## [ga4gh-infra-v0.2.14] - 2026-12-10

Image tags are `:0.2.14`. Crate `version` is `0.2.14`, so `/service-info` reports the same number as the image.

### Security

- `serde_json` 1.0.157. Closes RUSTSEC-2026-0649 (RawValue taken from a Map skipped JSON validation), RUSTSEC-2026-0650 (nested RawValue could overflow the stack), and RUSTSEC-2026-0659 (a bool map key could produce a non-UTF-8 error).

### Added

- **OpenAPI document and Swagger UI.** Each public service answers `GET /openapi.json` with OpenAPI 3 JSON and `GET /docs` with a small page that loads that document. The access decision service serves `docs/ads/openapi.yaml`. The broker, visa registry, service registry, DUO service, agreement registry, and sample resource document the routes their routers register, including `/service-info`. These documents describe the HTTP interface.

## [ga4gh-infra-v0.2.13] - 2026-12-06

Image tags are `:0.2.13`. Crate `version` is `0.2.13`, so `/service-info` reports the same number as the image. Create the git tag only after `make verify-release` is green on the release commit.

### Changed

- **Service-info version matches the image.** Through `0.2.12` the images were tagged `0.2.12` while every crate stayed `0.1.0`, and the broker's service-info field therefore said `0.1.0`. The crate versions now follow the stack tag.

## [ga4gh-infra-v0.2.12] - 2026-11-29

Image tags are `:0.2.12`. Crate `version` stays `0.1.0`. Create the git tag only after `make verify-release` is green on the release commit. No API or config change; pairs with Ferrum v0.3.16.

### Security

- **No authorization codes in broker logs (aai-broker, #45).** The login callback span recorded the full query, so every `passport.issued` line carried the authorization code and CSRF state; the login spans carried nonce and PKCE challenge. The query is no longer recorded; the callback keeps only `idp_error` (true/false).

### Changed

- **A rejected login callback logs why (aai-broker, #45).** Besides the 401 `Authentication failed`, the broker now logs `login callback rejected` with `reason` = `idp_error_or_missing_code`, `login_session_missing` or `csrf_state_mismatch`.

## [ga4gh-infra-v0.2.11] - 2026-11-28

Image tags are `:0.2.11`. Crate `version` stays `0.1.0`. Create the git tag only after `make verify-release` is green on the release commit. Pair with Ferrum v0.3.15 (ADR-037).

### Security

- **UserInfo 401 now means "token not known" (aai-broker, ADR-007).** `GET /userinfo` answers 401 for a revoked Passport `jti` in both modes (embed mode used to answer 200 with the embedded Visas). With `embed_visas = true`, a Passport without Visas gets 200 and an empty `ga4gh_passport_v1` instead of 401, so consumers can treat 401 as a rejection (Ferrum TD-17). `embed_visas = false` behaviour is unchanged: a missing document is still 401.

## [ga4gh-infra-v0.2.10] - 2026-11-27

Image tags are `:0.2.10`. Crate `version` stays `0.1.0`. Create the git tag only after `make verify-release` is green on the release commit.

### Security

- **Revoking a grant now removes its visa** (access-decision-service). Before, `POST /grants/{id}/revoke` only marked the grant in the ADS store, while the `ControlledAccessGrants` visa stayed active in visa-registry. Passport consumers that read UserInfo visas (Ferrum since ADR-034) kept granting access. Revoke now syncs the researcher's visas with the registry (`DELETE /visas/{jti}`, so the jti also lands in `/revoked-jtis`) and returns HTTP 500 if that fails. `GET /ads/v1/researchers/{id}/signed-visas` runs the same sync: it creates only missing visas (no more duplicates per call) and deletes ADS-issued `ControlledAccessGrants` visas that no active grant backs. Visas from other sources are not touched. Consumers that cache visas until token `exp` still see the old visa until then.
- `url` 2.5.8 → 2.5.9 (RUSTSEC-2026-0592, stack overflow in `Url::origin()` on nested `blob:` URLs). Lockfile only.

### Images

- **GHCR images for `linux/amd64` and `linux/arm64`** — `docker-release.yml` builds each architecture natively (arm64 on `ubuntu-24.04-arm`), pushes by digest and joins both under the release tags. Applies from the next release tag; tags already published stay amd64-only.

## [ga4gh-infra-v0.2.9] - 2026-11-20

Image tags are `:0.2.9`. Crate `version` stays `0.1.0`. Create the git tag only after `make verify-release` is green on the release commit.

### Security

- Toolchain Rust 1.100.0 (was 1.91.1), builder images `rust:1.100.0-bookworm`. sqlx 0.9 (`runtime-tokio` + `tls-rustls-ring-webpki`, same TLS stack as before) with libsqlite3-sys 0.40 (fixes RUSTSEC-2026-0459). Dynamic SQL in access-decision-service (constant column lists plus generated `$n`/`?` placeholders) is marked with `sqlx::AssertSqlSafe`; values stay bound.
- `jsonwebtoken` 12 and `rsa` 0.10 for JWT signing and verification (fixes the `crypto-bigint` timing advisories; RUSTSEC-2023-0071, Marvin, no longer reaches JWT handling). `rsa` 0.9 remains only via `openidconnect` 4 in aai-broker (OIDC client, signature verification, no RSA decryption); RUSTSEC-2023-0071 stays ignored for that path. Lockfile updates within semver: rustls 0.23.46, rustls-webpki, webpki-roots, quinn-proto, quinn-udp. All crates declare `rust-version`. Deterministic test keys use `rand_chacha` 0.10; the CLI key generator uses the OS RNG directly. Empty HMAC secrets in admin-ui now fail closed.
- Integration tests: `testcontainers` 0.27 / `testcontainers-modules` 0.15 (uses astral-tokio-tar; `tokio-tar` and its GHSA-j5gw-2vrg-8fgx are gone). Dev-dependency only.

## [ga4gh-infra-v0.2.8] - 2026-10-13

Image tags are `:0.2.8`. Crate `version` stays `0.1.0`. **Do not create the git tag until `make verify-release` is green on the release commit.** Published tag `ga4gh-infra-v0.2.7` peels to `c2bc16c` (passport size only) and must **not** be moved.

### Clearinghouse UserInfo Visas (ADR-006)

- **`ga4gh-clearinghouse` UserInfo Visas** — when `ga4gh_passport_v1` is empty after Passport validation, fetch Visas from OIDC discovery of the trusted Passport `iss` only (issuer match, scheme match), forward Bearer, cache by SHA-256(token) until `exp` (max 1024). Fail closed on errors/timeouts/401. ADR-006 (Ferrum ADR-034 rules). `extract_visas(passport, raw_jwt)` now requires the raw Bearer.
- **sample-resource** — passes Bearer into `extract_visas` (works with `embed_visas = false`).
- **Consumer matrix** — **admin-ui** supported (identity claims). **ADS** / **duo-service** N/A (not Passport Clearinghouses). **ga4gh-clearinghouse** / **sample-resource** **supported** with `embed_visas = false` in this tag.
- **cargo-audit:** `quinn-proto` 0.11.16 → 0.11.18 (RUSTSEC-2026-0338 … 0342).

**Runner minutes (public repo, rough):** push/PR → secret-scan + dependency-review ≈ **2–4**. Before tag: `workflow_dispatch` `ci.yml` ≈ **40–90**. Tag `ga4gh-infra-v0.2.8` → `docker-release.yml` ≈ **20–40** + `release-binaries.yml` ≈ **15–40**. Total if you run full product CI then tag: about **75–170** minutes.

**Owner manual checks before/after tag:** `make verify-release` on the tip; confirm `git rev-parse ga4gh-infra-v0.2.7^{}` still `c2bc16c`; after images publish, smoke `embed_visas=false` login → sample-resource controlled-access with small Authorization; broker restart → UserInfo 401 until re-login; admin-ui still opens; ADS/duo unchanged.

**s4-showcase (after `0.2.8` images exist):** pin suite/broker images to `:0.2.8` digests; set `[passport] embed_visas = false` in `deploy/ga4gh/broker.toml.tpl`; step Caddy `:443` `max_header_size` from **64KB → 16KB** (and update `check.sh` / `render-config.sh` assertions); re-login after broker restart; Ferrum already has ADR-034 on `v0.3.5`.

## [ga4gh-infra-v0.2.7] - 2026-10-12

Image tags are `:0.2.7`. Crate `version` stays `0.1.0`. Git tag peels to `c2bc16c` (Docker Release + Release Binaries already published). **Do not move this tag.**

### Passport size (ADR-005)

- **`[passport] embed_visas`** — default **`true`**. When **`false`**, empty `ga4gh_passport_v1` + Visas from `GET /userinfo`. ADR-005. See [docs/PASSPORT-SIZE.md](docs/PASSPORT-SIZE.md).
- **In-memory Visa document store bounds** — TTL = Passport `exp`; max **10 000** live entries; max **64 MiB** total Visa JWT bytes. Insert over limit fails closed at mint. Broker **restart** empties the store; `/userinfo` then returns **401** until re-login.
- **Consumer matrix at this tag** — **admin-ui** supported. **ADS** / **duo-service** N/A. **ga4gh-clearinghouse** / **sample-resource** **not** supported with `embed_visas = false` (no UserInfo fetch until `v0.2.8`).

## [aai-broker-v0.2.5] - 2026-10-11

Image tag `:0.2.5` (crate tag `aai-broker-v0.2.5`). Crate `version` stays `0.1.0`.

- **BFF authorization code flow:** `response_mode=query` with PKCE S256, client `state`/`nonce`, one-time `/oauth/token` exchange, and exact `redirect_uri` match. Optional `login_hint` forwarded to Keycloak.

## [ga4gh-infra-v0.2.4] - 2026-10-03

Image tags are `:0.2.4`. Crate `version` stays `0.1.0`. The git tag is not created in this commit.

- **Upstream TLS** — optional `tls.extra_ca_bundle` adds a PEM CA to the broker's bundled webpki roots for OIDC discovery, token exchange, userinfo, and JWKS. Unset is unchanged. `SSL_CERT_FILE` is not read. ADR-003.
- **Service registry liveness** — `GET /services` returns the server `updatedAt` and a `stale` flag. `stale_after_seconds` unset means nothing is stale. Set it to at least twice a registrant's heartbeat. Rows are not deleted. `?type=` matches `type.artifact`. `POST` stays an upsert. `DELETE` stays key-authenticated.
- **Passport token claims** — `[token_claims]` stays off. On, the flat claim (default `groups`, default visa type `AffiliationAndRole`) comes only from RS256-checked visas, and upstream ID token groups are not copied. One audience is a string `aud` shared by every resource server that accepts it. `verify_embedded_visas` can drop unchecked visas before embedding and stays off. ADR-004.
- **Docs** — Passport `audit=true` JSON is implemented. SQLite Compose does not use Postgres for service-registry. Keycloak `sub` mapping, the three-service sqlite set, and that audit rows are not a hash chain.
- **Field board** — Africa and ARM docs name the same board as Ferrum ADR-026: Raspberry Pi 5, 8 GB, 64-bit. The `armv7` binary stays a compile target, not that board.
- **cargo-audit:** `h2` 0.4.19 (RUSTSEC-2026-0258), `event-listener` 5.4.2 (RUSTSEC-2026-0221), `rustls` 0.23.45 (RUSTSEC-2026-0285). `rustls-pemfile` unmaintained (RUSTSEC-2025-0134) is transitive via bollard → testcontainers (dev/integration only); ignored like tokio-tar.
- **CI** — push to `main` and pull requests run secret scan and dependency review. Product CI is `workflow_dispatch`. `make verify-release` is the local gate before `ga4gh-infra-v*`.
- HelixTest pin **v0.1.3** (suite tag; SHA in `VERSIONS.lock`). Helix is the VERIFY brand around that CLI (not a third SKU). Helm chart labelled **SKETCH**.
- Historical `docker/secrets/*.pem` remain in git objects. **History rewrite is not planned** (accepted residual risk, 2026-08-17). `make prepare-secrets` per clone; never reuse old PEMs.
- **Release Binaries:** install the 1.91.1 target (not `@stable` vs `rust-toolchain.toml`), cross-compile Intel macOS on `macos-latest`, and allow `workflow_dispatch` to attach assets to an existing `ga4gh-infra-v*` tag.
- **`make prove`** — workspace tests without Docker (same command as CI unit tests). Live stack remains `make up`.
- **CI:** `cargo-audit` uses rustc stable so the auditor can compile; product crates stay on 1.91.1. Dev PEMs are mode 644 so visa-registry can read Compose bind-mounts (uid 1000).

## [ga4gh-infra-v0.2.3] - 2026-08-15

- **Stack Docker Release publishes every Compose service.** Tag `ga4gh-infra-v0.2.3` pushes broker, visa-registry, duo, service-registry, ADS, agreement-registry, admin-ui, sample-resource, mock-idp, register-tools, and all-in-one as `:0.2.3`. `v0.2.2` on origin only pushed all-in-one.
- **Dev PEMs are no longer in git.** `make prepare-secrets` generates PKCS#8 keys under `docker/secrets/` (gitignored). Keys that were previously committed are public; do not reuse them.

## [ga4gh-infra-v0.2.2] - 2026-08-15

- Docker Release vendors `docker/vendor` before `build-push` (`COPY docker/vendor` requires it; the tree is gitignored).

## [ga4gh-infra-v0.2.1] - 2026-08-15

Git tag on origin (changelog freeze of identity-plane work). Superseded by `ga4gh-infra-v0.2.2` for Docker Release.

### Security

- Allowlist `return_url`; reject open HTTPS redirects outside development.
- DAC operators are an explicit group allowlist; ADS enforces `dac_group`.
- Mock IdP issues no groups unless `MOCK_IDP_GROUPS` is set.
- Embedded Africa mock IdP requires `allow_insecure_demo` and development.
- Installers verify SHA-256 and refuse `v0.1.0` / unsigned assets.
- Visa-registry `GET /revoked-jtis`; broker `GET /revoked-passports` + `POST /revoke-passports`.
- HMAC-SHA256 API-key hashes when `GA4GH_API_KEY_PEPPER` is set (legacy SHA-256 still verified).
- Multi-key JWKS via `signing.previous_key_pems`.
- In-process login/callback rate limit; security headers on all HTTP services.
- Structured audit events (`audit=true`) on Passport issue, visa create/revoke, DAC actions.
- Documented bootstrap secrets rejected outside development.
- Passport JWTs verified; visa subjects bound; visa API keys required (Rust audit close-out).
- Identity-plane threat model addendum for Ferrum co-deploy.
