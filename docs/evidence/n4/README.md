# N4 web-client evidence captures

Synthetic-data browser evidence for issue #14. Captures are produced by
`cd clients/web && npm run capture:evidence` against a local Vite server and a
local Chrome executable. No real measurements, accounts, tokens, or private
project content are present.

- `01-board-library-signed-out.png` — desktop drafting board, schema layers,
  measurement profile panel, print panel, and offline/signed-out library state.
- `02-measurement-editing.png` — waist measurement edited through the browser
  form; metric text is display/input only and canonical storage remains mm.
- `03-print-export.png` — print panel after invoking browser PDF export. The
  resulting downloaded file is `browser-a4-export.pdf`.
- `04-alteration-mode.png` — post-evaluation alteration overlay restored from
  autosave, with alteration mode enabled, a purple altered-point outline, and
  the inspector alteration entry.
- `05-mobile-layout.png` — narrow/mobile-width layout with the setup drawer
  opened over the persistent drafting board.
- `06-error-state.png` — controlled startup error for malformed persisted
  pattern data.
- `browser-a4-export.pdf` — PDF downloaded by the real browser during capture;
  validated in the capture script as a 21-page tiled A4 document.
- `kernel-a0-export.pdf`, `kernel-a4-export.pdf`, and
  `kernel-letter-export.pdf` — integration-test exports generated from real
  Rust WASM kernel print output for all supported paper formats.
- `capture-summary.json` — machine-readable capture file sizes and browser
  download validation summary.
