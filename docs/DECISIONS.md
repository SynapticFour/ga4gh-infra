# Engineering Decisions (ADR-lite)

Track important architectural and operational decisions for ga4gh-infra.

## Template

### YYYY-MM-DD - Decision title

- **Context:** Why this decision was needed.
- **Decision:** What was chosen.
- **Consequences:** Trade-offs, risks, and follow-up actions.

---

### 2026-06-12 - ADR-001: Africa-Mode for resource-constrained identity plane

- **Status:** Accepted
- **Context:** Ferrum's Africa/Laptop Mode covers the data plane (SQLite, local storage, offline DRS/Beacon). ga4gh-infra had ARM binaries but still required PostgreSQL for service-registry, blocking true zero-dependency edge auth stacks.
- **Decision:** Add `[africa]` profile to all-in-one config: SQLite for visa-registry, service-registry, and ADS; optional embedded mock-idp; co-deploy port block 8180–8190; `ga4gh-infra all-in-one --africa` and `GA4GH_OFFLINE=1` shortcut.
- **Consequences:** Single-process auth stack runs on Pi-class hardware without Postgres. Service-registry `list_types` deduplicates in application code for SQLite/Postgres parity. Not a substitute for production multi-user IdP integration.
- **Alternatives considered:** Require Postgres even on Pi (rejected: operational burden); fold auth into Ferrum (rejected: see ADR-002).

---

### 2026-06-12 - ADR-002: Identity/access plane boundary with Ferrum co-deploy

- **Status:** Accepted
- **Context:** Ferrum shipped built-in Passport broker and visa tables, overlapping ga4gh-infra's broker, visa-registry, DUO, and ADS. Operators needed both stacks on one host without port or auth conflicts.
- **Decision:** ga4gh-infra owns **identity and access** (AAI broker, visa-registry, DUO, ADS, service-registry, clearinghouse library). Ferrum owns **data and compute** (DRS, WES, TES, TRS, Beacon, htsget, Crypt4GH, Africa genomics features). Co-deploy uses port block 8180–8190; Ferrum stays on 8080. Ferrum registers data services in ga4gh-infra service-registry; Ferrum validates Passports via clearinghouse when `auth.mode = external`.
- **Consequences:** Both stacks remain independently deployable. Co-deploy requires documented port matrix and monorepo Docker build for Ferrum (`Ferrum/deploy/Dockerfile.gateway-monorepo`). agreement-registry HTTP service remains future work; opaque DTA refs to Ferrum are extension points only.
- **Alternatives considered:** Merge broker into Ferrum gateway (rejected: blurs layers); shared Postgres for both (rejected: unnecessary coupling on edge).

---

### 2026-10-03 - ADR-003: Extra CA bundle for upstream OIDC

- **Status:** Accepted
- **Context:** The broker's reqwest client is built with `rustls-tls` and bundled webpki roots. It does not load the operating-system trust store and it does not read `SSL_CERT_FILE`. An on-prem IdP whose discovery and JWKS URLs are signed by a private CA fails TLS verification. Disabling verification, or switching the default to native roots, would change trust for every deployment.
- **Decision:** Optional `tls.extra_ca_bundle` is a PEM file of extra CA certificates added on top of the bundled webpki roots. Unset means webpki roots only. A set path that is missing, unreadable, or has no certificate fails startup. `SSL_CERT_FILE` stays unread. Visa-source and ADS HTTP clients are separate builders and are not changed.
- **Consequences:** An institute can trust one private CA for upstream OIDC discovery, token exchange, userinfo, and the JWKS fetch those calls make. Public IdPs keep the previous trust set. Operators must not point this at a bundle that replaces or disables the webpki roots.
- **Alternatives considered:** Honor `SSL_CERT_FILE` whenever it is set (rejected: ambient env would change trust); `danger_accept_invalid_certs` (rejected); rustls-native-certs as the default (rejected: changes the roots this binary already ships).

---

### 2026-12-17 - ADR-008: Subjects are scoped to their IdP

- **Status:** Accepted
- **Context:** `[[upstream_idps]]` accepts several IdPs, but the Passport `sub` was the bare upstream `sub`. OIDC makes `sub` unique per issuer only. On a running stack, the same `sub` from a second IdP received the first user's visas, and an admin group from the second IdP made its user an admin.
- **Decision:** Each IdP can set `subject_prefix`; the Passport `sub` is then `{prefix}:{sub}`. At most one IdP may leave it unset, otherwise startup is refused. The IdP without a prefix cannot sign in a subject that starts with another IdP's `{prefix}:`. `trust_groups` decides whether an IdP may assign groups and feed ADS permission mappings. It defaults to true for the only IdP and the one without a prefix.
- **Consequences:** Deployments with one IdP keep their subjects. A deployment with several IdPs and no prefixes stops starting until it names them, and the prefixed users become new researchers. One person at two IdPs is two researchers.
- **Alternatives considered:** Derive the namespace from `iss` for every deployment (rejected: changes every existing `sub`, and all stored visas and grants hang on it); prefix silently with the IdP name (rejected: changes identities without the operator deciding); warn only (rejected: the result is access to another person's data).

---

### 2026-11-28 - ADR-007: UserInfo 401 means "token not known", never "no Visas"

- **Status:** Accepted
- **Context:** With `embed_visas = true`, a user without Visas gets a Passport with an empty `ga4gh_passport_v1` and no stored document, so `GET /userinfo` answered 401. With `embed_visas = false`, 401 means the broker no longer knows the token (restart, eviction, revoke). A Passport consumer sees an empty list in both cases and could not tell the two 401s apart. Ferrum ADR-036 therefore treats a UserInfo 401 as "no Visas" and keeps identity-only access, which breaks fail closed after a broker restart. In embed mode, UserInfo also kept answering 200 for a revoked Passport.
- **Decision:** `GET /userinfo` answers 401 for a revoked Passport `jti` in both modes. In embed mode, an empty embedded list without a stored document answers 200 with an empty `ga4gh_passport_v1`: the token is complete without broker state. In `embed_visas = false` mode a missing document stays 401 (every login in that mode stores a document, an empty one for a user without Visas).
- **Consequences:** From this release, a UserInfo 401 from this broker means the token is invalid, unknown or revoked, so consumers may reject the request (Ferrum can drop the ADR-036 fallback for this case). ga4gh-clearinghouse needs no change: an empty list grants nothing, as the 401 did. Older brokers still answer 401 for users without Visas in embed mode.
- **Alternatives considered:** Omit `ga4gh_passport_v1` when `embed_visas = false` so consumers see the mode (rejected for now: `ga4gh-types::PassportClaims` requires the claim, so every consumer would have to change first); a new claim or header that names the mode (rejected: non-standard).

---

### 2026-10-12 - ADR-006: Clearinghouse UserInfo Visa fetch (empty `ga4gh_passport_v1`)

- **Status:** Accepted
- **Context:** ADR-005 lets the broker mint Passport-scoped access tokens with an empty `ga4gh_passport_v1` and deliver Visas from `GET /userinfo`. `ga4gh-clearinghouse` (and **sample-resource**) only read embedded Visas, so `embed_visas = false` denied every controlled-access check. Taking a UserInfo URL from token claims would be SSRF. Ferrum ADR-034 already defines the same consumer rules for external auth.
- **Decision:** When `extract_visas` sees an empty `passport.visa_jwts`, the clearinghouse GETs `userinfo_endpoint` from **OIDC discovery of the verified Passport `iss` only** (issuer string match, scheme match). Forward the same Bearer (`raw_passport_jwt`). Cache Visa JWT strings keyed by **SHA-256 of the raw token**, TTL bounded by token `exp`, max **1024** entries. Any discovery/HTTP/JSON/scheme error, timeout, or non-2xx (including broker restart → UserInfo 401) **fails closed** (`UserInfoFailed`). Embedded Visas keep the previous path. ADS and duo-service are not Passport Clearinghouses and do not call this path. admin-ui does not read `ga4gh_passport_v1`.
- **Consequences:** Operators can set `embed_visas = false` for in-repo sample-resource once images include this release. Callers must pass the raw Bearer into `extract_visas`. Cache memory is bounded; after broker restart, UserInfo 401 denies until re-login. No UserInfo URL is taken from JWT claims.
- **Alternatives considered:** Always require embedded Visas (rejected: fights ADR-005); follow `userinfo` from token claims (rejected: SSRF); unbounded cache (rejected); treat empty Visas as anonymous success (rejected: fail closed); leave sample-resource broken (rejected: blocks showcase header step-down).

---

### 2026-10-12 - ADR-005: Optional omission of embedded visas (UserInfo delivery)

- **Status:** Accepted
- **Context:** Showcase researcher Passports embed ~22 Visa JWTs (~28 KiB `Authorization`). Caddy’s shared `:443` `MaxHeaderBytes` had to rise to 64 KiB. GA4GH AAI defines a Passport-scoped access token whose `scope` includes `ga4gh_passport_v1` and requires Visas at the Broker UserInfo endpoint; Token Exchange is preferred for a self-contained Passport JWT. Today this broker puts Visas in the access token itself, so every resource call carries the full bundle.
- **Decision:** Add `[passport] embed_visas` (default **`true`**, unchanged bytes). When **`false`**, mint an empty `ga4gh_passport_v1` in the access token, store the selected Visa JWTs keyed by Passport `jti` until Passport `exp` (TTL bound), and return them from `GET /userinfo`. The in-memory store refuses inserts that would exceed **10 000** live documents or **64 MiB** total Visa bytes (fail closed at mint). Revoke drops those documents. A still-valid token whose document is missing (broker **restart**, eviction, or revoke) gets **401** from `/userinfo` — fail closed; re-authenticate. Flat-claim / `verify_embedded_visas` behaviour (ADR-004) is unchanged and applies to the selected Visa set either way.
- **Consequences:** Default keeps existing Clearinghouses working without UserInfo fetches. Operators who set `embed_visas = false` must use Clearinghouses that call `GET {issuer}/userinfo` after validating the access token (cache by token hash / `jti` until `exp`). In-repo consumers: see [PASSPORT-SIZE.md](PASSPORT-SIZE.md#consumer-matrix-embed_visas--false). Multi-replica brokers need a shared Visa-document store before enabling the flag in HA. This does not implement Token Exchange for a second self-contained Passport JWT.
- **Alternatives considered:** ES256 for Visa signatures (rejected as default: ~6 KiB savings, still large headers, every Clearinghouse must accept ES256); merging ControlledAccessGrants (rejected: Passport v1 uses one value per Visa); shortening showcase grants only (rejected: demo-only, not a broker fix); Token Exchange as the only path (deferred: larger consumer change); returning empty `ga4gh_passport_v1` on store miss (rejected: looks like success with no Visas; fail closed with 401 instead).

---

### 2026-10-03 - ADR-004: Optional flat claim from signature-checked visas

- **Status:** Accepted
- **Context:** The broker copies visa JWTs from a visa source into `ga4gh_passport_v1` without checking their signatures, and it does not read the visa `jku` header. `PassportClaims.aud` is one optional string. Resource servers such as Solum read a flat `groups` claim. Copying the upstream ID token's `groups` into that claim mixes the hospital IdP's vocabulary with the broker token. An array `aud` would not decode in Ferrum, which stores audience as `Option<String>`.
- **Decision:** `[token_claims]` stays off by default. Off means the passport bytes stay as they are today: `groups` comes from the verified upstream ID token, `aud` is omitted, and visa strings are embedded without a signature check. On, the flat claim (default name `groups`, default visa type `AffiliationAndRole`) is filled only from visa JWTs this broker fetched and checked as RS256 against `jwks_file` or `jwks_url`. `jku` is ignored. The broker does not fetch a JWKS URL carried by the visa. Upstream ID token groups are not copied into that claim while the feature is on. `sub`, `email`, and `name` stay. A visa that fails the check, including a `sub` that is not the passport subject, contributes nothing. A missing verifier leaves the flat claim empty. `audiences` is a list. Empty omits `aud`. Exactly one value is emitted as a string. More than one value refuses startup even when the feature is off. The audience is written only when `token_claims.enabled` is true. One audience is shared by every resource server that accepts it, so a token valid for one of them is valid for the others. `verify_embedded_visas` is a separate option, default off, and example configs leave it off. The same verifier can drop visas before they are embedded. When that option is off, the original strings are embedded. When it is on and there is no verifier, nothing is embedded. When the flat claim is on and embedding verification is off, the claim still uses checked visas and the embedded strings stay unchecked. Startup loads the verifier when either option is on, and a JWKS URL that is down fails startup. When both are off, that JWKS is not fetched.
- **Consequences:** Operators who want Solum to read broker `groups` turn the feature on and accept that every resource server configured with that one audience will accept the same token. Downstream services that trust an embedded visa still have to verify it themselves until `verify_embedded_visas` is turned on. Array `aud` waits on a later type change.
- **Alternatives considered:** Copy the upstream ID token groups whenever visa verification fails (rejected: fail closed); follow `jku` (rejected: the visa would choose its own key); emit an audience array now (rejected: current decoders store one string); turn embedding verification on by default (rejected: that changes passport bytes for every deployment).

---
