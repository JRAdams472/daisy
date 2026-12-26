import { writeFileSync, mkdirSync } from 'node:fs';
import { describe, it } from 'vitest';
import { evaluateDocument } from '../../parametric/evaluate';
import { createBodiceBlockDocument } from '../../blocks/bodice';
import { createSkirtBlockDocument } from '../../blocks/skirt';
import { createTrouserBlockDocument } from '../../blocks/trouser';
import { DesignOp, applyDesignOps } from '../ops';

const BODICE_12 = {
  bust: 880, waist: 680, hip: 920, backWaistLength: 410, hipDepth: 206,
  armscyeDepth: 210, neckSize: 370, shoulder: 122.5, backWidth: 344,
  dart: 70, chest: 324, sizeIndex: 12, sleeveLength: 585, standHeight: 30,
};
const SKIRT_12 = { waist: 680, hip: 960, hipDepth: 206, skirtLength: 600 };
const TROUSER_12 = {
  waist: 680, hip: 940, hipDepth: 206, bodyRise: 280, waistToFloor: 1040, trouserBottom: 220,
};

const BODICE_LARGE = {
  bust: 1240, waist: 1120, hip: 1280, backWaistLength: 435, hipDepth: 220,
  armscyeDepth: 230, neckSize: 430, shoulder: 132.5, backWidth: 480,
  dart: 100, chest: 450, sizeIndex: 24, sleeveLength: 600, standHeight: 35,
};
const SKIRT_LARGE = { waist: 1120, hip: 1340, hipDepth: 220, skirtLength: 620 };
const TROUSER_LARGE = {
  waist: 1120, hip: 1320, hipDepth: 220, bodyRise: 300, waistToFloor: 1060, trouserBottom: 240,
};

interface CaseSpec {
  name: string;
  base: 'bodice' | 'skirt' | 'trouser';
  ops: Array<{ kind: string; params: Record<string, unknown> }>;
  v1Ops?: Array<{ kind: string; params: Record<string, unknown> }>;
}

const CASES: CaseSpec[] = [
  { name: 'waist-darts', base: 'bodice', ops: [{ kind: 'bodiceWaistDarts', params: {} }] },
  { name: 'sleeve', base: 'bodice', ops: [{ kind: 'sleeve', params: {} }] },
  {
    name: 'neckline', base: 'bodice',
    ops: [{ kind: 'neckline', params: { frontDropMm: 110, frontWidthMm: 65, backDropMm: 30, backWidthMm: 20 } }],
  },
  { name: 'neckline-clamped', base: 'bodice', ops: [{ kind: 'neckline', params: { frontWidthMm: 500 } }] },
  { name: 'stand-collar', base: 'bodice', ops: [{ kind: 'standCollar', params: {} }] },
  { name: 'flat-collar', base: 'bodice', ops: [{ kind: 'flatCollar', params: {} }] },
  { name: 'ruffle', base: 'skirt', ops: [{ kind: 'ruffle', params: { piece: 'Back' } }] },
  { name: 'slit', base: 'skirt', ops: [{ kind: 'slit', params: { piece: 'Back' } }] },
  { name: 'box-pleat', base: 'skirt', ops: [{ kind: 'boxPleat', params: { piece: 'Back' } }] },
  {
    name: 'slit-then-box', base: 'skirt',
    ops: [{ kind: 'slit', params: { piece: 'Back' } }, { kind: 'boxPleat', params: { piece: 'Back' } }],
  },
  {
    name: 'box-then-slit', base: 'skirt',
    ops: [{ kind: 'boxPleat', params: { piece: 'Back' } }, { kind: 'slit', params: { piece: 'Back' } }],
  },
  {
    name: 'bodice-compose', base: 'bodice',
    ops: [
      { kind: 'bodiceWaistDarts', params: {} },
      { kind: 'neckline', params: { frontDropMm: 35, frontWidthMm: 10, backDropMm: 10, backWidthMm: 5 } },
      { kind: 'sleeve', params: { sizeIndex: 12 } },
      { kind: 'standCollar', params: {} },
    ],
  },
  {
    name: 'sleeve-ruffle', base: 'bodice',
    ops: [{ kind: 'sleeve', params: {} }, { kind: 'ruffle', params: { piece: 'Sleeve', fullness: 1.5, depthMm: 40 } }],
  },
  {
    // v1 shiftPoints is label-targeted; Daisy is roles-targeted. The fixture
    // stores the Daisy invocation in `ops`; `v1Ops` is the oracle invocation
    // over the exact labels the Daisy role scope resolves to.
    name: 'shift-points-hem', base: 'trouser',
    ops: [{ kind: 'shiftPoints', params: { pieces: ['Front', 'Back'], pointRoles: ['hem'], dxMm: 6, dyMm: 25 } }],
    v1Ops: [{ kind: 'shiftPoints', params: { labels: ['12', '14', '26', '28', 'Hem Dip'], dxMm: 6, dyMm: 25 } }],
  },
];

function makeBase(base: CaseSpec['base'], sizeIndex: number) {
  if (base === 'bodice') return createBodiceBlockDocument({ sizeIndex });
  if (base === 'skirt') return createSkirtBlockDocument();
  return createTrouserBlockDocument({ sizeIndex });
}

function extract(profile: string, bodiceM: Record<string, number>, skirtM: Record<string, number>, trouserM: Record<string, number>) {
  const out = {
    profile,
    cases: [] as unknown[],
  };
  for (const spec of CASES) {
    const measurements = spec.base === 'bodice' ? bodiceM : spec.base === 'skirt' ? skirtM : trouserM;
    const ctx = { measurements, units: 'metric' as const };
    const sizeIndex = measurements.sizeIndex ?? 12;
    const substitute = (list: Array<{ kind: string; params: Record<string, unknown> }>) =>
      list.map((o) => ({
        kind: o.kind,
        params: typeof o.params.sizeIndex === 'number' ? { ...o.params, sizeIndex } : o.params,
      }));
    const profileOps = substitute(spec.ops);
    const oracleOps = substitute(spec.v1Ops ?? spec.ops);
    const ops: DesignOp[] = oracleOps.map((o, i) => ({ id: `op-${i}`, kind: o.kind, params: o.params }));
    const result = applyDesignOps(makeBase(spec.base, sizeIndex), ops, ctx);
    const evaluated = evaluateDocument(result.doc, measurements, { units: 'metric' });
    const points: Record<string, { x: number; y: number }> = {};
    for (const entity of Object.values(evaluated.doc.entities)) {
      if (entity.kind !== 'point' || entity.label === undefined) continue;
      points[entity.label] = { x: entity.x, y: entity.y };
    }
    (out.cases as unknown[]).push({
      name: spec.name,
      base: spec.base,
      measurements,
      ops: profileOps,
      points,
      errors: evaluated.errors,
    });
  }
  return out;
}

describe('extract golden op fixtures', () => {
  it('writes size12 and large fixtures', () => {
    mkdirSync('C:/wip/Daisy/data/golden', { recursive: true });
    writeFileSync(
      'C:/wip/Daisy/data/golden/ops-size12.json',
      JSON.stringify(extract('size12', BODICE_12, SKIRT_12, TROUSER_12), null, 1),
    );
    writeFileSync(
      'C:/wip/Daisy/data/golden/ops-large.json',
      JSON.stringify(extract('large', BODICE_LARGE, SKIRT_LARGE, TROUSER_LARGE), null, 1),
    );
  });
});
