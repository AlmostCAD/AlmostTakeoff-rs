// The oracle: runs the JavaScript engine's reader on the made-up fixtures and writes what it read as golden JSON
// (tests/golden/<fixture>.json): per page the sheet (number, title, kind, views), the fonts' modes, the words and
// lines, the counts of glyphs, segments, curves, paths and pictures; per set the schedules with their cells.
//
//   node tools/golden.mjs [engineDir] [fixturesDir]
//
// The engine and pdf.js are imported by absolute path (the engine's own node_modules resolve pdf-lib).
//
// A DXF drawing (tests/dxf) is plotted first as the engine plots it (dxfpdf.js), its pages read from that PDF with
// what the drawing tells about each sheet applied (index.js dxfSheet), and the plot itself is written too
// (tests/golden/<drawing>.plot.json: every sheet's lines, curves, pens, text runs and viewports, as dxfpage.js draws them).
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const SRC = process.env.ALMOSTCAD_SRC;
const ENGINE = process.argv[2] || (SRC ? SRC + '/src/jdtakeoff/engine' : (console.error('usage: node tools/golden.mjs <AlmostCAD engine folder> (or set ALMOSTCAD_SRC to the AlmostCAD JavaScript source folder)'), process.exit(1)));
const FIX = process.argv[3] || path.join(here, '..', 'tests', 'pdf');
const ROOT = path.resolve(ENGINE, '../../..');
const OUT = path.join(here, '..', 'tests', 'golden');
const FIXTURES = ['sample-set.pdf', 'sample-set-r90.pdf', 'sample-set-r270.pdf', 'sample-set-rev.pdf', 'sample-set-noscale.pdf', 'sample-set-tbscale.pdf', 'glyph-set.pdf', 'order-set.pdf', 'raster-table.pdf', 'layered.pdf', 'arch-rcp.pdf',
  // (the rule fixtures drawn by tools/rules-fixtures.py, listed in tests/fixtures/rule-sets.txt)
  ...fs.readFileSync(path.join(here, '..', 'tests', 'fixtures', 'rule-sets.txt'), 'utf8').split(/\s+/).filter(Boolean).map((n) => `${n}.pdf`)];

const imp = (p) => import(pathToFileURL(p).href);
const pdfjs = await imp(path.join(ROOT, 'node_modules/pdfjs-dist/legacy/build/pdf.mjs'));
const { openSet } = await imp(path.join(ENGINE, 'setread.js'));
const { readSet, dxfSheet } = await imp(path.join(ENGINE, 'index.js'));
const { dxfToPdf, dxfText } = await imp(path.join(ENGINE, 'dxfpdf.js'));
const { dxfPages } = await imp(path.join(ENGINE, 'dxfpage.js'));
const { parseDxf } = await imp(path.join(ENGINE, 'dxf.js'));
const DXF_FIX = path.join(here, '..', 'tests', 'dxf');
const DXF_FIXTURES = ['sample-set.dxf'];

const r1 = (v) => (Number.isFinite(v) ? Math.round(v * 10) / 10 : v);
fs.mkdirSync(OUT, { recursive: true });

const r6 = (v) => (Number.isFinite(v) ? Math.round(v * 1e6) / 1e6 : v);
const ONLY = process.env.ONLY ? process.env.ONLY.split(',') : null;
for (const f of [...FIXTURES, ...DXF_FIXTURES]) {
  if (ONLY && !ONLY.includes(f)) continue;
  const isDxf = f.endsWith('.dxf');
  const file = path.join(isDxf ? DXF_FIX : FIX, f);
  if (!fs.existsSync(file)) { console.log(`skip ${f}: not there`); continue; }
  const bytes = new Uint8Array(fs.readFileSync(file));
  let dxf = null, layerName = () => '';
  if (isDxf) {
    dxf = await dxfToPdf(bytes);
    const plot = dxfPages(parseDxf(dxfText(bytes))).map(({ name, page: pg }) => ({
      name, view: pg.view.map(r6),
      segs: pg.segs.map((q) => [q.x1, q.y1, q.x2, q.y2, q.p, q.k].map(r6)),
      curves: pg.curves.map((c) => [...c.q, c.p, c.k].map(r6)),
      paths: pg.paths.map((q) => ({ s: q.s, n: q.n, c0: q.c0, nc: q.nc, closed: !!q.closed, paint: q.paint, w: r6(q.w), color: q.color, fill: q.fill, dash: q.dash || null, oc: q.oc })),
      texts: (pg.texts || []).map((t) => ({ s: t.s, x: r6(t.x), y: r6(t.y), dx: r6(t.dx), dy: r6(t.dy), em: r6(t.em), wf: r6(t.wf), color: t.color, oc: t.oc })),
      viewports: (pg.viewports || []).map((v) => ({ box: v.box.map(r6), ptPerFt: r6(v.ptPerFt), model: !!v.model })),
    }));
    fs.writeFileSync(path.join(OUT, f + '.plot.json'), JSON.stringify({ fixture: f, layers: dxf.layers, weights: dxf.weights, pages: plot }) + '\n');
  }
  const set = await openSet(isDxf ? dxf.bytes : bytes, { pdfjs });
  if (isDxf) { const names = await set.layers(); layerName = (oc) => (oc != null ? names.get(String(oc)) || '' : ''); }
  const pages = [];
  // every page, then the pages read before a font of theirs told its order on a later page read again (as readSet)
  const read = new Map();
  for (let n = 1; n <= set.pageCount; n++) read.set(n, await set.page(n));
  for (const n of set.rereads()) { set.forget(n); read.set(n, await set.page(n)); }
  for (let n = 1; n <= set.pageCount; n++) {
    const p = read.get(n);
    if (dxf && dxf.pages[n - 1]) dxfSheet(p, dxf.pages[n - 1], layerName);
    const pg = p.pg;
    const sh = p.sheet;
    pages.push({
      n,
      view: pg.view.map(r1), rotate: pg.rotate, turn: pg.turn || 0,
      segs: pg.segs.slice(0, 40).map((q) => [q.x1, q.y1, q.x2, q.y2].map(r1)),
      paths: pg.paths.slice(0, 40).map((q) => ({ n: q.n, nc: q.nc, paint: q.paint, w: Math.round(q.w * 1000) / 1000, color: q.color, fill: q.fill, dash: q.dash, closed: q.closed, oc: isDxf ? layerName(q.oc) : q.oc })),
      glyphs: pg.glyphs.slice(0, 60).map((g) => ({ c: g.c, ch: g.ch, x: r1(g.x), y: r1(g.y), size: r1(g.size), adv: r1(g.adv) })),
      counts: { glyphs: pg.glyphs.length, segs: pg.segs.length, curves: pg.curves.length, paths: pg.paths.length, images: pg.images.length, unknown: p.unknown },
      fonts: p.fonts.map((d) => ({ name: d.name, mode: d.mode, glyphs: d.glyphs, ...(d.order ? { order: d.order } : {}) })),
      sheet: {
        number: sh.number, ...(sh.numberFrom ? { numberFrom: sh.numberFrom } : {}), ...(sh.kindFrom ? { kindFrom: sh.kindFrom } : {}), title: sh.title, kind: sh.kind, discipline: sh.discipline,
        views: sh.views.map((v) => ({ title: v.title, mark: v.mark, scale: v.scale, ptPerFt: v.ptPerFt, ...(v.fromDxf ? { fromDxf: true } : {}), box: [v.x0, v.y0, v.x1, v.y1].map(r1) })),
      },
      words: p.words.map((w) => ({ t: w.t, x0: r1(w.x0), y0: r1(w.y0), x1: r1(w.x1), y1: r1(w.y1), size: r1(w.size), ang: w.ang })),
      lines: p.lines.map((l) => l.t),
    });
  }
  await set.close();
  let schedules = [];
  let sheets = [];
  try {
    const res = await readSet(bytes, { pdfjs });
    schedules = res.schedules.map((s) => ({
      kind: s.kind, title: s.title, page: s.page, sheet: s.sheet, box: s.box.map(r1), list: !!s.list,
      columns: s.columns.map((c) => ({ header: c.header, key: c.key, type: c.type })),
      rows: s.rows.map((r) => ({ tag: r.tag, cells: r.cells, flags: r.flags.map((x) => x.text) })),
      notes: s.notes,
    }));
    sheets = res.sheets.filter(Boolean).map((s) => ({ n: s.n, number: s.number, title: s.title, kind: s.kind }));
  } catch (e) {
    console.log(`${f}: readSet failed: ${e.message}`);
  }
  const out = { fixture: f, pages, sheets, schedules };
  fs.writeFileSync(path.join(OUT, isDxf ? f + '.json' : f.replace(/\.pdf$/, '.json')), JSON.stringify(out, null, 1) + '\n');
  console.log(`${f}: ${pages.length} pages, ${pages.reduce((s, p) => s + p.words.length, 0)} words, ${schedules.length} schedules`);
}
