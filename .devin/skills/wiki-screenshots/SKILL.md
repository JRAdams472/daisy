---
name: wiki-screenshots
description: Capture real web-UI screenshots for project documentation or the GitHub wiki. Use when a Daisy feature adds or changes user-facing screens, once the web client and capture stack exist.
---

# Wiki screenshots

Daisy does not yet have a web client or screenshot stack. When user-facing
screens arrive in phase N4 or later, create a project-specific capture setup
before using this skill.

Required discipline:

1. Capture the real application, not a mock or a storybook substitute.
2. Use an isolated local environment and deterministic seed data; never use a
   production or shared database.
3. Wait for stable rendered content rather than fixed timeouts.
4. Inspect every PNG for spinners, error states, clipped content, stale data,
   and mobile/layout regressions before publishing.
5. Store captures in the appropriate wiki or documentation repository with
   descriptive filenames and alt text.
6. Keep capture scripts in the Daisy repository so documentation images can be
   regenerated when the UI changes.
