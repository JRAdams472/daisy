# 0002 - Browser OIDC PKCE and exact-origin CORS

Date: 2026-12-24

## Status

Accepted for N4. Narrows ADR 0001's deferral of browser sign-in orchestration; ADR 0001 remains authoritative for server-side bearer-token verification, issuer+subject identity, admin identity, JWKS handling, and the absence of password credentials.

## Context

ADR 0001 correctly kept provider-specific browser sign-in out of N3 so the backend could land as a bounded lifecycle service. N4 is the first browser client phase, and the user explicitly approved including authenticated backend integration rather than deferring all client auth to a later phase.

The web client must call the API from a browser origin. Cross-origin browser access therefore needs an explicit CORS policy. A wildcard or implicitly permissive policy would contradict the N3 hardening posture.

## Decision

- The web client uses generic OIDC Authorization Code flow with PKCE as a public browser client.
- OIDC discovery, redirect/callback handling, token refresh, and sign-out are client-side orchestration concerns. The backend remains a bearer-token resource server and does not store client secrets, session cookies, or password credentials.
- Access tokens are attached only to requests against the configured Daisy API origin. They are never logged or included in proof evidence.
- `daisy-server` accepts cross-origin API requests only from exact origins listed in `DAISY_CORS_ORIGINS`.
- CORS entries must be absolute `http`/`https` origins without paths, queries, fragments, credentials, or wildcards. Plain HTTP origins are limited to loopback local development, matching the OIDC endpoint rule.
- Credentialed CORS is not enabled. Authorization is transported in explicit bearer headers, not ambient cookies.
- If `DAISY_CORS_ORIGINS` is absent or empty, browser cross-origin access is disabled.

## Consequences

- Local development must configure both the OIDC public-client settings and an exact web origin such as `http://localhost:5173`.
- Production deployment must configure the exact HTTPS web origin; no wildcard or regex origin matching exists.
- The backend's authz model does not change: issuer, audience, expiry, subject, signature, and key retrieval still follow ADR 0001.
- Browser sign-in provider onboarding remains deployment configuration, but the client no longer requires a provider-specific integration layer.
- Sharing, admin-review, and proposal UI remain outside N4 even though authenticated pattern CRUD is available.
