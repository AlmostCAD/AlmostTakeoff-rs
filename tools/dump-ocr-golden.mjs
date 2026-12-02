// What the JavaScript engine's OCR helpers answer for made-up inputs, for the Rust port to match:
//   tests/fixtures/ocr.golden.json  pickTurn / turnsToRead / turnWords on readings at each quarter turn, headBox and
//                                   headSkips on made-up title blocks, ocrKey on made-up keys
// Run with node from anywhere: node tools/dump-ocr-golden.mjs [engineRoot] [outDir]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const ROOT = process.argv[2] || process.env.ALMOSTCAD_SRC || (console.error('usage: node tools/dump-ocr-golden.mjs <AlmostCAD JavaScript source folder> (or set ALMOSTCAD_SRC to it)'), process.exit(1));
const OUT = process.argv[3] || path.join(here, '..', 'tests', 'fixtures');
const imp = (p) => import(pathToFileURL(path.join(ROOT, p)).href);
const { pickTurn, turnsToRead, turnWords } = await imp('src/jdtakeoff/engine/ocr.js');
const { headBox, headSkips } = await imp('src/jdtakeoff/engine/setread.js');
const { ocrKey } = await imp('src/jdtakeoff/ui/ocrcache.js');

const DIRS = [[1, 0], [0, 1], [-1, 0], [0, -1]];
/** A word read at quarter turn q. */
const w = (t, conf, q, x0, y0, x1, y1) => ({ t, conf, x0, y0, x1, y1, dx: DIRS[q][0], dy: DIRS[q][1] });
const words = (spec) => spec.map(([t, conf, q, i]) => w(t, conf, q, 100 + 40 * i, 200 + 20 * i, 130 + 40 * i, 210 + 20 * i));

const readings = {
  upright: words([['SUPPLY', 92, 0, 0], ['AIR', 90, 0, 1], ['DUCT', 88, 0, 2], ['12X10', 85, 0, 3], ['JUNK', 30, 1, 4]]),
  'up the page': words([['Ss', 40, 0, 0], ['xx', 22, 0, 1], ['SUPPLY', 93, 1, 2], ['RETURN', 91, 1, 3], ['EXHAUST', 90, 1, 4], ['VAV-1', 88, 1, 5]]),
  'upside down': words([['oo', 30, 0, 0], ['SUPPLY', 94, 2, 1], ['RETURN', 92, 2, 2], ['M-101', 95, 2, 3], ['ii', 20, 1, 4]]),
  'down the page': words([['a', 50, 0, 0], ['HVAC', 91, 3, 1], ['PLAN', 92, 3, 2], ['LEVEL', 90, 3, 3], ['TWO', 88, 3, 4]]),
  'nothing reads': words([['x', 20, 0, 0], ['y', 30, 1, 1], ['z', 10, 2, 2]]),
  'half sure': words([['A1', 90, 0, 0], ['B2', 40, 0, 1], ['C3', 81, 0, 2], ['D4', 50, 0, 3]]),
};
const D90 = [0, -1, 1, 0, 0, 1224];
const turns = {};
for (const [k, ws] of Object.entries(readings)) {
  const T = pickTurn(ws);
  turns[k] = { words: ws, pickTurn: T, turnsToRead: turnsToRead(ws), turnWords: turnWords(ws, T, T ? D90 : null) };
}

// title blocks: a sheet number and title in the bottom right corner of a 36 x 24 sheet, read by OCR
const view = [0, 0, 2592, 1728];
const pg = { n: 1, view, glyphs: [], segs: [], curves: [], paths: [], images: [], rotate: 0 };
const tb = (num, title) => [w(num, 95, 0, 2400, 80, 2480, 110), ...title.split(' ').map((t, i) => w(t, 93, 0, 2200 + 70 * i, 150, 2260 + 70 * i, 165))];
const heads = {};
for (const [k, [num, title]] of Object.entries({ details: ['M-501', 'MECHANICAL DETAILS'], plan: ['M-101', 'FIRST FLOOR HVAC PLAN'], demo: ['MD-101', 'MECHANICAL DEMOLITION PLAN'], controls: ['M-601', 'MECHANICAL CONTROLS'], 'no number': ['', 'MECHANICAL DETAILS'] })) {
  const ws = tb(num, title).filter((x) => x.t);
  heads[k] = { words: ws, skips: headSkips(pg, ws) };
}

const keys = [];
for (const a of [
  { format: 'f1', setHash: 'abc', n: 1 },
  { format: 'f1', setHash: 'abc', n: 2, regions: [[1, 2, 3, 4], [10.123, 20.456, 30.789, 40, 1], [0.005, -0.004, 12.5, 7, 0, 3]] },
  { format: 'f1', setHash: 'abc', n: 3, head: [2073.6, 0, 2592, 345.6] },
]) keys.push({ ...a, key: await ocrKey(a) });

const out = { readings: turns, d90: D90, view, headBox: headBox(pg), heads, keys };
fs.writeFileSync(path.join(OUT, 'ocr.golden.json'), JSON.stringify(out, null, 1) + '\n');
console.log('ocr.golden.json:', Object.keys(turns).map((k) => `${k} ${turns[k].pickTurn}`).join(', '), '|', Object.entries(heads).map(([k, h]) => `${k} ${h.skips}`).join(', '));
