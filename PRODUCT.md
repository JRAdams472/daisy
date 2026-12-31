# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

Daisy serves people who draft and use sewing patterns: pattern authors,
makers fitting patterns to their own measurements, and platform administrators
who review shared patterns for the canonical library.

Authors need precise parametric drafting tools. Makers need trustworthy base
patterns they can use and adapt without destructively editing the original.
Administrators need a review path that keeps shared patterns valid and safe.

## Product Purpose

Daisy is a multi-user pattern-drafting service where patterns are data. Users
can draft parametrically, apply their own measurements, modify shared patterns
as deltas or private copies, author new patterns visually, and submit work for
sharing. Administrators approve or reject submissions through a review queue.

Success means a user can move from measurements to accurate pattern pieces and
true-scale print output while the platform preserves the parametric source of
the work. Shared patterns must remain evaluable by the platform interpreter
alone; user-supplied code is never stored or executed.

## Positioning

Daisy is a domain-specific parametric pattern platform, not a general-purpose
CAD system and not a static pattern marketplace. The canonical library,
measurement-driven evaluation, alteration deltas, and sharing lifecycle are
central to the product.

## Long-term interaction vision (user-stated 2026-05)

Drafting-first, always — the drafting board is the primary workspace and 3D is
a validation view, never the authoring surface. But the garment model is
**modular**: sleeves, collars, skirts and other components attach to a host
garment like lego blocks — seam a new arm into an armscye, a collar onto a
neckline, join a bodice to a skirt for a full dress — and the assembled pieces
drape as a single unit on the form so the user sees what the combination
actually looks like before committing. Then the full assembled pattern prints
true-scale. The reference point for the assembly-and-drape experience is the
CLO3D class of tools (2D pieces, seam pairing, simulated single-unit drape);
the difference is that Daisy stays drafting-first and parametric, with 3D as
the honest preview of what the drafted pieces will do. Implications that bite
early: components need attachment-compatibility rules (sleeve cap to armscye,
collar to neckline, skirt to waist), seam correspondence is authored data
rather than fixed pattern-internal topology, and the cloth pipeline's stitch
sets are already the right solver-level primitive for assembly.

## Operating Context

The initial product is a web application backed by a multi-user service. The
geometry and evaluation kernel is implemented once in Rust and compiled both
natively for server-side validation and to WebAssembly for the browser. The
backend uses ordinary service infrastructure for auth, persistence, lifecycle,
and review. The web client carries the interactive drafting board.

The first build is not real-time collaborative, does not include 3D preview,
and does not support households or teams.

## Capabilities and Constraints

Core capabilities planned in `docs/specification.md`:

- Canonical library of base patterns and design operations.
- Measurement-driven use of canonical patterns.
- Personal modifications represented as deltas or private copies.
- Visual authoring of patterns and pattern pieces.
- Submission, approval, rejection, rescinding, and edit proposals.
- Server-side schema validation and evaluability checks.
- Pattern pieces with production markings and true-scale print output.

Durable constraints:

- Millimetres are canonical; imperial is display-only.
- Patterns are data, never user-supplied code.
- The Rust schema types are the source of truth shared by server, kernel, and
  TypeScript client.
- Validation never trusts the client.
- External drafting sources are not cited or named in project files.

## Brand Commitments

- Product name: **Daisy**.
- The interface should feel precise, calm, and craft-oriented.
- User-facing copy should use plain language and avoid unexplained drafting or
  software jargon where a simpler term works.

## Evidence on Hand

- `docs/specification.md` — architecture, lifecycle, migration validation, and
  phase plan.
- `docs/pattern-schema-v0.md` — pattern data format.
- `docs/retrospective.md` — design rationale and lessons carried forward.
