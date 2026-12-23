---
name: observability-evidence
description: Gather runtime, CI, test, browser, and service evidence for Daisy proof-of-completion comments. Use whenever an issue needs run-output evidence, screenshots, logs, traces, audit results, or CI links attached to a GitHub issue or PR.
---

# Evidence gathering (observability)

Daisy does not yet have a dedicated observability stack. Until one exists,
use the smallest reliable evidence source for the surface being proven:
command output, test logs, CI runs, local service logs, browser state, or
screenshots. When server/client observability lands, update this skill
with concrete endpoints and query examples.

## Evidence sources

- **Local verification:** capture concise command output for `cargo fmt`,
  `cargo clippy`, `cargo test`, coverage, schema regeneration, and any
  phase-specific checks. Quote relevant lines, not noisy full logs.
- **GitHub CI:** link the workflow run and summarize job status. Useful
  commands:
  ```bash
  gh run list --branch <branch> --limit 5
  gh run view <run-id> --log
  gh pr checks <pr-number>
  ```
- **Rust service logs:** once `server` is real, run it with structured
  logging and capture request/response evidence for lifecycle and error
  paths. Do not print secrets, tokens, personal measurements, or project
  payloads.
- **WASM/browser evidence:** once the client exists, use browser console
  output, network status, DOM assertions, and screenshots for user-facing
  behavior. Prefer automated browser or Playwright evidence over manual
  descriptions.
- **Coverage evidence:** use `cargo llvm-cov` output plus
  `node tools/covercheck.mjs` results once coverage tooling is present.
  Report both per-area floor status and overall directional coverage.
- **Dependency/security evidence:** use `cargo audit` / `cargo deny` or
  the current approved audit tool when configured, plus dependency review
  notes for new packages.

## Evidence rules

- Map every proof item 1:1 to an acceptance bullet. Do not post a generic
  "tests pass" comment unless the issue explicitly has only that bullet.
- Redact secrets, tokens, cookies, personal measurements, private project
  content, and realistic user data before quoting evidence.
- Synthetic fixture data is required for screenshots and runtime examples.
- If logs reveal plaintext sensitive data, treat that as a bug: file or
  fix it, then redact the evidence before posting.
- Note command dates or commit SHAs when evidence could otherwise be
  stale or ambiguous.
