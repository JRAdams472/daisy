# Daisy

Daisy is a multi-user pattern-drafting service built around patterns as data.
It is seeded from the next-generation pattern-system design work developed in
Matilda.

## Documents

- [`docs/specification.md`](docs/specification.md) — system specification and phase plan
- [`docs/pattern-schema-v0.md`](docs/pattern-schema-v0.md) — pattern definition schema v0
- [`docs/retrospective.md`](docs/retrospective.md) — design rationale and migration constraints

## Development

Daisy uses a Rust workspace. The schema crate is the source of truth for the
pattern format and exports TypeScript bindings for the future web client.

```bash
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

`cargo test` regenerates TypeScript bindings under
`clients/web/src/types/generated/`. Those files are generated artifacts, but
they are committed so downstream TypeScript consumers and CI can detect drift.

Coverage and dependency-audit checks are part of CI:

```bash
mkdir -p target/coverage
cargo llvm-cov --workspace --lcov --output-path target/coverage/lcov.info
node tools/covercheck.mjs target/coverage/lcov.info -floor 80 -goal 90
cargo audit --deny warnings
```

The coverage policy is an 80% floor per code area and a directional 90%
overall goal. Completion proof, major-stage OWASP/hardening gates, and
closeout requirements are defined in [`AGENTS.md`](AGENTS.md) and the project
skills under [`.devin/skills/`](.devin/skills/).

## Local backend

The backend uses Postgres. A disposable local database can be started with
Docker:

```bash
docker run --name daisy-postgres --rm -d \
  -e POSTGRES_USER=daisy \
  -e POSTGRES_PASSWORD=daisy_dev_password \
  -e POSTGRES_DB=daisy \
  -p 55432:5432 \
  postgres:16-alpine
```

Server integration tests use `DAISY_TEST_DATABASE_URL`:

```bash
DAISY_TEST_DATABASE_URL=postgres://daisy:daisy_dev_password@127.0.0.1:55432/daisy cargo test -p daisy-server
```

The binary fails closed unless the database and production OIDC configuration
are explicit:

```bash
DAISY_DATABASE_URL=postgres://daisy:daisy_dev_password@127.0.0.1:55432/daisy \
DAISY_OIDC_ISSUER=https://issuer.example.invalid \
DAISY_OIDC_AUDIENCE=daisy-api \
DAISY_OIDC_JWKS_URL=https://issuer.example.invalid/.well-known/jwks.json \
DAISY_ADMIN_IDENTITIES='https://issuer.example.invalid|admin-subject' \
cargo run -p daisy-server
```

`DAISY_BIND_ADDR` is optional and defaults to `127.0.0.1:3000`. OIDC issuer and
JWKS endpoints must use HTTPS outside local development; plain HTTP is accepted
only for loopback hosts. SQL migrations under `data/migrations/` are embedded
and applied by `daisy-server` at startup;
the integration-test harness applies the same migrations before exercising the
API. The example issuer values are placeholders, not credentials.

## Repository layout

- `rust/crates/pattern-schema/` — schema types and TypeScript binding exports
- `rust/crates/pattern-kernel/` — portable evaluator, geometry, pieces, and seam allowances
- `rust/crates/server/` — axum/sqlx backend for auth, pattern CRUD, lifecycle review, and edit proposals
- `data/patterns/` — canonical schema-v0 pattern definitions (N2 onward)
- `data/migrations/` — database migrations (N3 onward)
- `clients/web/src/types/generated/` — committed generated TypeScript bindings

## Status

N0 — Foundation, N1 — Kernel port, N2 — Definitions, and N3 — Backend are merged. N4 — Web client is next.
