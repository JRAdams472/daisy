---
name: code-shape-report
description: Generate the Daisy code size and shape report — LOC, test split/counts, coverage, and rework metric — required when an issue or major stage is completed. Use when posting proof-of-completion or when asked for LOC/coverage statistics.
---

# Code size and shape report (required at completion)

Post a code-shape report on every completed implementation issue and at
each major-stage close. It can be a GitHub issue comment or a concise PR
comment linked from the issue. Report absolute numbers, and deltas versus
the previous report when one exists.

Generate it as follows:

1. **Per-language LOC** — use `tokei` when available, excluding generated
   and dependency output:
   ```bash
   tokei -e target -e '**/node_modules' -e clients/web/src/types/generated rust clients tools docs
   ```
   Call out generated code separately rather than hiding it.
2. **Source versus test split** — bucket tracked files (`git ls-files`)
   by path. Rust tests are `**/tests/**` plus `#[cfg(test)]` modules;
   future web tests are `**/__tests__/**`, `*.test.*`, `*.spec.*`, and
   `e2e/**`. Everything else is source. Sum lines per bucket; executable
   lines are non-blank, non-comment lines.
3. **Test counts** — count Rust `#[test]` / `#[tokio::test]` functions
   and future web `test(` / `it(` cases. Include ignored or skipped tests
   separately if any exist.
4. **Coverage** —
   - Rust: collect with `cargo llvm-cov`, then run
     `node tools/covercheck.mjs <lcov.info> -floor 80 -goal 90`.
   - Web: once the client exists, collect Vitest/Playwright coverage and
     merge or report it separately; stale reports must be dated and
     flagged.
   - Scaffold exception: if a phase is only uninstrumentable skeleton or
     generated bindings, say so explicitly and show what executable
     enforcement was added for the next phase.
5. **Rework** — fix-up commits indicate process drift; report both:
   ```bash
   git log origin/main..HEAD --format='%s' | grep -icE 'fix|silence|warning|sweep|ci|format|lint'
   git log --format='%s' -300 | grep -icE 'fix|silence|warning|sweep|ci|format|lint'
   ```
   Report line: `Fix-up commits this PR: N · rolling X% of last 300 commits`.
6. **Report format** — markdown table with LOC / executable lines / test
   LOC / test count / coverage per area, plus a one-line caveats section
   for generated code, stale reports, excluded scaffolds, or skipped
   suites.
