// What the classic AlmostTakeoff's Compare With Earlier Set finds between two readings (engine/compare.js compareSets,
// the Changes list ui/model.js changesList builds from them, and Export Changes CSV's changesCsv), for the Rust port
// to be held to (crates/review/tests/compare.rs), on pairs of made-up sets - each set against its revision and back.
//   tests/fixtures/compare-walk.json   { pairs: [{ before, after, changes, counts, list, csv }] }
// Run: node tools/compare-walk.mjs [engineRoot] [outFile]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const ROOT = process.argv[2] || process.env.ALMOSTCAD_SRC || (console.error('usage: node tools/compare-walk.mjs <AlmostCAD JavaScript source folder> (or set ALMOSTCAD_SRC to it)'), process.exit(1));
const OUT = process.argv[3] || path.join(here, '..', 'tests', 'fixtures', 'compare-walk.json');
const imp = (p) => import(pathToFileURL(path.join(ROOT, p)).href);
const pdfjs = await imp('node_modules/pdfjs-dist/legacy/build/pdf.mjs');
const { readSet } = await imp('src/jdtakeoff/engine/index.js');
const { compareSets, changesCsv } = await imp('src/jdtakeoff/engine/compare.js');
const { changesList } = await imp('src/jdtakeoff/ui/model.js');

const FIX = path.join(ROOT, 'test', 'fixtures', 'jdtakeoff');
const RULE_SETS = fs.readFileSync(path.join(here, '..', 'tests', 'fixtures', 'rule-sets.txt'), 'utf8').split(/\s+/).filter(Boolean);
const pdfOf = (name) => (RULE_SETS.includes(name) ? path.join(here, '..', 'tests', 'pdf', `${name}.pdf`) : path.join(FIX, `${name}.pdf`));
const PAIRS = [['sample-set', 'sample-set-rev'], ['sample-set-rev', 'sample-set'], ['sample-set', 'sample-set-noscale'], ['sample-set', 'sample-set-tbscale'], ['rules-ducts', 'rules-tags'], ['sample-set', 'sample-set']];

const cache = new Map();
const read = async (name) => {
  if (!cache.has(name)) cache.set(name, await readSet(new Uint8Array(fs.readFileSync(pdfOf(name))), { pdfjs }));
  return cache.get(name);
};
const out = { note: 'made by tools/compare-walk.mjs: the classic compareSets, changesList and changesCsv on made-up sets', root: path.basename(ROOT), pairs: [] };
for (const [a, b] of PAIRS) {
  const before = await read(a), after = await read(b);
  const { changes, counts } = compareSets(before, after);
  const list = changesList(changes, { file: `${a}.pdf` });
  out.pairs.push({
    before: a, after: b,
    changes: changes.map((c) => ({ id: c.id, group: c.group, kind: c.kind, sheet: c.sheet ?? '', page: c.page ?? null, old: !!c.old, view: c.view ?? '', what: c.what, box: c.box ?? null })),
    counts,
    list: { title: list.title, sheets: list.sheets, page: list.page, rows: list.rows.map((r) => ({ id: r.id, label: r.label, page: r.page, sheet: r.sheet, box: r.box, cells: r.cells, where: r.where })) },
    csv: changesCsv(changes),
  });
  console.log(a, '->', b, changes.length, JSON.stringify(counts));
}
fs.writeFileSync(OUT, JSON.stringify(out, null, 1));
