// What the classic AlmostTakeoff's Export CSV writes in an export layout of your own (engine/exportlayout.js
// layoutCsv, checkLayout, layoutFields, layoutFileName; the fill-ins of src/io/templates.js), for the Rust port to be
// held to (crates/exports/tests/layout.rs): the standard layout and three of a person's own (sections taken out, put
// in another order, columns renamed and switched off, top lines with fill-ins, a damaged one) on the made-up sets.
//   tests/fixtures/layout-walk.json   { layouts: [...], cases: [{ set, layout, values, fields, fileName, csv, checked }] }
// Run: node tools/layout-walk.mjs [engineRoot] [outFile]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const ROOT = process.argv[2] || process.env.ALMOSTCAD_SRC || (console.error('usage: node tools/layout-walk.mjs <AlmostCAD JavaScript source folder> (or set ALMOSTCAD_SRC to it)'), process.exit(1));
const OUT = process.argv[3] || path.join(here, '..', 'tests', 'fixtures', 'layout-walk.json');
const imp = (p) => import(pathToFileURL(path.join(ROOT, p)).href);
const pdfjs = await imp('node_modules/pdfjs-dist/legacy/build/pdf.mjs');
const { readSet } = await imp('src/jdtakeoff/engine/index.js');
const { designTakeoff } = await imp('src/jdtakeoff/engine/exports.js');
const { standardLayout, checkLayout, layoutFields, layoutFileName, layoutCsv } = await imp('src/jdtakeoff/engine/exportlayout.js');

const FIX = path.join(ROOT, 'test', 'fixtures', 'jdtakeoff');
const RULE_SETS = fs.readFileSync(path.join(here, '..', 'tests', 'fixtures', 'rule-sets.txt'), 'utf8').split(/\s+/).filter(Boolean);
const pdfOf = (name) => (RULE_SETS.includes(name) ? path.join(here, '..', 'tests', 'pdf', `${name}.pdf`) : path.join(FIX, `${name}.pdf`));
const SETS = ['sample-set', 'sample-set-rev', 'arch-rcp', 'rules-ducts', 'rules-tags'];

const std = standardLayout();
const estimate = {
  title: ['[Job Name] ESTIMATE', 'Estimator: [Estimator]', '', 'Bid #[Bid No]'],
  fileName: '[Job Name] estimate [Bid No]',
  sections: [
    { key: 'runs', on: true, title: 'DUCT FOR [Job Name]', columns: [{ key: 'size', label: 'Duct size', on: true }, { key: 'length', label: 'Feet', on: true }, { key: 'id', label: 'Line', on: false }, { key: 'sys', label: 'Sys', on: true }] },
    { key: 'bySize', on: true, title: 'BY SIZE', columns: [{ key: 'length', label: 'Ft', on: true }, { key: 'size', label: 'Size', on: true }] },
    { key: 'devices', on: true, title: 'GRILLES', columns: [{ key: 'tag', label: 'Mark' }, { key: 'cfm', label: 'Airflow', on: true }] },
    { key: 'sheets', on: false, title: 'SHEETS', columns: [] },
    { key: 'notes', on: true, title: 'READ ME', columns: [] },
  ],
};
const lean = { title: [], fileName: '', sections: [{ key: 'schedules', on: true }, { key: 'vavs', on: true, title: '', columns: [{ key: 'inlet', label: 'Inlet size', on: true }, { key: 'nope', label: 'x' }] }, { key: 'vavs', on: false }, { key: 'bogus' }] };
const damaged = { title: 'not a list', sections: 'none' };
const LAYOUTS = [std, estimate, lean, damaged];
const VALUES = [{ 'Job Name': 'Sample Job', Date: '11/30/2026' }, { 'Job Name': 'Sample Job', Estimator: 'A. Person', 'Bid No': '12' }, {}, {}];

const out = { note: 'made by tools/layout-walk.mjs: the classic exportlayout.js on made-up sets', root: path.basename(ROOT), layouts: LAYOUTS, cases: [] };
for (const name of SETS) {
  const result = await readSet(new Uint8Array(fs.readFileSync(pdfOf(name))), { pdfjs });
  const file = `${name}.pdf`;
  const designs = result.plans.map((p) => designTakeoff(result, p, { file }));
  LAYOUTS.forEach((l, i) => {
    const checked = checkLayout(l);
    let csv = null, error = null;
    try { csv = layoutCsv(result, l, VALUES[i], { file, designs }); } catch (err) { error = String(err.message || err); }
    out.cases.push({ set: name, layout: i, values: VALUES[i], checked, fields: checked ? layoutFields(checked) : [], fileName: checked ? layoutFileName(checked, VALUES[i], file) : '', csv, error });
  });
  console.log(name, 'plans', result.plans.length);
  result.close?.();
}
fs.writeFileSync(OUT, JSON.stringify(out, null, 1));
