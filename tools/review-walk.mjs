// What the classic review screen does when a person goes through the rows, for the Rust port to be held to
// (crates/review/tests/walk.rs): Next to Check (N, Shift+N) and a click on the sheet picking a row. The two methods are
// cut out of the classic page's own source (src/jdtakeoff/ui/app.js: nextToCheck, pickAt) and run on each made-up set's
// review lists (ui/model.js buildModel on the classic engine's reading), so what is held is the classic code itself.
//   tests/fixtures/review-walk.json   per set: the reviews tried (as the review file keeps them), and for each case
//                                     the row Next to Check goes to / the row a click picks
// Run: node tools/review-walk.mjs [engineRoot] [outFile]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const ROOT = process.argv[2] || process.env.ALMOSTCAD_SRC || (console.error('usage: node tools/review-walk.mjs <AlmostCAD JavaScript source folder> (or set ALMOSTCAD_SRC to it)'), process.exit(1));
const OUT = process.argv[3] || path.join(here, '..', 'tests', 'fixtures', 'review-walk.json');
const imp = (p) => import(pathToFileURL(path.join(ROOT, p)).href);
const pdfjs = await imp('node_modules/pdfjs-dist/legacy/build/pdf.mjs');
const { readSet } = await imp('src/jdtakeoff/engine/index.js');
const { buildModel, effective, setItem } = await imp('src/jdtakeoff/ui/model.js');

const FIX = path.join(ROOT, 'test', 'fixtures', 'jdtakeoff');
const RULE_SETS = fs.readFileSync(path.join(here, '..', 'tests', 'fixtures', 'rule-sets.txt'), 'utf8').split(/\s+/).filter(Boolean);
const pdfOf = (name) => (RULE_SETS.includes(name) ? path.join(here, '..', 'tests', 'pdf', `${name}.pdf`) : path.join(FIX, `${name}.pdf`));
const SETS = ['sample-set', 'sample-set-r90', 'sample-set-rev', 'arch-rcp', 'layered', ...RULE_SETS];

/** A method of the classic App cut out of app.js by its first line, as a function taking `this`. */
function method(src, head, imports) {
  const at = src.indexOf(`\n  ${head}`);
  if (at < 0) throw new Error(`app.js has no ${head}`);
  const end = src.indexOf('\n  }\n', at);
  const text = src.slice(at + 3, end + 4);
  // eslint-disable-next-line no-new-func
  return new Function(...Object.keys(imports), `return function ${text}`)(...Object.values(imports));
}
const APP = fs.readFileSync(path.join(ROOT, 'src', 'jdtakeoff', 'ui', 'app.js'), 'utf8');
const toast = () => {};
const nextToCheck = method(APP, 'nextToCheck({ back = false } = {}) {', { effective, toast });
const pickAt = method(APP, 'pickAt(n, x, y) {', {});

/** The page App the two methods run on: the lists, the list shown, the row picked, what they pick. */
function page(model, review, listId, rowId, z = 1) {
  const p = { model, review, listId, rowId, picked: undefined, right: { order: [] }, view: { z } };
  p.pickRow = (id) => { p.picked = id; };
  p.clearRow = () => { p.picked = null; };
  p.identifyAt = () => {};
  return p;
}

const out = { note: 'made by tools/review-walk.mjs from the classic app.js nextToCheck / pickAt', root: path.basename(ROOT), sets: [] };
for (const name of SETS) {
  const bytes = new Uint8Array(fs.readFileSync(pdfOf(name)));
  const result = await readSet(bytes, { pdfjs });
  const model = buildModel(result, { file: `${name}.pdf` });
  model.byId = model.byId || new Map(model.lists.flatMap((l) => l.rows.map((r) => [r.id, r])));
  const rows = model.lists.flatMap((l) => l.rows);
  const lists = [null, ...model.lists.map((l) => l.id)];
  // the reviews tried: none, every second row to check accepted, every row to check accepted
  const blank = { v: 1, engine: 'test', items: {} };
  const checks = rows.filter((r) => effective(r, blank).status === 'check');
  let half = blank;
  checks.forEach((r, i) => { if (i % 2 === 0) half = setItem(half, r, { s: 'accepted', omit: false, by: null }); });
  let all = blank;
  for (const r of checks) all = setItem(all, r, { s: 'accepted', omit: false, by: null });
  const reviews = [blank, half, all];
  const next = [];
  reviews.forEach((review, k) => {
    for (const listId of lists) {
      for (const rowId of [null, ...rows.map((r) => r.id)]) {
        for (const back of [false, true]) {
          const p = page(model, review, listId, rowId);
          nextToCheck.call(p, { back });
          next.push({ review: k, list: listId, row: rowId, back, picked: p.picked ?? null });
        }
      }
    }
  });
  const pick = [];
  for (const r of rows) {
    if (r.page == null || !r.box) continue;
    const pts = [];
    const [x0, y0, x1, y1] = r.box;
    pts.push([(x0 + x1) / 2, (y0 + y1) / 2], [x0 - 1, y0 - 1], [x1 + 4, y1 + 4], [x1 + 9, (y0 + y1) / 2]);
    if (r.line && r.line.length > 1) {
      const [[ax, ay], [bx, by]] = r.line;
      const L = Math.hypot(bx - ax, by - ay) || 1;
      const [mx, my, nx, ny] = [(ax + bx) / 2, (ay + by) / 2, -(by - ay) / L, (bx - ax) / L];
      for (const d of [0, 2, 5, 11, 13]) pts.push([mx + nx * d, my + ny * d]);
    }
    for (const [x, y] of pts) {
      for (const listId of [null, r.list]) {
        for (const z of [1, 4]) {
          const p = page(model, blank, listId, null, z);
          pickAt.call(p, r.page, x, y);
          pick.push({ list: listId, n: r.page, x, y, tol: Math.max(1.5, 6 / z), picked: p.picked ?? null });
        }
      }
    }
  }
  out.sets.push({ set: name, reviews, next, pick });
  console.log(name, 'rows', rows.length, 'to check', checks.length, 'next cases', next.length, 'pick cases', pick.length);
  result.close?.();
}
fs.writeFileSync(OUT, JSON.stringify(out));
