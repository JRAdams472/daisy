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

## Repository layout

- `rust/crates/pattern-schema/` — schema types and TypeScript binding exports
- `rust/crates/pattern-kernel/` — portable evaluator, geometry, pieces, and seam allowances
- `data/patterns/` — canonical schema-v0 pattern definitions (N2 onward)
- `data/migrations/` — database migrations (N3 onward)
- `clients/web/src/types/generated/` — committed generated TypeScript bindings

## Status

N0 — Foundation, N1 — Kernel port, and N2 — Definitions are merged. N3 — Backend is the next planned phase.
