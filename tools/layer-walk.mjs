// What the classic review screen does with a plan sheet's layers, for the Rust port to be held to
// (crates/review/tests/layered.rs): the sheet sorted into layers as the classic page sorts it (app.js layersFor:
// classifyPage against the reading's plans, their design takeoffs, the PDF's own layers and the schedules), the
// reviewer's marks laid over (app.js #applyLayerMarks, cut out of the classic source, with #layerFp and #hitBox), the
// counts a class at a time, and what a click lands on (layerdraw.js hitLayers) at many points, with layers hidden too.
//   tests/fixtures/layer-walk.json   per set and plan page: classes, tier, the marks tried and what they made, the clicks
// Run: node tools/layer-walk.mjs [engineRoot] [outFile]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const ROOT = process.argv[2] || process.env.ALMOSTCAD_SRC || (console.error('usage: node tools/layer-walk.mjs <AlmostCAD JavaScript source folder> (or set ALMOSTCAD_SRC to it)'), process.exit(1));
const OUT = process.argv[3] || path.join(here, '..', 'tests', 'fixtures', 'layer-walk.json');
const imp = (p) => import(pathToFileURL(path.join(ROOT, p)).href);
const pdfjs = await imp('node_modules/pdfjs-dist/legacy/build/pdf.mjs');
const { readSet } = await imp('src/jdtakeoff/engine/index.js');
const { designTakeoff } = await imp('src/jdtakeoff/engine/exports.js');
const layersMod = await imp('src/jdtakeoff/engine/layers.js');
const { classifyPage, LAYERS, LAYER_IDS, LAYER_INDEX } = layersMod;
const { hitLayers } = await imp('src/jdtakeoff/ui/layerdraw.js');

const FIX = path.join(ROOT, 'test', 'fixtures', 'jdtakeoff');
const RULE_SETS = fs.readFileSync(path.join(here, '..', 'tests', 'fixtures', 'rule-sets.txt'), 'utf8').split(/\s+/).filter(Boolean);
const pdfOf = (name) => (RULE_SETS.includes(name) ? path.join(here, '..', 'tests', 'pdf', `${name}.pdf`) : path.join(FIX, `${name}.pdf`));
const SETS = ['sample-set', 'sample-set-r90', 'sample-set-rev', 'arch-rcp', 'layered', ...RULE_SETS];

/** A method of the classic App cut out of app.js by its first line ('#name(' private ones renamed), as a function taking `this`. */
function method(src, head, imports) {
  const at = src.indexOf(`\n  ${head}`);
  if (at < 0) throw new Error(`app.js has no ${head}`);
  const end = src.indexOf('\n  }\n', at);
  const text = src.slice(at + 3, end + 4).replace(/^#/, '').replace(/this\.#(\w+)/g, 'this.$1');
  // eslint-disable-next-line no-new-func
  return new Function(...Object.keys(imports), `return function ${text}`)(...Object.values(imports));
}
const APP = fs.readFileSync(path.join(ROOT, 'src', 'jdtakeoff', 'ui', 'app.js'), 'utf8');
const applyLayerMarks = method(APP, '#applyLayerMarks(ld) {', { LAYER_INDEX, LAYERS });
const layerFp = method(APP, '#layerFp(ld, hit) {', {});
const hitBox = method(APP, '#hitBox(ld, hit) {', {});

const out = { note: 'made by tools/layer-walk.mjs from the classic app.js layersFor / #applyLayerMarks / #layerFp and layerdraw.js hitLayers', root: path.basename(ROOT), sets: [] };
for (const name of SETS) {
  const bytes = new Uint8Array(fs.readFileSync(pdfOf(name)));
  const R = await readSet(bytes, { pdfjs });
  const pagesOut = [];
  for (const n of [...new Set(R.plans.map((p) => p.page))]) {
    const plans = R.plans.filter((p) => p.page === n);
    const page = await R.set.page(n);
    const designs = plans.map((p) => designTakeoff(R, p));
    const ocg = await R.set.layers();
    const L = classifyPage(page, { plans, designs, ocg, schedules: R.schedules });
    let marks = [];
    const app = { layersState: () => ({ marks: { [n]: marks } }) };
    app.hitBox = (ld, hit) => hitBox.call(app, ld, hit);
    app.layerFp = (ld, hit) => layerFp.call(app, ld, hit);
    const ld = { n, pg: page.pg, words: page.words, cls: { paths: L.paths, words: L.words, glyphs: L.glyphs }, boxes: L.boxes, classes: L.classes, tier: L.tier, symbols: L.symbols || [], hidden: new Set(), colour: false, read: { paths: L.paths.slice(), words: L.words.slice() } };
    applyLayerMarks.call(app, ld);
    const classes = ld.classes.map((c) => [c.id, c.n]);
    // the marks tried: a line and a word put in other layers (their fingerprints right), a line whose fingerprint is
    // another's (skipped), a class no one knows (skipped), an index past the end
    const P = page.pg.paths.length, W = page.words.length;
    const tries = [];
    if (P > 2 && W > 1) {
      marks = [
        { k: 'p', i: 0, c: 'other', fp: layerFp.call(app, ld, { kind: 'path', i: 0 }) },
        { k: 'w', i: 0, c: 'tag.room', fp: layerFp.call(app, ld, { kind: 'word', i: 0 }) },
        { k: 'p', i: 1, c: 'arch.wall', fp: layerFp.call(app, ld, { kind: 'path', i: 2 }) || 'x' },
        { k: 'p', i: 2, c: 'nope', fp: '' },
        { k: 'w', i: W - 1, c: 'duct.unread', fp: '' },
        { k: 'p', i: P + 5, c: 'other', fp: '' },
      ];
      applyLayerMarks.call(app, ld);
      const changed = (a, b) => [...a].map((v, i) => [i, v, b[i]]).filter(([, v, w]) => v !== w).map(([i, v]) => [i, LAYER_IDS[v]]);
      tries.push({ marks, classes: ld.classes.map((c) => [c.id, c.n]), marked: ld.marked, paths: changed(ld.cls.paths, ld.read.paths), words: changed(ld.cls.words, ld.read.words) });
      marks = [];
      applyLayerMarks.call(app, ld);
    }
    // the clicks: at words, near lines, between; with nothing hidden and with some layers hidden
    const pts = [];
    page.words.forEach((w, i) => { if (i % 3 === 0) pts.push([w.cx, w.cy], [w.x1 + 1.5, w.y0]); });
    page.pg.paths.forEach((p, i) => {
      if (i % 5 !== 0 || !p.n) return;
      const s = page.pg.segs[p.s];
      pts.push([(s.x1 + s.x2) / 2, (s.y1 + s.y2) / 2], [(s.x1 + s.x2) / 2 + 3, (s.y1 + s.y2) / 2 + 2]);
    });
    page.pg.curves.forEach((c, i) => { if (i % 4 === 0) pts.push([c.q[6] + 0.5, c.q[7]]); });
    const hides = [[], ['text', 'tag.room', 'duct.SA'], ['duct', 'arch']];
    const clicks = [];
    for (const [x, y] of pts) {
      for (let h = 0; h < hides.length; h++) {
        for (const tol of [2, 5]) {
          ld.hidden = new Set(hides[h]);
          const hit = hitLayers(ld, x, y, tol);
          clicks.push({ x, y, tol, hide: h, hit: hit ? [hit.kind, hit.i, hit.cls] : null, fp: hit ? layerFp.call(app, ld, hit) : '', box: hit ? hitBox.call(app, ld, hit) : null });
        }
      }
    }
    pagesOut.push({ n, classes, tier: L.tier, ocg: Object.fromEntries([...(ocg || new Map())]), tries, hides, clicks });
  }
  out.sets.push({ set: name, pages: pagesOut });
  console.log(name, pagesOut.map((p) => `p${p.n}: ${p.classes.length} classes, ${p.clicks.length} clicks`).join('; '));
  R.close?.();
}
fs.writeFileSync(OUT, JSON.stringify(out));
