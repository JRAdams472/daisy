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

Project operating rules are in [`AGENTS.md`](AGENTS.md).
