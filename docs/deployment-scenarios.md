# Deployment scenarios

How to run `ga4gh-infra` in common environments.

## Single desktop / demo (all-in-one + SQLite)

**Goal:** One binary, minimal dependencies, local testing.

**Approach:**

1. Install via [`GETTING-STARTED.md`](GETTING-STARTED.md) native path, or build from source:
   ```bash
   cargo build --release -p ga4gh-infra-cli
   ```
2. Use [`config/all-in-one.native.toml.example`](../config/all-in-one.native.toml.example) with SQLite for visa-registry.
3. Generate keys: `ga4gh-infra keygen --output-dir ~/.config/ga4gh-infra/secrets`
4. Run: `ga4gh-infra all-in-one --config ~/.config/ga4gh-infra/all-in-one.toml`

Optionally add an `[admin_ui]` section to the all-in-one TOML to co-start the dashboard on port **8095** — see [admin-ui/configuration.md](admin-ui/configuration.md).

**Field board:** Raspberry Pi 5, 8 GB, 64-bit OS (Ferrum ADR-026). Prebuilt `aarch64` binaries: [GETTING-STARTED.md](GETTING-STARTED.md). The `armv7` binary is a compile target for older 32-bit boards and is not the field board.

**Limitations:** Service-registry still needs PostgreSQL unless you use Docker `just up-sqlite` instead. Not suitable for multi-user production load on SQLite.

---

## Single institute production (Docker Compose + PostgreSQL)

**Goal:** Separate services, production-like persistence, institute IdP integration.

**Full guide:** [production-deployment.md](production-deployment.md) — TLS, Keycloak, secrets, Postgres backups, URL matrix, go-live checklist.

**Approach:**

1. Copy and edit configs under `config/` or `docker/config/`.
2. Set real `external_url` values (public HTTPS URLs).
3. Mount production PEM keys; never use `docker/secrets/` keys.
4. Pin image versions in [`docker/.env.example`](../docker/.env.example):
   ```env
   GA4GH_IMAGE_PREFIX=ghcr.io/synapticfour
   AAI_BROKER_VERSION=0.3.0
   VISA_REGISTRY_VERSION=0.1.5
   ```
5. Start: `just up` or `docker compose -f docker/docker-compose.yml --env-file docker/.env.example up -d`
6. **Admin UI:** available at `http://localhost:8095` when the `admin-ui` compose service is running (included by default).
7. Put **TLS termination** in front (nginx, Caddy, Traefik) — see [`docker/reverse-proxy/`](../docker/reverse-proxy/) and [production-deployment.md](production-deployment.md).
8. Set `read_only = true` on public service-registry; register services from an internal network only.

**Database:** Run PostgreSQL with backups; visa-registry and service-registry use separate databases (see `docker/postgres/init.sql`).

**IdP:** Configure `[[upstream_idps]]` with your institute OIDC metadata (Keycloak, Entra ID, ELIXIR AAI, etc.) — see [limitations.md](limitations.md) for SAML.

---

## Lighter local / edge (Docker + SQLite visas)

**Goal:** Avoid Postgres for visa storage; still use Compose for full multi-container demo.

```bash
just up-sqlite
```

Visa-registry persists to a Docker volume; service-registry still uses the Compose Postgres service. **Admin-ui** is exposed on host port **8195** (maps to container 8095).

---

## One node, its own decisions (ADS alone + SQLite)

**Goal:** An institute holds its own data and wants the access decisions about
it to be its own, without running the rest of the stack.

```bash
cp config/ads.node.example.toml config/ads.node.toml   # edit the marked lines
export ADS_DAC_API_KEY=...        # the key the resource server presents
export GA4GH_API_KEY_PEPPER=...   # keep this value for the life of the node
docker compose -f docker/docker-compose.node-ads.example.yml up -d
```

This is the ADS by itself: no Postgres, no broker, no admin-ui. State is one
SQLite file under `/data`, the volume the image declares. Measured on a 1 vCPU
node: **23 MB resident**, 152 KB of database after migration -- small enough to
sit beside a resource server rather than needing a machine of its own.

The node answers `POST /ads/v1/introspect`, which is what a resource server asks
before it hands out data. The service key goes in the **`X-API-Key`** header; an
`Authorization: Bearer` there is read as a researcher's token, not as a service
key. `dataset_id` in that request is a **UUID** -- the id the ADS assigned -- so a
resource server that sends a human-readable dataset name gets a validation error
rather than a decision, and it keeps its own audit trail of the DAC's
decisions. The federation is in who answers that question, not in who stores the
reads: a node running this profile decides about its data itself, and the hub
learns the outcome rather than making it.

**What this profile deliberately does not do:**

| | |
|---|---|
| Issue signed visas | `[visa_registry]` is left out, so `GET /researchers/:id/signed-visas` answers **501 Not Implemented** with "visa_registry integration is not configured". A node that only answers introspection does not need one; add the section when it should mint visas other services will trust. |
| Trust any broker by default | `[[oidc.trusted_brokers]]` has no default. With none configured every introspection answers inactive -- safe, and useless. Name the brokers whose passports this node accepts. |
| Run a DAC interface | Decisions arrive over the API. Pair it with admin-ui from the full stack if the committee wants a browser. |

**Back up the volume.** It holds every grant this node has issued; losing it
loses the record of who was allowed what, and the node restarts with an empty
catalogue. Keep `GA4GH_API_KEY_PEPPER` stable too: a new pepper invalidates
every stored API key, and the node then refuses the resource server it was built
for.

`config/ads.node.example.toml` is loaded by
`crates/access-decision-service/tests/node_profile.rs`, so the example in this
repository is the one that is tested to start, migrate and answer.

---

## Multi-institute federation (future)

**Goal:** Multiple institutes, shared or federated visa sources, researcher home-org brokering.

**Today:** Each institute typically runs its own broker + visa-registry. Visa sources can point to remote registries via `[[visa_sources]]`. There is **no** built-in WAYF UI or central passport issuer.

**Future work (not implemented):**

- Institute picker / IdP discovery UX
- Federated trust policies between brokers
- Shared clearinghouse trust configuration across resource services

Document operational patterns here as they emerge; see [roadmap.md](roadmap.md) Phase 11+.

---

## URL matrix (Docker vs JWT claims)

| Context | Example |
|---------|---------|
| Browser / JWT `iss` | `https://aai.example.org` |
| Admin UI (browser) | `https://admin.example.org` → proxies to admin-ui:8095 |
| Host e2e tests | `http://localhost:8080` (broker), `http://localhost:8095` (admin-ui) |
| Container-to-container | `http://aai-broker:8080`, `http://visa-registry:8081` |
| Mock IdP in browser | Rewrite `mock-idp:9000` → `localhost:9000` on host |

Mismatch between `external_url` and what clients use breaks JWT validation in clearinghouse.

---

## ARM / Raspberry Pi deployment

| Method | Notes |
|--------|-------|
| Native binary | `install.sh` on the field board: Raspberry Pi OS 64-bit or Ubuntu 24.04 ARM64 |
| Docker | `linux/arm64` image for that board (see [docker/README.md](../docker/README.md)) |
| Source build | `cargo build --release -p ga4gh-infra-cli` on the Pi (slow) |

Release binaries: `aarch64-unknown-linux-gnu`, `armv7-unknown-linux-gnueabihf` ([versioning.md](versioning.md)).
