// The oracle for building models: runs AlmostCAD's own model reading (src/jdtakeoff/engine/ifc.js, ifcTakeoff.js, and the
// Building Model window's CSV, modelCsv in src/jdtakeoff/ui/app.js) on the made-up models in tests/ifc and writes what it
// read as golden JSON (tests/golden/ifc/<model>.json): the model (its storeys, systems, elements with their sizes, boxes,
// axes, ports and properties, the port links, the warnings), the levels with duct, and each level's takeoff and CSV.
//
//   node tools/dump-ifc-golden.mjs [AlmostCAD JavaScript source folder] [captureDir]
//
// captureDir (tools/ifc-capture.mjs's output) first adds the made-up models AlmostCAD's tests read to tests/ifc: one of
// each, named by the project the model names. Only made-up models: every one is written by AlmostCAD's test fixtures.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { createHash } from 'node:crypto';

const here = path.dirname(fileURLToPath(import.meta.url));
const JDCAD = process.argv[2] || process.env.ALMOSTCAD_SRC || (console.error('usage: node tools/dump-ifc-golden.mjs <AlmostCAD JavaScript source folder> (or set ALMOSTCAD_SRC to it)'), process.exit(1));
const CAPTURE = process.argv[3] || null;
const FIX = path.join(here, '..', 'tests', 'ifc');
const OUT = path.join(here, '..', 'tests', 'golden', 'ifc');
const imp = (p) => import(pathToFileURL(path.join(JDCAD, p)).href);
const { readIfc } = await imp('src/jdtakeoff/engine/ifc.js');
const { ifcStoreys, takeoffFromIfc } = await imp('src/jdtakeoff/engine/ifcTakeoff.js');
// (the window's CSV, taken from its source: app.js draws on the page and cannot be imported here)
const appSrc = fs.readFileSync(path.join(JDCAD, 'src/jdtakeoff/ui/app.js'), 'utf8');
const csvAt = appSrc.indexOf('export function modelCsv(t)');
const csvEnd = appSrc.indexOf('\n}\n', csvAt) + 2;
const modelCsv = new Function(`${appSrc.slice(csvAt, csvEnd).replace('export function', 'return function')}`)();

fs.mkdirSync(FIX, { recursive: true });
fs.mkdirSync(OUT, { recursive: true });

if (CAPTURE) {
  const seen = new Map();
  const slug = (s) => String(s || 'model').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
  const n = new Map();
  for (const f of fs.readdirSync(CAPTURE).filter((x) => x.endsWith('.ifc')).sort()) {
    const text = fs.readFileSync(path.join(CAPTURE, f), 'utf8');
    const pf = path.join(CAPTURE, f.replace(/\.ifc$/, '.params.json'));
    const params = fs.existsSync(pf) ? fs.readFileSync(pf, 'utf8') : null;
    const segs = (text.match(/IFCDUCTSEGMENT\(|IFCFLOWSEGMENT\(/g) || []).length;
    const proj = /IFCPROJECT\([^,]*,[^,]*,'([^']*)'/.exec(text)?.[1] || 'model';
    // (one model with no duct, for the words a model with none gets)
    const key = segs ? `${text.length}-${params ? createHash('md5').update(params).digest('hex') : ''}` : 'no-duct';
    if (seen.has(key) || /synthetic/i.test(proj)) continue;
    seen.set(key, f);
    const base = slug(proj);
    const k = (n.get(base) || 0) + 1;
    n.set(base, k);
    const name = `${base}-${String(k).padStart(2, '0')}`;
    fs.writeFileSync(path.join(FIX, `${name}.ifc`), text);
    if (params) fs.writeFileSync(path.join(FIX, `${name}.params.json`), params);
  }
}

const r9 = (v) => (typeof v === 'number' && Number.isFinite(v) ? Math.round(v * 1e9) / 1e9 : v);
const deep = (v) => (Array.isArray(v) ? v.map(deep) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, deep(x)])) : r9(v));
for (const f of fs.readdirSync(FIX).filter((x) => x.endsWith('.ifc')).sort()) {
  const name = f.replace(/\.ifc$/, '');
  const text = fs.readFileSync(path.join(FIX, f), 'utf8');
  const pf = path.join(FIX, `${name}.params.json`);
  const params = fs.existsSync(pf) ? JSON.parse(fs.readFileSync(pf, 'utf8')) : null;
  const out = { fixture: f };
  try {
    const model = readIfc(text, { params });
    out.model = {
      schema: model.schema, unit: model.unit, storeys: model.storeys, systems: model.systems, links: model.links, warnings: model.warnings,
      elements: model.elements.map((e) => ({ ...e, ports: e.ports.map((p) => ({ ...p })) })),
    };
    const levels = ifcStoreys(model);
    out.levels = levels;
    // (readModelFile's words for a model with no duct)
    if (!levels.length) out.refused = `${f}: no duct in this model${model.warnings.length ? ` (${model.warnings.join('; ')})` : ''}`;
    out.takeoffs = levels.map((lv) => {
      const t = takeoffFromIfc(model, { storey: lv.id, name: `${name} ${lv.name}`, file: f });
      return { level: lv.id, takeoff: t, csv: modelCsv(t) };
    });
  } catch (err) {
    out.error = String(err?.message || err);
  }
  fs.writeFileSync(path.join(OUT, `${name}.json`), `${JSON.stringify(deep(out))}\n`);
  console.log(name, out.error ? `error: ${out.error}` : `${out.levels.length} levels, ${out.model.elements.length} elements`);
}
