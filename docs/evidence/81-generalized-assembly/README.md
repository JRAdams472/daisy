# N11-A generalized assembly — design baseline

Evidence and design map for issue #81. Written before implementation as the
contract the generalization must satisfy; updated with measured evidence as
implementation lands.

## 1. Role landscape map (measured from schema, ops, and canonical patterns)

### Bodice armscye (host side)

- Curves carry `front-armscye` / `back-armscye` roles (curve-level roles,
  distinct from point roles). Exactly one curve per side is required; the
  sleeve op already validates this (`ops/transforms.rs` `apply_sleeve`).
- Each armscye curve yields three anchors via `armscye_anchors`:
  shoulder end, notch point, side end. The notch is an authored drafting
  landmark, not a decoration.
- Point-level roles on the bodice include `armscye`, `shoulder`, `side-seam`,
  `neckline`, `waistline`, `centre-back`/`centre-front`.

### Sleeve cap (attached component side)

- The sleeve op generates a complete piece (`cut_quantity: 2`,
  `mirror_pair: true`) whose cap points carry `armscye` roles, with
  notch-landmark points S5/S7/S9 carrying `armscye` + `notch`.
- The cap geometry is derived parametrically from the host armscye spans
  (`curve_span_length` per front/back upper/lower segment): attachment
  compatibility is by construction, not by validation after the fact.

### Correspondence structure

- Canonical joins today: side-seam back<->front, shoulder back<->front —
  one-to-one edge pairs, normalized-arc-length correspondence with explicit
  ease (`a_arc_mm`, `b_arc_mm`, `ease_mm` per pair).
- The armscye join is **one-to-many**: the continuous sleeve-cap edge joins
  TWO bodice edges (front armscye curve + back armscye curve). Cap
  segmentation at notch anchors: the front cap segment corresponds to the
  front armscye, the back cap segment to the back armscye; shoulder and
  side endpoints are the shared landmarks.
- Mirror instantiation: the sleeve mirror pair produces left/right
  instances; stitch sets must instantiate per mirror instance
  (`instantiate_for_mirror_pairs` already exists for canonical seams).

## 2. Current hardcoding inventory (what the generalization replaces)

| surface | hardcoded assumption |
|---|---|
| `assemble.rs` `SeamKind` | exactly two variants: `SideSeam`, `Shoulder` |
| `assemble.rs` `assemble_garment` | pieces filtered by centre-back/centre-front boundary roles; others silently skipped |
| `cloth.rs` `PieceBuildResult` | seam data keyed by `SeamKind` (`BTreeMap<SeamKind, ...>`) |
| `cloth.rs` `build_seam_stitch_sets` | two-piece zip: back x front, matched by kind |
| `drape.rs` placement | canonical closure logic (centre-edge sharing, mirror closure) |
| `wrap.rs` fast preview | canonical regions and shoulder alignment |

## 3. Generalization design

**Role-pairing assembly model.** Seam joins derive from pairing rules over
edge/curve roles rather than a hardcoded enum:

- side-seam <-> side-seam across the back/front piece pair (canonical,
  unchanged semantics)
- shoulder <-> shoulder across the back/front piece pair (canonical,
  unchanged semantics)
- armscye <-> armscye: host curves (front-armscye, back-armscye) join the
  attached component cap edge, one-to-many with notch-anchor segmentation

The mechanism is data-driven in that the pairing rules are a table the
assembly consults, not per-kind code paths; extending coverage (collar to
neckline, skirt to waist) adds table entries and consumer validation rather
than new hardcoded kinds. The canonical regression pin: bodice/skirt stitch
sets through the generalized mechanism are bit-identical to today.

**Stitch correspondence.** Per join, per segment: normalized-arc-length
correspondence with the existing ease machinery. One-to-many segmentation
splits the continuous cap edge at notch anchors deterministically; each
segment correspond independently with its host edge. Sample counts derive
from the correspondence plan rather than requiring equal lengths.

**Placement seeding.** Host pieces seed as today (canonical logic
preserved). Attached components seed at their attachment: the sleeve cap
positioned at the armscye, hanging downward — the armless-form v1 behavior
approved in the ticket. Seeds must not require repair beyond the existing
machinery's validated envelope.

**Honesty contract.** Pieces without recognized attachment roles produce
explicit unsupported states in diagnostics; fast preview declares missing
attached components rather than silently omitting them.

## 3a. Sleeve cap anchor structure (measured from ops/transforms.rs)

The cap is authored in the sleeve's local flat coordinates with exact
correspondence landmarks:

| cap anchor | position | roles | host counterpart |
|---|---|---|---|
| S7 | cap top (0, 0) | armscye, notch | shoulder endpoints of BOTH front and back armscye |
| S5 | front notch (x5 < 0) | armscye, notch | front armscye notch anchor |
| S9 | back notch (x9 > 0) | armscye, notch | back armscye notch anchor |
| S11 | front side endpoint | armscye | front armscye side anchor |
| S12 | back side endpoint | armscye | back armscye side anchor |

Segment correspondence (cap lengths derive from host spans plus deliberate
authored ease, so the cloth distributes real ease rather than geometric
mismatch):

- cap S11-S5 (front lower) <-> front armscye side-to-notch
- cap S5-S7 (front upper) <-> front armscye notch-to-shoulder
- cap S7-S9 (back upper) <-> back armscye shoulder-to-notch
- cap S9-S12 (back lower) <-> back armscye notch-to-side

The host anchors come from `armscye_anchors` (shoulder/notch/side per
front-armscye and back-armscye curve). The segmentation design is therefore
fully determined by authored data: no inference, no geometric guessing.

## 3c. Armscye join design — measured authored landscape (increment 2 baseline)

Measured from `data/patterns/bodice.json` and the sleeve op construction:

**Host armscye structure.** Back curve `back armscye` (roles `armscye`,
`back-armscye`) passes through [11, 16, Back Armscye Inset, 32] walking
shoulder-to-side. Front curve `front armscye` (roles `armscye`,
`front-armscye`) passes through [32, Front Armscye Inset, 31, 30] walking
side-to-shoulder. Landmark anchors by combined point roles: `shoulder+armscye`
(points 30 front / 11 back), `notch+armscye` (31 front / 16 back),
`side-seam+armscye` (32 — the shared junction where front and back curves
meet at the side seam).

**Sleeve cap structure.** One continuous cap edge with landmarks: S11/S12
endpoints (roles `sleeve+armscye`), S5/S7/S9 notch landmarks
(`sleeve+armscye+notch`). The piece boundary walks the cap in reverse order
(p12 → p9 → p7 → p5 → p11). Cap segment lengths are geometrically derived
from host spans: |S5-S7| = front_upper + ease, |S7-S9| = back_upper + ease,
x11/x12 extend by front_lower-3 / back_lower-3.

**The ring correspondence.** When the garment is assembled, front and back
armscye curves form one continuous ring closed by the shoulder join
(30 ↔ 11) and the side join (32 ↔ 32): 32 → 31 → 30 ‖ 11 → 16 → 32. The
cap ring maps onto it: S11/S12 ↔ the side junction 32, S5 ↔ front notch 31,
S7 ↔ the shoulder junction, S9 ↔ back notch 16. Segmentation: S11-S5 ↔
front lower (32→31), S5-S7 ↔ front upper (31→30), S7-S9 ↔ back upper
(11→16), S9-S12 ↔ back lower (16→32).

**The front/back discrimination gap.** Cap notch points carry no front/back
role discriminator — the op knows x5 < 0 is front by construction, but that
convention is not authored into the data. Host notch styles do not provide
the pairing either (both host notch points are single; the side junction 32
is double). Measured options: geometric heuristics (fragile), length matching
(ambiguous when front/back uppers are similar), or authored roles. DESIGN
DECISION: the sleeve op authors its attachment semantics — S5 and S9 gain
`front-armscye`/`back-armscye` roles respectively. Roles are free-form
strings in the existing schema, so this is data enrichment within the op,
not a schema amendment. The ops golden fixtures regenerate with the enriched
output as an intentional documented change.

**Sleeve underarm join.** The sleeve piece carries two `sleeve+side-seam`
underarm edges (p11→p14, p12→p15) that stitch to EACH OTHER forming the
sleeve tube — an intra-piece join. v1 must handle it for physical
correctness; the join model needs same-piece pairing.

**Join topology generalization.** Canonical joins are pairwise two-piece
zips. The armscye join is the first ring join: a component edge mapping onto
a continuous ring segmented across host pieces at authored landmarks. The
neckline/collar join is structurally identical (validating the generality).
Pairing rules must distinguish host-vs-component: front and back armscye do
not join each other — without a sleeve they are free edges, not an error.

## 3b. Implementation plan with measured hazards

**Increment 1 — role-keyed seam spans, bit-identical canonical output.**
Replace `SeamKind`-keyed extraction with role-string-keyed spans driven by
an ordered pairing table. CRITICAL ORDERING HAZARD: `BTreeMap<SeamKind>`
iterates SideSeam-then-Shoulder (enum declaration order), and insertion
order into piece boundaries determines mesh vertex ordering — naive string
keys iterate "shoulder"-then-"side-seam" alphabetically, which silently
breaks bit-identical output. The key must carry the table position:
`SeamKey { table_order, role }` ordered by table_order first, with the
canonical table ["side-seam", "shoulder"] matching current enum order
exactly. The canonical regression pin is the bitwise determinism suite
plus golden fixtures.

Surface inventory for the refactor: cloth.rs (17 uses), wrap.rs (12),
assemble.rs (10), tests/preview.rs. `SeamKind` is ts-exported but unused
in client code — binding regeneration is mechanical. wrap.rs fast preview
keeps canonical behavior per ticket scope.

**Increment 2 — one-to-many stitch correspondence.** Generalize
`build_seam_stitch_sets` from the two-piece zip to join-oriented
correspondence: a join collects span endpoints across pieces by pairing
rule, segments continuous edges at notch anchors (table-driven per join
kind), and correspondences per segment with the existing normalized
arc-length ease machinery. The armscye join is the first consumer:
cap segments S11-S5/S5-S7/S7-S9/S9-S12 to front/back host edges per the
anchor map in section 3a.

**Increment 3 — sleeve mesh + placement + drape.** Sleeve pieces flow
through mesh generation (no centre-role filtering — pieces participate by
attachment, not by canonical region), placement seeds at the armscye
attachment hanging down, drape validation to equilibrium with the \#73
choreography unchanged.

**Increment 4 — diagnostics honesty + validation + evidence.** Per-piece
placement/stitch status, explicit unsupported states, fast-preview
declaration of unrepresented components, negative-case suite.

## 3d. Join engine implementation state (as built)

The stitch correspondence is now join-oriented end to end:

**PairwiseJoin is the unit of correspondence.** Two spans that sew together
plus the shared normalized-arc-length fraction ladder. Endpoints are piece
ids, not canonical regions — the same structure covers cross-piece seams
and intra-piece joins (the sleeve underarm tube) without special cases.

**Multi-span extraction with circular run detection.** A piece can carry
several disjoint spans of one role. Runs are detected circularly (the
boundary is a loop) and rotated to correct geometric concatenation order —
fixing a latent defect where wrapping runs would have concatenated in array
order. Canonical garments produce exactly one span per role — bit-identical
output preserved.

**Pairing rules are role-driven table data.** `PairingRule::CrossPiece`
(exactly one span on each of exactly two distinct pieces) for canonical
seams; `PairingRule::IntraPiece` (exactly two spans on one piece) for the
underarm. Cardinality violations are ambiguity errors — the negative-fixture
validation moved from extraction to join formation where it belongs, since
non-contiguous spans are now legitimate data. Measured fixture detail:
breaking contiguity in a circular boundary requires TWO gaps — one gap is
still one continuous arc.

**Sleeve underarm re-authored.** The underarm edges carry `sleeve+underarm`
instead of `sleeve+side-seam` — they are the sleeve tube seam, not the
garment side seam. This removes the pairing collision where sleeve edges
would wrongly join the bodice side seam.

**Endpoint ordering explicit.** Back region leads cross-piece joins,
preserving the historical a=back/b=front assignment exactly rather than
relying on definition order.

## 4. Open implementation questions (to resolve during implementation)

- Exact orientation/direction correspondence rules for cap-to-armscye
  segments (which end is up, how mirror flips orientation).
- Whether collar-to-neckline joins fit the same one-to-many table shape
  (expected yes; validated when collars become the second consumer).
- Placement seed geometry for a hanging sleeve cap — initial flat-pattern
  orientation vs armscye tangent alignment.

## 4. Increment 2 implementation state (as of f6cb118)

Landed and verified:

- **Intra-piece joins work end-to-end.** The sleeve underarm tube stitches
  through mesh generation with both mirror instances. Three root causes
  were fixed: (a) the sleeve piece boundary inlined its edges as point
  copies, orphaning the authored segments/curves that carry the roles -
  the boundary now references the authored entities with explicit reversal;
  (b) `ClothStitchKind` was a closed enum that could not classify new
  joins - stitch set identity is now the role string, with the dart
  exclusion in drape hinge templates gone structural (`dart_tip_point`);
  (c) mesh generation keyed seam vertices/lengths/fractions by role alone,
  so two same-role spans on one piece collapsed onto each other and paired
  vertices with themselves - all four maps are now keyed by span index,
  threaded through `PairwiseJoin` as span identity.

- **Canonical regression pin holds** through all of it: cloth goldens
  bit-identical, full kernel suite green. The sort key for stitch sets
  reproduces the historical enum-discriminant order exactly (darts first,
  then SEAM_ROLES table order).

Remaining in increment 2: the armscye ring join (one-to-many). The design
is set: the continuous cap ring stitches to the front+back armscye halves,
segmented at the authored notch landmarks (single=front, double=back,
top=shoulder junction), with per-segment normalized-arc-length ease. The
output decomposes naturally into two pairwise stitch sets - sleeve-front
and sleeve-back - but the fraction correspondence is piecewise with knots
at the landmarks rather than the uniform shared fractions pairwise joins
use today. Landmark positions must coincide with mesh vertices, which the
span-index insertion machinery already guarantees for span endpoints.

## 5. Increment 3 investigation state (solver divergence diagnosis)

Measured chain of evidence, bodice+sleeve at 25mm mesh:

1. Naive torso-wrap placement: initial stitch mismatch mean 99.8mm, max
   257mm; solver explodes within the first steps (velocities ~1e8 mm/s).
2. Stitch-anchored cap seeding plus shell projection: mismatch mean 16.3mm.
   Still explodes. Root-caused the residual to the nearest-cap-point angular
   heuristic: underarm vertices slip along the ring near the junction, where
   the ring tangent runs front-to-back, so small slippage becomes 75mm of
   depth separation in the underarm columns.
3. Width-indexed seeding (angular coordinate from the sleeve crosswise axis,
   underarm columns clamped to the junction endpoints): mismatch mean 2.4mm,
   max 26.8mm - and the worst remaining pairs are canonical dart stitches,
   not sleeve stitches. The seed is good.
4. Explosion persists regardless. Bisection with per-role stitch kill
   switches: armscye disabled - explodes; underarm disabled - explodes;
   BOTH disabled (free-floating sleeve) - explodes. Hinges disabled -
   explodes identically. Conclusion: the divergence is not in any stitch
   constraint or hinge. It is the seed deformation itself.
5. Physical diagnosis: the hanging-tube seed squeezes the sleeve biceps
   width (~350mm flat) onto the armhole ring cross-section - up to 40%
   compression in the initial state. XPBD stretch constraints are symmetric
   and stiff (compliance 1e-6): they resist compression exactly as hard as
   tension, but real fabric buckles. The solver cannot represent buckling,
   so the stored compression energy detonates the first iterations.

Consequence for the design: the tube seed must be approximately isometric.
Only the cap edge is shaped to the armhole ring; below the cap the sleeve
tube has its own width as circumference. The correct seed rows the sleeve
along its grainline, wrapping each row's width around a hanging tube whose
circumference matches the row width, blended into the exact ring anchors
at the cap edge. Debug instrumentation (DAISY_DEBUG_STITCHES stitch dump,
DAISY_DISABLE_STITCH_ROLES kill switch, DAISY_DISABLE_HINGES) remains in
the tree, env-gated and inert by default.

### Seeding resolution: the cylindrical wrap (commit 5a5a73f)

The isometric-tube iteration chain, each step measured on the probe:

1. Row-fraction tube wrapping with exact-anchor cap blend: compression
   eliminated (0.6% of edges compressed over 2%, same as the converging
   bodice baseline) but the solver still exploded. Key negative result:
   COMPRESSION WAS NEVER THE DISCRIMINATOR. The canonical bodice starts at
   the same compressed fraction and converges; the difference was positive
   stretch - mean+ 8.1% vs 2.9%, p95 33.6% vs 16.2%, max 7666% vs 73%.
2. Worst-edge instrumentation (owner piece + flat coordinates + seed
   internals) isolated the spikes to mesh neighbours flung apart by
   discontinuities in the width-indexed parameterization itself: ray-cast
   fallback rows (22 of 457 vertices, fixed with half-open scanline
   rules), cap-width hook reversals (2 reversals clamped monotonic), and
   finally the fundamental defect - horizontal rows through the non-convex
   cap jump from 95mm to 389mm width over a few millimetres of height, so
   row-relative width fractions swing wildly between adjacent rows and
   fling mesh neighbours to opposite sides of the tube.
3. The cap polyline dump then refuted the entire width-keyed premise: the
   canonical cap curve runs nearly vertical for long stretches (flat x
   holds at ~24.5mm while y drops 32 -> 53 -> 71), so width does not
   parameterize the cap at all and no width-keyed lookup can be sound.
4. Replacement: cylindrical wrap of the flat sheet itself - flat x as arc
   position on a fixed cylinder (radius = cap arc length / 2pi, so the cap
   edge closes the circle exactly), flat y as height. Exact isometry of
   the sheet interior by construction; no cap lookups anywhere. Winding
   sign and angular/height offsets are fitted against the ring anchors
   empirically; the cap correspondence is carried by an euclidean-distance
   anchor blend over the top 80mm alone.

Measured outcome on the full 2000-step probe:

- initial strain mean+ 4.2%, p95 30.5%, max 153% (was 8.1% / 33.6% /
  7666%; converging bodice baseline 2.9% / 16.2% / 73%)
- final max velocity 27 mm/s - solver stable for the first time (was
  ~1e8 mm/s)
- final stitch separation mean 5.7mm, p95 22.6mm, max 77.9mm (was mean
  68 metres)
- equilibrium not yet reached inside the 2000-step budget; initial stitch
  mismatch regressed to mean 24mm / max 125mm because cap placement is
  now approximate (mean-fitted offsets) rather than exact-anchored

Open questions for convergence: whether the system is slowly settling or
trapped oscillating (velocity time series), which stitch pairs hold the
78mm residual, and whether the blend-zone morph or shell projection is
fighting the stitch constraints.

### End-to-end equilibrium reached (experiment, 4000-step budget)

With DAISY_DRAPE_MAX_STEPS=4000 the probe reaches **Equilibrium at step
2108**: final penetration zero, final stitch separation mean 5.7mm / max
77.9mm, final strain p95 8.4%. The velocity time series shows monotone
settling after the release-stage transition spike (765 mm/s at step 800,
92 at 1200, 40 at 1400, 30 at 1600) — the system was never trapped, just
slower than the 2000-step probe budget. The remaining hot edges in the
time series are degenerate near-zero-rest-length edges (rest < 0.05mm,
strain percentages meaningless) that also exist in canonical pieces.

Known residuals under investigation:

- max stitch separation 77.9mm — identified systematic defect: the wrap
  radius derives from the cap arc length (475mm, R=75.6mm) while the
  sleeve flat x-span is 389mm, so the tube ends sit 86mm of arc apart and
  the underarm seam can never close. Radius should close the tube at the
  biceps width instead.
- max excess strain 65mm localized (p95 excess only 1.8mm).
- equilibrium at 2108 steps versus the default 2400 budget is marginal.

### Junction-closure experiment matrix (negative results, decisive)

Four parallel arms against the sleeve probe (DAISY_SEED_RADIUS_SCALE x
stitching-stage budget, 4500-step cap, DAISY_DEBUG_STITCHES worst-pair
capture):

| arm | radius scale | stitch/release steps | result |
|-----|--------------|----------------------|--------|
| S90  | 0.90 (R=68mm, 38mm arc gap)  | 240/240 (default) | exploded — separations ~1e5mm across all stitch roles |
| S819 | 0.819 (R=62mm, exactly closed) | 240/240 | exploded — same signature |
| S819LONG | 0.819 | 480/480 | exploded — budget does not rescue closure |
| S100LONG | 1.0 (R=75.6mm, proven open) | 480/480 | no explosion, but IncompleteStepLimit — and the junction gap WORSENED: worst underarm pair 106.8mm vs 78mm in the proven default-stage run |

Conclusions:

1. **Any approach toward a closed tube cross-section explodes**, even a
   38mm residual arc gap (S90), even with doubled stitching budget
   (S819LONG). Combined with the earlier free-floating-sleeve result
   (zero stitches, still explodes), this confirms the failure is
   mechanical frustration of a closed stiff loop in XPBD: symmetric
   stretch constraints cannot represent yarn compression, so the loop
   cannot buckle or collapse, and the bending/stretch/stitch constraint
   competition has no energy-minimizing configuration.
2. **The junction gap in the open configuration is equilibrium physics,
   not a seed artifact.** The same open seed with doubled stitching ends
   at 107mm versus 78mm with default stages — the gap is set by the
   gravity/contact balance of a tube hanging unsupported beside the
   torso, and no seeding change can move it.
3. Physical interpretation: on a real armless torso form a sewn sleeve
   does not hold a tube shape at all — the tube collapses flat into a
   double layer against the body (exactly the buckling XPBD cannot
   represent). Meaningful sleeve draping requires the form to support
   the tube from inside — i.e. arms. The closed tube radius (R=62mm) is
   the correct wrap radius for a sleeve encircling an arm of roughly
   50-55mm radius, and contact with the arm is what stabilizes the
   closed loop against the frustration that destroys it on the armless
   form.

The junction residual (~78mm worst-pair at the underarm, ~70mm on the
adjacent armscye stitch, rest of garment 18-36mm) is therefore a **form
limitation, not a seeding or solver-stability defect**. The remaining
fix is arm-capable dress forms — a form-geometry architecture change,
not an increment-3 seeding iteration.
