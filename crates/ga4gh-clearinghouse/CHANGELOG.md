# Changelog

All notable changes to `ga4gh-clearinghouse` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `JwksCache::verify_unrevoked`: `verify_and_decode` plus the issuer's Passport revocation list. Fails closed when the list cannot be read.
- UserInfo Visa fetch when `ga4gh_passport_v1` is empty (ADR-006): OIDC discovery of trusted Passport `iss` only, Bearer forward, SHA-256(token) cache until `exp` (max 1024), fail closed. `extract_visas` now takes `raw_passport_jwt`.
- Passport JWT revocation list (`passport_revocation_uri`, default `{jwks origin}/revoked-passports`).
- `peek_jti` helper for unverified JWT payloads.

## [0.1.0] - 2026-06-12

### Added

- Passport and Visa JWT validation with JWKS fetching and in-memory cache refresh.
- Policy engine with controlled-access, affiliation, and combinator checks (`All` / `Any`).
- Optional `axum` feature providing an `ExtractedPassport` request extractor.

[Unreleased]: https://github.com/SynapticFour/ga4gh-infra/compare/ga4gh-clearinghouse-v0.1.0...HEAD
[0.1.0]: https://github.com/SynapticFour/ga4gh-infra/releases/tag/ga4gh-clearinghouse-v0.1.0
