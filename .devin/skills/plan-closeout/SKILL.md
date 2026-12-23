---
name: plan-closeout
description: Close out a Daisy phase or plan after its final issue merges — branch cleanup, zero-coverage check, docs refresh, screenshot refresh, security regression walk, and follow-up issue creation. Use when the last issue of a phase or milestone merges, before starting the next plan.
---

# Plan close-out

After the final implementation issue of a phase or plan merges, before
starting the next:

1. Delete merged phase branches locally and on GitHub only after verifying
   the PR state with `gh`. Do not delete unmerged or user-created branches.
2. Ensure no new feature is left at zero test coverage — every new crate
   module, service handler, validation path, lifecycle transition, client
   flow, or security-sensitive branch needs at least one automated test,
   including negative cases where applicable.
3. Re-walk prior audit, OWASP, and threat-model findings for regressions.
4. File GitHub issues for improvements, risks, or follow-up features
   discovered by the completed work. Link them back to the completed
   phase issue or PR.
5. Update `README.md`, `AGENTS.md`, and relevant docs so features,
   commands, architecture, and verification instructions reflect what
   shipped. Sweep for stale claims and stale generated-artifact guidance.
6. If user-facing screens changed, refresh documentation/wiki screenshots
   per the `wiki-screenshots` skill once the capture stack exists. Use
   synthetic measurement/profile data only.
7. Confirm the major-stage hardening-gate comment exists (see
   `milestone-hardening`). If it does not, the plan is not closed.
8. Confirm coverage evidence exists and the 80% per-area floor is green,
   or document the approved scaffold exception and the executable
   enforcement added for the next phase.
9. When Docker or other heavy build tooling becomes part of Daisy, reclaim
   only clearly unused build artifacts. Never perform destructive pruning
   without explicit user approval; report reclaimed space in close-out
   proof when approved.
10. Post the close-out summary on the governing GitHub issue or milestone
    issue: merged PRs, proof links, coverage/code-shape report, hardening
    result, docs updated, branches cleaned, and follow-up issues filed.
