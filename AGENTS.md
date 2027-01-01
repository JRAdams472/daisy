# Daisy

Daisy is a multi-user pattern-drafting service built around patterns as data.
The phase plan and architecture anchor is `docs/specification.md`; the JSON
format is `docs/pattern-schema-v0.md`.

## Key rules

- **Canonical internal unit: millimetres.** Imperial is display-only.
- Patterns are **data**, never user-supplied code. Anything stored by the
  server must be evaluable by the platform interpreter alone.
- `pattern-schema` Rust types are the schema source of truth. TypeScript
  types are generated through `ts-rs`; never hand-edit generated files.
- Do not cite or name external drafting sources in project files.
- Personal measurements and project content are sensitive. Use synthetic
  fixture data in tests, screenshots, logs, issues, and proof evidence.
- Work is tracked in **GitHub issues**.
- Workflow: **issue -> branch -> PR -> explicit user approval**. Never push
  feature work directly to `main` and never self-merge.
- Architecture decisions are recorded as numbered ADRs under
  `docs/decisions/` when they arise. If implementation requires changing a
  locked decision, amend the governing document or ADR and get explicit user
  approval before writing the code.

## Commands

- `cargo test` - run Rust tests and regenerate TypeScript schema bindings.
  This is the fast suite: long-running solver equilibrium tests (full
  accurate-drape validation runs, swatch material measurement fixtures) are
  `#[ignore]`-tagged and skipped here. Per-push CI runs this fast suite.
- `cargo test --workspace -- --include-ignored` - run the complete Rust suite
  including long solver validation. Required locally before submitting proof
  of completion for solver-affecting work; runs unattended in the nightly
  GitHub workflow.
- `cargo fmt --check` - check Rust formatting
- `cargo clippy --all-targets -- -D warnings` - lint Rust
- `git diff --exit-code -- clients/web/src/types/generated` - verify generated
  TypeScript bindings are committed and current after `cargo test`
- `mkdir -p target/coverage` - create the coverage output directory
- `cargo llvm-cov --workspace --lcov --output-path target/coverage/lcov.info` -
  collect Rust line coverage (requires `cargo-llvm-cov` and
  `llvm-tools-preview`). For the authoritative full coverage measurement
  including long solver validation, append `-- --include-ignored`.
- `node tools/covercheck.mjs target/coverage/lcov.info -floor 80 -goal 90` -
  enforce the coverage floor
- `cargo audit --deny warnings` - scan `Cargo.lock` against the RustSec
  advisory database and fail on vulnerabilities or warnings
- `cargo install wasm-pack --version 0.15.1 --locked` - install the pinned
  WASM build tool needed by the web client scripts
- `cd clients/web && npm ci` - install pinned web dependencies
- `cd clients/web && npm run dev` - build the WASM kernel, sync starter
  patterns, and start the Vite dev server
- `cd clients/web && npm test` - run web unit/integration tests once
- `cd clients/web && npm run test:coverage` - write client coverage to
  `clients/web/coverage/lcov.info`
- `node tools/covercheck.mjs clients/web/coverage/lcov.info -floor 80 -goal 90` -
  enforce the client coverage floor from the repository root
- `cd clients/web && npm run build` - typecheck and production-build the web
  client and WASM kernel
- `cd clients/web && npm audit --audit-level=high` - audit npm dependencies
- `cd clients/web && node scripts/capture-n10-evidence.mjs` - capture synthetic N10 3D-preview browser evidence into `docs/evidence/n10-client/` against a running dev server
- `cd clients/web && npm run capture:evidence` - capture synthetic browser
  screenshots and PDF evidence against a running local dev server
- `cd clients/web && npm run capture:sharing-evidence` - start isolated mock
  OIDC/backend/browser services and capture the synthetic sharing workflow into
  `target/n5-evidence/`; use `DAISY_EVIDENCE_DATABASE_URL` for a disposable
  database when repeating it
- `docker run --name daisy-postgres --rm -d -e POSTGRES_USER=daisy -e POSTGRES_PASSWORD=daisy_dev_password -e POSTGRES_DB=daisy -p 55432:5432 postgres:16-alpine` -
  start disposable local Postgres for backend work
- `DAISY_TEST_DATABASE_URL=postgres://daisy:daisy_dev_password@127.0.0.1:55432/daisy cargo test -p daisy-server` -
  run backend integration tests against local Postgres
- Backend runtime configuration: `DAISY_DATABASE_URL`, `DAISY_OIDC_ISSUER`,
  `DAISY_OIDC_AUDIENCE`, `DAISY_OIDC_JWKS_URL`, issuer-scoped
  `DAISY_ADMIN_IDENTITIES` entries in `issuer|subject` form, and optional
  exact-origin `DAISY_CORS_ORIGINS` for browser clients. `daisy-server`
  applies embedded migrations at startup and fails closed if required auth or
  database settings are absent. CORS is disabled when no origins are configured
  and wildcard credentialed access is never allowed.
- Web runtime configuration: copy `clients/web/.env.example` to
  `clients/web/.env.local` and set the public OIDC client values. Tokens must
  never be logged or committed.
- Sharing behavior: approved canonical patterns support owner-scoped
  `GET/PUT/DELETE /patterns/{id}/delta` overlays. Deltas are post-evaluation
  point offsets, validate target points and finite bounded millimetre values,
  store the canonical `updated_at` base, and become stale after canonical edit
  approval. Explicit PUT rebases; DELETE discards. Private/pending targets are
  rejected. The additive `pattern_deltas` migration uses cascading foreign
  keys, a JSONB object check, unique `(pattern_id, user_id)` ownership, and
  lookup indexes. Admin submission/proposal queues are oldest-first, admin-only,
  and require bounded non-empty rejection reasons.

## Proof of completion (required before approval)

A PR is not ready for approval merely because CI is green. Before asking for
approval, post or prepare proof that maps **1:1 to every acceptance bullet**
in the governing GitHub issue:

- command output or CI links for format, lint, tests, generated-type
  freshness, coverage, and dependency audit;
- screenshots or browser evidence for every user-facing change once the web
  client exists;
- runtime/API evidence for lifecycle, validation, authorization, or service
  behavior once those surfaces exist;
- explicit negative-case results for parser/evaluator, validation,
  authorization, lifecycle, migration, and security-sensitive work;
- commit SHA or branch name and test date when evidence could be ambiguous.

Never include secrets, tokens, cookies, real personal measurements, private
project content, or realistic user data in proof. If sensitive data appears
in logs or screenshots, treat that as a bug and redact the evidence.

## Test and coverage policy

- **Floor: 80% per code area**, enforced in CI by `tools/covercheck.mjs`.
- **Goal: 90% overall**, reported as directional rather than a hard gate.
- **No new feature at zero coverage.** Every new crate module, handler,
  validation path, lifecycle transition, client flow, and security-sensitive
  branch gets automated tests.
- Security-sensitive logic requires negative cases as well as happy paths.
- Critical user flows get end-to-end coverage once the server and client
  exist.
- Rust binary composition roots (`main.rs`), generated TypeScript bindings,
  dependency output, and test code are excluded from the floor. Type-only
  schema declarations may currently produce no instrumentable executable
  lines; report that explicitly. This is not a waiver for behavioral logic.
- If a scaffold-only phase cannot yet be meaningfully measured, say so in the
  proof and land the executable enforcement needed by the next phase.

## Major-stage OWASP and hardening gate

Every N-phase in `docs/specification.md`, every multi-issue milestone, and
every security-sensitive feature launch ends with the hardening gate described
in `.devin/skills/milestone-hardening/`:

1. OWASP Top 10 review of the current attack surface.
2. Daisy-specific safety review: data-not-code patterns, total expression
   evaluation, input/resource limits, sensitive-data logging, canonical-unit
   handling, schema validation, and generated-binding freshness.
3. Application hardening review: errors, rate limits, timeouts, validation,
   secrets, dependency risk, migration/rollback safety, and architecture
   drift.
4. A findings comment on the governing GitHub issue or milestone issue.
   Critical findings are fixed before close; the rest become linked GitHub
   issues.

A major stage is not complete until this comment exists.

## Repository layout

- `rust/crates/pattern-schema/` - serde schema types and `ts-rs` exports
- `rust/crates/pattern-kernel/` - evaluator and geometry kernel (N1 onward)
- `rust/crates/server/` - axum/sqlx backend service: auth, pattern CRUD, lifecycle review, and edit proposals
- `clients/web/` - React/TypeScript/Vite drafting client; generated schema
  bindings live in `src/types/generated/` and generated wasm-pack output in
  `src/kernel-wasm/` is intentionally untracked
- `data/patterns/` - canonical schema-v0 pattern definitions (N2 onward)
- `data/migrations/` - database migrations (N3 onward)
- `docs/specification.md` - system specification and phase plan
- `docs/pattern-schema-v0.md` - pattern definition format
- `docs/retrospective.md` - design rationale and migration constraints
- `docs/decisions/` - architecture decision records, when decisions arise
- `tools/covercheck.mjs` - per-area coverage floor checker
- `.devin/skills/` - project framework skills
- `PRODUCT.md` - durable product truth used by the design skills

## Framework skills

Use the committed project skills for the work they describe:

- `impeccable` - UI design, critique, polish, accessibility, and craft
- `design-taste-frontend` - anti-template direction for landing/marketing UI
- `humanizer` - user-facing prose review and rewriting
- `wiki-screenshots` - real-screen capture discipline once the web UI exists
- `milestone-planning` - anti-drift phase and implementation planning
- `ticket-contract` - GitHub issues as bounded implementation contracts
- `milestone-hardening` - OWASP, hardening, and architecture-drift gate
- `observability-evidence` - runtime, CI, browser, and audit evidence
- `code-shape-report` - LOC, test, coverage, and rework reporting at close
- `plan-closeout` - branch, documentation, coverage, security, and follow-up
  closeout after a phase merges

## Status

N0 - Foundation through N6 - Ops library port are merged, completing the initial build in `docs/specification.md` section 5. In the 3D preview/cloth arc (`docs/3d-preview-megaplan.md`), N7 - Geometric preview kernel, N8 - Cloth mesh and stitch topology, N9 - Accurate drape kernel, and N10 - Dual-mode client viewer are merged. N12 cloth quality is substantially merged: #32 fabric material model/presets, #33 solver scale/self-collision/acceleration feasibility, plus the #71 cross-seam bending hinges and #73 self-collision equilibrium choreography (percentile garment-rest criterion) quality arc. Post-N10 visual work #31 (CAD modernization discovery) and #34 (weave rendering, render-mesh separation) are merged. The only remaining megaplan phase is N11 - Coverage extensions (op-generated pieces, sleeves, collars, dress assembly, trousers feasibility).

The CAD modernization child-issue series from discovery #31 is complete: #40 concave seam-allowance correction (PR #47), #42 measurement registry v1 (PR #48), #41 seam-allowance validation contract (PR #50), #45 canonical re-expression to point()/len() references (PR #51), #43 registry-owned standard size chart (PR #52), #44 schema-vNext piece metadata umbrella (PR #53), and #46 measurement-file import with privacy stripping (PR #54). The measurement registry (`data/measurement-registry-v1.json`), size chart (`data/size-chart-v1.json`), schema-vNext piece metadata, and privacy-stripping measurement import are now platform capabilities. Remaining work: N11 coverage extensions, follow-up issues (#68/#69/#70 render-mesh and thickness visual work, #72 vendored-solver posture, #75 cloth dissipation research, #38 mesh-resolution control, plus standing hardening/infra follow-ups) and the post-initial-build items marked later in the plan.
