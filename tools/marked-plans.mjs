// What the classic engine reads when the reviewer has marked plans on a set's sheets (Read a Duct Plan: a box dragged
// round a plan and its scale, kept in the review's `sheetPlans`), for the Rust port to be held to
// (crates/review/tests/marked.rs): the classic readSet run with sheetPlans on made-up sets, and the review's lists built
// from that reading (ui/model.js buildModel) - the sheets and their views, the plan views read, the set's notes, the rows.
//   tests/fixtures/marked-plans.json   { cases: [{ set, sheetPlans, sheets, plans, flags, model }] }
// Run: node tools/marked-plans.mjs [engineRoot] [outFile]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const ROOT = process.argv[2] || process.env.ALMOSTCAD_SRC || (console.error('usage: node tools/marked-plans.mjs <AlmostCAD JavaScript source folder> (or set ALMOSTCAD_SRC to it)'), process.exit(1));
const OUT = process.argv[3] || path.join(here, '..', 'tests', 'fixtures', 'marked-plans.json');
const imp = (p) => import(pathToFileURL(path.join(ROOT, p)).href);
const pdfjs = await imp('node_modules/pdfjs-dist/legacy/build/pdf.mjs');
const { readSet } = await imp('src/jdtakeoff/engine/index.js');
const { buildModel, cleanSheetPlans } = await imp('src/jdtakeoff/ui/model.js');

const FIX = path.join(ROOT, 'test', 'fixtures', 'jdtakeoff');
const RULE_SETS = fs.readFileSync(path.join(here, '..', 'tests', 'fixtures', 'rule-sets.txt'), 'utf8').split(/\s+/).filter(Boolean);
const pdfOf = (name) => (RULE_SETS.includes(name) ? path.join(here, '..', 'tests', 'pdf', `${name}.pdf`) : path.join(FIX, `${name}.pdf`));

const plan = (box, ptPerFt, scale, title) => ({ box, ptPerFt, scale, title, t: '2026-11-30T12:00:00.000Z' });
const CASES = [
  // a plan with no scale read anywhere: read as marked, its name given
  { set: 'sample-set-noscale', sheetPlans: { 2: [plan([60, 60, 2200, 1500], 9, '1/8" = 1\'-0"', 'HVAC PLAN')] } },
  // a plan read already: the marked box takes its place (the engine's view gives way), its name the sheet's title
  { set: 'sample-set', sheetPlans: { 2: [plan([0, 40, 2250, 1550], 9, '1/8" = 1\'-0"', '')] } },
  // the same box at another scale: the plan read at the scale given
  { set: 'sample-set', sheetPlans: { 2: [plan([0, 40, 2250, 1550], 18, '1/4" = 1\'-0"', 'PLAN AT 1/4')] } },
  // a sheet drawn turned: a box round part of the plan
  { set: 'sample-set-r90', sheetPlans: { 2: [plan([0, 40, 1200, 1550], 9, '1/8" = 1\'-0"', 'WEST HALF')] } },
  // two plans marked on one sheet, and a schedule sheet marked as a plan
  { set: 'rules-ducts', sheetPlans: { 2: [plan([0, 0, 1300, 1600], 18, '1/4" = 1\'-0"', 'LEFT'), plan([1300, 0, 2600, 1600], 18, '1/4" = 1\'-0"', 'RIGHT')], 3: [plan([100, 100, 900, 700], 9, '', 'SCHEDULE AREA')] } },
];

const out = { note: 'made by tools/marked-plans.mjs: the classic readSet with sheetPlans, and buildModel of that reading', root: path.basename(ROOT), cases: [] };
for (const c of CASES) {
  const bytes = new Uint8Array(fs.readFileSync(pdfOf(c.set)));
  const sheetPlans = cleanSheetPlans(c.sheetPlans);
  const result = await readSet(bytes, { pdfjs, sheetPlans });
  const file = `${c.set}.pdf`;
  const m = buildModel(result, { file });
  out.cases.push({
    set: c.set,
    sheetPlans: c.sheetPlans,
    sheets: result.sheets.map((s) => ({ n: s.n, number: s.number, kind: s.kind, planWhy: s.planWhy || '', views: (s.views || []).map((v) => ({ title: v.title, scale: v.scale, ptPerFt: v.ptPerFt ?? null, manual: !!v.manual, box: [v.x0, v.y0, v.x1, v.y1] })) })),
    plans: result.plans.map((p) => ({ page: p.page, sheet: p.sheet, view: { title: p.view.title, scale: p.view.scale, manual: !!p.view.manual, box: p.view.box ?? null }, region: p.region, runs: p.runs.length, devices: p.devices.length, rooms: p.rooms.length, vavs: p.vavs.length })),
    flags: result.flags,
    model: {
      sheets: m.sheets.map((s) => ({ n: s.n, number: s.number, kindWord: s.kindWord, read: s.read, chars: s.chars })),
      lists: m.lists.map((l) => ({
        id: l.id, group: l.group, kind: l.kind, label: l.label, title: l.title, unit: l.unit, sheets: l.sheets, columns: l.columns.map((k) => k.key),
        rows: l.rows.map((r) => ({ id: r.id, label: r.label, page: r.page ?? null, sheet: r.sheet, plan: r.plan ?? null, status0: r.status0, why: r.why, cells: r.cells, fields: r.fields.map((f) => ({ key: f.key, type: f.type, rule: f.rule ?? null })), box: r.box ?? null })),
      })),
    },
  });
  console.log(c.set, 'plans', result.plans.map((p) => `${p.page}:${p.view.title}${p.view.manual ? '*' : ''}:${p.runs.length}`).join(' '), 'rows', m.lists.reduce((a, l) => a + l.rows.length, 0));
  result.close?.();
}
fs.writeFileSync(OUT, JSON.stringify(out, null, 1));
