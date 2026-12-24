# 0001 - Provider-shaped OIDC bearer authentication

Date: 2026-12-23

## Status

Accepted for N3.

## Context

`docs/specification.md` section 7 names auth as an open N3 decision and points to lena2's provider model as the reference shape. Daisy needs authenticated user identity before pattern CRUD and lifecycle authorization can exist, but N3 does not include a browser sign-in UI or provider onboarding automation.

## Decision

Daisy authenticates API requests with OIDC-shaped bearer JWTs:

- production verification uses RS256 keys fetched from a configured JWKS URL;
- issuer, audience, expiry, subject, and signature are validated on every request;
- the server derives identity only from validated claims and upserts the user by issuer + subject;
- admin authorization uses configured issuer + subject pairs, never email-only identity;
- integration tests use a deterministic verifier implementation rather than an unauthenticated production bypass.

The N3 configuration requires the issuer, audience, and JWKS URL explicitly. OIDC discovery and provider-specific sign-in orchestration are left to the later client/deployment phases.

N4 note: ADR 0002 accepts generic browser OIDC/PKCE and exact-origin CORS. That decision narrows this deferral for the web client without changing the server-side bearer verification model below.

## Consequences

- No password database or credential-verification endpoint exists in N3.
- No test-only header, anonymous mode, or unauthenticated mutation path is required.
- User identity remains provider-portable because the database key is issuer + subject rather than email.
- Email/display name are mutable profile hints, not authorization keys.
- JWKS keys are cached briefly and unknown key ids trigger a refresh; key-fetch failure fails authentication closed.
- Production OIDC issuer/JWKS endpoints must use HTTPS; plain HTTP is limited to loopback development configuration.
- JWKS retrieval uses bounded responses and does not follow redirects; key endpoints must respond directly.
