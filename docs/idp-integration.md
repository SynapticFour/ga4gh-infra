# Institute identity provider wiring

The broker is an OIDC **Relying Party**. Researchers authenticate at your IdP; the broker mints GA4GH Passports. SAML-only IdPs need an OIDC front (Keycloak, Shibboleth OIDC plugin, Entra).

Production `external_url` must be the public HTTPS URL. Register `{external_url}/callback` as the redirect URI.

## Groups (required for admin-ui / DAC)

Admin-ui and DAC scoping use the Passport `groups` claim (configurable `admin_claim`). Map IdP groups into that claim.

| Role | Typical group |
|------|----------------|
| Platform admin | `ga4gh-infra-admins` (`admin_claim_value`) |
| DAC operator | values listed in admin-ui `dac_operator_groups` (must match ADS request `dac_group`) |

## Keycloak

Full broker TOML: [`config/broker.keycloak.example.toml`](../config/broker.keycloak.example.toml).

1. Create a confidential client `ga4gh-broker`, Standard flow on, Direct access grants off.
2. Valid redirect URI: `https://aai.example.org/callback`.
3. Client scopes: `openid`, `profile`, `email`.
4. **Groups mapper:** Client → Client scopes → dedicated mappers → *Group Membership* (or protocol mapper Token claim name `groups`, full path off). Without this, nobody is an admin or DAC operator.
5. Create groups `ga4gh-infra-admins` and your DAC group names; assign users.
6. Client secret → `MY_INSTITUTE_CLIENT_SECRET`.
7. Issuer must match realm URL exactly: `https://idp.example.org/realms/your-realm`.
8. `claim_mapping.sub = "sub"`. Passport `sub` is that mapped claim. The example client is confidential, scopes are `openid`, `profile`, and `email`.

Optional: mapper for `eduperson_scoped_affiliation` if you populate `claim_mapping.affiliation`.

### Single sign-on and logout

One Keycloak session serves every app that signs in through the broker.

- **Silent sign-in.** An app sends `GET /login/{idp}?prompt=none&return_url=…`. With a Keycloak session the browser comes back signed in without a form. Without one it comes back to `return_url` with `error=login_required` (query mode: `?error=login_required&state=…`; fragment mode: `#error=login_required`), and the app shows its sign-in button. The broker forwards only `none` and `login`.
- **Role switch.** `prompt=login` shows the Keycloak form even with a session, so a second user can sign in.
- **Logout.** `GET /logout?return_url=…&id_token_hint=…` sends the browser to Keycloak's `end_session_endpoint` and then to `return_url`. Query-mode clients get the upstream `id_token` from `/oauth/token`; with it Keycloak skips its confirmation page. Add each `return_url` to the client's *Valid post logout redirect URIs*. Passports already issued stay valid until they expire, so apps drop their own session first.

### Private CA

OIDC discovery and the JWKS fetch use the broker's reqwest client. That client is rustls with bundled webpki roots (`rustls-tls` → `rustls-tls-webpki-roots`). It does not use `rustls-native-certs` and it does not read `SSL_CERT_FILE`.

```toml
[tls]
extra_ca_bundle = "/secrets/idp-ca.pem"
```

Unset keeps webpki roots only. A path that is missing or has no `CERTIFICATE` block refuses to start. ADR-003. Visa-source and ADS clients are separate and do not load this file.

## Microsoft Entra ID

1. App registration, platform **Web**, redirect `https://aai.example.org/callback`.
2. Certificates & secrets → client secret → `MY_INSTITUTE_CLIENT_SECRET`.
3. Token configuration → ID token optional claims (`email`, `preferred_username`).
4. Groups: Token configuration → add `groups` claim (security groups). 200+ groups may emit an overage claim — keep DAC groups few, or map a dedicated app role.
5. Issuer: `https://login.microsoftonline.com/{tenant-id}/v2.0`.
6. Broker `claim_mapping.groups = "groups"` (default).

## ELIXIR / LS Login (OIDC)

1. Register a confidential client with the LS AAI operator; redirect `https://aai.example.org/callback`.
2. Request scopes `openid`, `profile`, `email`, plus any entitlement scope they document.
3. Issuer is the LS Login discovery issuer (copy from `.well-known/openid-configuration`).
4. Map entitlements: if they arrive as `eduperson_entitlement` rather than `groups`, set `claim_mapping.groups = "eduperson_entitlement"`.

## Shibboleth (OIDC plugin)

Use the IdP’s OIDC OP plugin (not SAML ACS). Redirect URI and issuer come from that OP metadata. Map `memberOf` / `isMemberOf` onto `groups` via `claim_mapping`.

## Several IdPs

A `sub` is unique only within its IdP. Without separation, whoever controls a subject at a second IdP gets the visas and grants of the researcher with the same `sub` at the first, and the second IdP can name admins. So each further IdP needs a namespace (ADR-008):

```toml
[[upstream_idps]]
name = "home"            # existing users keep their sub
# ...

[[upstream_idps]]
name = "partner-uni"
subject_prefix = "partner-uni"   # sub becomes "partner-uni:{sub}"
# trust_groups = true            # only if partner-uni may name your admins and DAC operators
# ...
```

- Leave `subject_prefix` unset for the IdP whose users already have visas and grants. Setting or changing it later gives its users a new identity: existing visas and grants stay with the old `sub`.
- Without `trust_groups`, groups from a prefixed IdP are dropped and ADS permission mappings do not see its claims. Grants through the DAC still work.
- Issue visas and grants for the Passport `sub`, with the prefix.
- The upstream `id_token` from `/oauth/token` keeps the IdP's own `sub`. Use the Passport `sub` as the user id.

## Checklist

- [ ] `/login/{idp_name}` redirects to the IdP
- [ ] With a Keycloak session, `/login/{idp_name}?prompt=none` returns without a form; without one, it returns `error=login_required` to the app
- [ ] `/logout` ends the Keycloak session and lands on `return_url`
- [ ] Callback returns a Passport; `/userinfo` shows `sub`
- [ ] `groups` in the Passport includes the admin and DAC values you configured
- [ ] `allowed_return_url_origins` includes only admin-ui (and other first-party UIs)
- [ ] `mock-idp` is not running
