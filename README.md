# Daisy

Daisy is a multi-user pattern-drafting service built around patterns as data.
It is seeded from the next-generation pattern-system design work developed in
Matilda.

## Documents

- [`docs/specification.md`](docs/specification.md) - system specification and phase plan
- [`docs/pattern-schema-v0.md`](docs/pattern-schema-v0.md) - pattern definition schema v0
- [`docs/retrospective.md`](docs/retrospective.md) - design rationale and migration constraints

## Development

Daisy uses a Rust workspace. The schema crate is the source of truth for the
pattern format and exports TypeScript bindings for the web client.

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

The sharing API uses the N3 lifecycle endpoints for private pattern submission,
rescind, admin approval/rejection, and canonical edit proposals. Approved
canonical patterns also expose owner-scoped alteration overlays at
`GET/PUT/DELETE /patterns/{id}/delta`. Overlay writes validate target point
names, finite bounded millimetre offsets, object count, and request-body size;
they never edit the canonical definition. Each overlay records the canonical
row `updated_at` timestamp as its base and reports `stale` after a canonical
edit is approved. Rebasing is therefore explicit: another `PUT` stores the same
post-evaluation offsets against the new canonical base, while `DELETE` discards
the overlay. The additive migration creates `pattern_deltas` with cascading
pattern/user foreign keys, a JSONB object check, a unique `(pattern_id,
user_id)` overlay key, and lookup indexes for both access directions. Admin
submission and proposal queues are oldest-first and reject reasons are required
and bounded.

## Web client

The browser client lives in `clients/web` and uses the Rust kernel compiled to
WebAssembly for all evaluation, geometry semantics, render output, packing,
and print layout. TypeScript handles interaction math such as hit testing,
snapping, camera movement, browser persistence, and PDF drawing with pdf-lib;
it does not re-implement the evaluator.

```bash
cd clients/web
npm ci
npm run dev
npm test
npm run test:coverage
npm run build
npm audit --audit-level=high
npm run capture:evidence
npm run capture:sharing-evidence
```

`npm run dev`, `npm test`, and `npm run build` first run
`scripts/build-kernel.mjs`, which invokes the `wasm-pack` executable against
`rust/crates/pattern-kernel` and writes generated browser bindings to the
ignored `clients/web/src/kernel-wasm/` directory. Install the pinned executable
once with `cargo install wasm-pack --version 0.15.1 --locked` (CI installs the
same version from a release binary). The web scripts also copy the canonical
starter definitions from `data/patterns/` into ignored files under
`clients/web/public/patterns/`. The generated files are build artifacts; do
not edit or commit them. Committed schema types under
`clients/web/src/types/generated/` remain generated by `cargo test` and must
not be hand-edited.


`npm run capture:evidence` requires a running dev server and a local Chrome
installation (`CHROME_PATH` may be used to select the executable). It captures
synthetic-data desktop/mobile/error screenshots into `target/n4-evidence/` and
verifies that the browser-downloaded A4 PDF has the expected page count. Raw
`target/n4-evidence/` output remains local and ignored; reviewed synthetic
captures for N4 are committed under `docs/evidence/n4/`.

`npm run capture:sharing-evidence` starts an isolated mock OIDC provider,
backend, Vite server, and headless Chrome browser. It uses synthetic author,
administrator, and second-user subjects to capture the complete sharing flow:
submission, admin review, canonical browsing, per-user alteration overlay,
proposal review, stale/rebase states, mobile layout, and a controlled backend
error. Raw output is written to ignored `target/n5-evidence/`; reviewed
synthetic captures are committed under `docs/evidence/n5/`. Set
`DAISY_EVIDENCE_DATABASE_URL` to a disposable database when repeating the
capture so prior synthetic rows do not accumulate.

The library panel separates approved canonical patterns from personal private
or pending copies. Opening a canonical pattern does not mutate it server-side.
Fitting changes remain post-evaluation point-delta overlays owned by the
signed-in user; construction changes can be sent as edit proposals. Private owners
can submit or rescind review requests, and administrators see submission and
proposal queues only when `/auth/me` marks the identity as an administrator.

Client coverage is written to `clients/web/coverage/lcov.info` and can be
checked from the repository root:

```bash
node tools/covercheck.mjs clients/web/coverage/lcov.info -floor 80 -goal 90
```

For authenticated local development, copy `clients/web/.env.example` to
`clients/web/.env.local` and fill in the public OIDC client settings. These
values identify a public browser client and are not secrets. Tokens are kept
in oidc-client-ts storage, attached only by the configured API client, and are
never logged. The matching backend must allow the web origin exactly, for
example:

```bash
DAISY_DATABASE_URL=postgres://daisy:daisy_dev_password@127.0.0.1:55432/daisy \
DAISY_OIDC_ISSUER=https://issuer.example.invalid \
DAISY_OIDC_AUDIENCE=daisy-api \
DAISY_OIDC_JWKS_URL=https://issuer.example.invalid/.well-known/jwks.json \
DAISY_ADMIN_IDENTITIES='https://issuer.example.invalid|admin-subject' \
DAISY_CORS_ORIGINS=http://127.0.0.1:5173 \
cargo run -p daisy-server
```

`DAISY_CORS_ORIGINS` is a comma-separated exact-origin allowlist. It is empty
(and therefore cross-origin browser access is disabled) unless configured;
wildcards, credentials in origins, paths, queries, fragments, and non-loopback
plain HTTP origins are rejected. The placeholder issuer values above are not
credentials.

## Repository layout

- `rust/crates/pattern-schema/` - schema types and TypeScript binding exports
- `rust/crates/pattern-kernel/` - portable evaluator, geometry, pieces, render model, print packing/tiling, and WASM boundary
- `rust/crates/server/` - axum/sqlx backend for auth, pattern CRUD, lifecycle review, edit proposals, and canonical alteration overlays
- `data/patterns/` - canonical schema-v0 pattern definitions (N2 onward)
- `data/migrations/` - database migrations (N3 onward)
- `clients/web/` - React/TypeScript/Vite drafting client; committed generated schema bindings live in `src/types/generated/`
- `docs/evidence/n4/` - reviewed synthetic N4 browser screenshots and PDF evidence
- `docs/evidence/n5/` - reviewed synthetic N5 sharing-workflow browser screenshots
- `docs/evidence/n8-cloth/` - synthetic N8 cloth mesh statistics, native/wasm parity, wasm timing, and dependency-validation evidence
- `docs/evidence/n9-drape/` - synthetic N9 equilibrium/penetration/strain metrics for all canonical cases, native/wasm parity, resolution sensitivity, and solver-stability findings
- `docs/evidence/n10-client/` - synthetic N10 browser captures of the dual-mode 3D client: fast/accurate modes for bodice and skirt, progress, cache hit, stale invalidation, cancellation, diagnostics, and bundle measurements

## Status

N0 - Foundation through N6 - Ops library port are merged, completing the initial build in `docs/specification.md` section 5. In the 3D preview/cloth arc (`docs/3d-preview-megaplan.md`), N7 - Geometric preview kernel and N8 - Cloth mesh and stitch topology are merged; remaining phases are N9 - Accurate drape kernel (#27), N10 - Dual-mode client viewer (#28), N11 coverage extensions, and N12 cloth quality (#32/#33), plus post-N10 visual work (#31/#34). Other remaining work is follow-up issues and the post-initial-build items (grading/size charts, collaboration) marked later in the plan.
