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
- Work is tracked in **GitHub issues**.
- Workflow: **ticket → branch → PR → user approval**. Never push feature work
  directly to `main`.

## Commands

- `cargo test` — run Rust tests and regenerate TypeScript schema bindings
- `cargo fmt --check` — check Rust formatting
- `cargo clippy --all-targets -- -D warnings` — lint Rust
- `git diff --exit-code -- clients/web/src/types/generated` — verify generated
  TypeScript bindings are committed and current after `cargo test`

## Repository layout

- `rust/crates/pattern-schema/` — serde schema types and `ts-rs` exports
- `rust/crates/pattern-kernel/` — evaluator and geometry kernel (N1 onward)
- `rust/crates/server/` — backend service skeleton (N3 onward)
- `clients/web/` — future React/TypeScript client; generated schema bindings
  live in `src/types/generated/`
- `data/migrations/` — database migrations (N3 onward)
- `docs/specification.md` — system specification and phase plan
- `docs/pattern-schema-v0.md` — pattern definition format
- `docs/retrospective.md` — design rationale and migration constraints
- `.devin/skills/` — project framework skills
- `PRODUCT.md` — durable product truth used by the design skills

## Framework skills

Use the committed project skills when doing frontend, visual, copy, or wiki
work:

- `impeccable` — UI design, critique, polish, accessibility, and craft
- `design-taste-frontend` — anti-template direction for landing/marketing UI
- `humanizer` — user-facing prose review and rewriting
- `wiki-screenshots` — real-screen capture discipline once the web UI exists

## Status

N0 — Foundation is in progress. See GitHub issue #1.
