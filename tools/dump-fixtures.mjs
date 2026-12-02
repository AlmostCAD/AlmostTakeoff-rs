// Dumps what the plan readers consume and what the JavaScript engine reads from it, for each made-up fixture set:
//   tests/fixtures/<set>.pages.json   the page objects (pageread + words + sheets) of every page the plan readers use,
//                                     with the set's schedules and what is drawn from them (airTypes, VAV tags...)
//   tests/fixtures/<set>.golden.json  the JS engine's plan results (rooms, devices, tags, VAV boxes, stretches, links,
//                                     runs, marks, labels, the settled runs' systems, every line's layer class)
//   tests/fixtures/<set>.exports.json what the JS engine hands on (exports.js): each plan view's design takeoff, each
//                                     sheet's takeoff as sent to AlmostCAD (sheetDesign + forAlmostcad), the job.json v0,
//                                     the CSV (a string: its CRLF line ends kept whatever git does with the file)
// Run with node from anywhere: node tools/dump-fixtures.mjs [engineRoot] [outDir] [set,set...]
// The engine is imported by absolute path; pdf.js from its node_modules.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const ROOT = process.argv[2] || process.env.ALMOSTCAD_SRC || (console.error('usage: node tools/dump-fixtures.mjs <AlmostCAD JavaScript source folder> (or set ALMOSTCAD_SRC to it)'), process.exit(1));
const OUT = process.argv[3] || path.join(here, '..', 'tests', 'fixtures');
const imp = (p) => import(pathToFileURL(path.join(ROOT, p)).href);
const pdfjs = await imp('node_modules/pdfjs-dist/legacy/build/pdf.mjs');
const { readSet, airTypesOf } = await imp('src/jdtakeoff/engine/index.js');
const { openSet } = await imp('src/jdtakeoff/engine/setread.js');
const { settlePlan, designTakeoff, sheetGroups, sheetDesign, forJdcad: forAlmostcad, engineJob, takeoffCsv } = await imp('src/jdtakeoff/engine/exports.js');
const { classifyPage, LAYER_IDS } = await imp('src/jdtakeoff/engine/layers.js');
const { readKeynotes } = await imp('src/jdtakeoff/engine/keynotes.js');
const { buildModel } = await imp('src/jdtakeoff/ui/model.js');

const FIX = path.join(ROOT, 'test', 'fixtures', 'jdtakeoff');
const RULE_SETS = fs.readFileSync(path.join(here, '..', 'tests', 'fixtures', 'rule-sets.txt'), 'utf8').split(/\s+/).filter(Boolean);
const pdfOf = (name) => (RULE_SETS.includes(name) ? path.join(here, '..', 'tests', 'pdf', `${name}.pdf`) : path.join(FIX, `${name}.pdf`));
const only = process.argv[4] ? process.argv[4].split(',') : null;
const SETS = ['sample-set', 'sample-set-r90', 'sample-set-r270', 'sample-set-rev', 'sample-set-noscale', 'sample-set-tbscale', 'arch-rcp', 'layered',
  // (the rule fixtures: made-up sets drawn by tools/rules-fixtures.py to put the engine's rules to work, in tests/pdf only)
  ...RULE_SETS];

/** Numbers as JSON keeps them (no -0, NaN / Infinity -> null), Maps as objects, Sets as arrays. */
function plain(v, refs, seen = new Set(), depth = 0) {
  if (v == null) return v ?? null;
  if (typeof v === 'number') return Number.isFinite(v) ? (Object.is(v, -0) ? 0 : v) : null;
  if (typeof v !== 'object') return typeof v === 'function' ? undefined : v;
  for (const r of refs) if (r.map.has(v) && !r.home.has(v)) return { [r.tag]: r.map.get(v) };
  if (v instanceof Map) return Object.fromEntries([...v.entries()].map(([k, x]) => [String(k), plain(x, refs, seen, depth + 1)]));
  if (v instanceof Set) return [...v].map((x) => plain(x, refs, seen, depth + 1));
  if (ArrayBuffer.isView(v)) return Array.from(v);
  if (seen.has(v)) return '$cycle';
  seen.add(v);
  let out;
  if (Array.isArray(v)) out = v.map((x) => { const y = plain(x, refs, seen, depth + 1); return y === undefined ? null : y; });
  else {
    out = {};
    for (const [k, x] of Object.entries(v)) { const y = plain(x, refs, seen, depth + 1); if (y !== undefined) out[k] = y; }
  }
  seen.delete(v);
  return out;
}

/** A page object with its words and lines as indices where they point at each other (line.words, view.line). */
function pageDump(p) {
  const wIdx = new Map(p.words.map((w, i) => [w, i]));
  const lIdx = new Map(p.lines.map((l, i) => [l, i]));
  const pg = { ...p.pg };
  delete pg.ocr; // (OCR: not on the fixtures read here)
  const words = p.words.map((w) => plain(w, []));
  const lines = p.lines.map((l) => ({ ...plain({ ...l, words: undefined }, []), words: l.words.map((w) => wIdx.get(w) ?? -1) }));
  const sheet = { ...p.sheet, views: (p.sheet.views || []).map((v) => ({ ...plain({ ...v, line: undefined, lines: undefined }, []), line: v.line ? lIdx.get(v.line) ?? null : null, lines: (v.lines || []).map((l) => lIdx.get(l) ?? -1) })) };
  return { n: p.n, pg: plain(pg, []), words, lines, sheet: plain(sheet, []), fonts: plain(p.fonts, []), schedTitle: !!p.schedTitle };
}

fs.mkdirSync(OUT, { recursive: true });
for (const name of SETS) {
  if (only && !only.includes(name)) continue;
  const bytes = new Uint8Array(fs.readFileSync(pdfOf(name)));
  const result = await readSet(bytes, { pdfjs });
  // the pages again, as the readers were handed them (the set's own reading keeps only what it needs)
  const set = await openSet(bytes, { pdfjs });
  const pages = [];
  const pageObj = new Map();
  for (let n = 1; n <= set.pageCount; n++) {
    const p = await set.page(n);
    pageObj.set(n, p);
    pages.push(pageDump(p));
  }
  const schedules = result.schedules;
  const vavRows = new Map(schedules.filter((s) => s.kind === 'vav').flatMap((s) => s.rows.map((r) => [r.tag, r.values || {}])));
  const ctx = {
    airTypes: airTypesOf(schedules),
    vavTags: schedules.filter((s) => s.kind === 'vav').flatMap((s) => s.rows.map((r) => r.tag)),
    vavInlets: Object.fromEntries(schedules.filter((s) => s.kind === 'vav').flatMap((s) => s.rows.map((r) => [r.tag, r.values?.inlet_dia_in ?? null]))),
    vavHot: Object.fromEntries(schedules.filter((s) => s.kind === 'vav').flatMap((s) => s.rows.filter((r) => r.values?.hot_inlet_dia_in > 0).map((r) => [r.tag, r.values.hot_inlet_dia_in]))),
    equipTags: schedules.filter((s) => ['fan', 'rtu', 'heater', 'fcu', 'uv', 'split'].includes(s.kind)).flatMap((s) => s.rows.map((r) => r.tag)).filter((t) => !/^\d+(\.\d+)?[A-Z]?$/.test(String(t).trim())),
  };
  const pagesOut = {
    set: name, engine: result.engine, pageCount: result.pages, pages,
    schedules: plain(schedules, []), ...ctx,
    planViews: result.plans.map((pl) => ({ page: pl.page, view: pl.view.title, ptPerFt: pl.ptPerFt, region: pl.region })),
    vdRunouts: !!result.vdRunouts,
  };
  // the plan results: words, lines and devices pointed at by index ({ $word: i }, { $line: i }, { $device: i })
  const plans = result.plans.map((pl) => {
    const p = pageObj.get(pl.page);
    // (readSet read its own copy of the page: its words are other objects - matched by text and place)
    const res = result.set ? null : null; void res;
    const key = (w) => `${w.t}|${Math.round(w.x0 * 100)}|${Math.round(w.y0 * 100)}`;
    const wk = new Map(p.words.map((w, i) => [key(w), i]));
    const lk = new Map(p.lines.map((l, i) => [key(l), i]));
    const words = new Map(), lines = new Map();
    const visit = (v, seen = new Set()) => {
      if (!v || typeof v !== 'object' || seen.has(v)) return;
      seen.add(v);
      if (typeof v.t === 'string' && Number.isFinite(v.x0) && Number.isFinite(v.a0)) {
        if (Array.isArray(v.words)) { if (lk.has(key(v))) lines.set(v, lk.get(key(v))); } else if (wk.has(key(v))) words.set(v, wk.get(key(v)));
      }
      for (const x of Array.isArray(v) ? v : Object.values(v)) visit(x);
    };
    visit(pl);
    const devHome = new Set(pl.devices);
    const refs = [
      { map: words, tag: '$word', home: new Set() },
      { map: lines, tag: '$line', home: new Set() },
      { map: new Map(pl.devices.map((d, i) => [d, i])), tag: '$device', home: devHome },
    ];
    // home: the devices list itself serializes the devices
    const out = plain({ ...pl, devices: undefined }, refs);
    out.devices = pl.devices.map((d) => plain(d, refs.filter((r) => r.tag !== '$device')));
    // the settled runs: systems (systems.js), VAV roles, ids
    const copy = structuredClone({ ...pl, set: undefined });
    let settled = null;
    try {
      const s = settlePlan(copy, result.airTypes, vavRows);
      settled = s.runs.map((r) => ({ i: r.i, id: r.id, sys: r.sys, sysWhy: r.sysWhy?.from ?? null, mainHow: r.sysWhy?.mainHow ?? null, sysStrong: r.sysStrong ?? null, sysMain: r.sysMain ? r.sysMain.i : null, sysFlags: r.sysFlags || [], crossSys: !!r.crossSys, neckOf: r.neckOf || null, inletOf: r.inletOf || null, outlineOf: r.outlineOf || null, hotDeck: !!r.hotDeck, vavRole: r.vavRole || null, lenFt: r.lenFt, unsized: !!r.unsized, fragment: !!r.fragment, sizes: r.sizes, start: r.startL?.kind || null, end: r.endL?.kind || null, parent: r.parent ? r.parent.i : null, flip: !!r.flip }));
    } catch (e) { settled = { error: String(e?.message || e) }; }
    return { ...out, settled };
  });
  // every line and word of each plan page classed (layers.js)
  const layers = [];
  for (const n of [...new Set(result.plans.map((pl) => pl.page))]) {
    const p = pageObj.get(n);
    const pls = result.plans.filter((pl) => pl.page === n);
    let designs = [];
    try { designs = pls.map((pl) => designTakeoff(result, pl)); } catch { designs = []; }
    try {
      // (classed on the set's own page, as the app does: the plans' tags point at its word objects)
      const own = result.set ? await result.set.page(n) : p;
      if (own.words.length !== p.words.length) throw new Error(`page ${n}: the set's own page has other words`);
      const L = classifyPage(own, { plans: pls, designs, schedules: result.schedules.filter((s) => s.page === n) });
      layers.push({ page: n, ids: LAYER_IDS, paths: Array.from(L.paths), words: Array.from(L.words), glyphs: Array.from(L.glyphs), classes: plain(L.classes, []), tier: plain(L.tier, []) });
    } catch (e) { layers.push({ page: n, error: String(e?.message || e) }); }
  }
  // the keynotes each plan page's text gives (keynotes.js)
  const keynotes = Object.fromEntries([...new Set(result.plans.map((pl) => pl.page))].map((n) => [n, plain(readKeynotes(pageObj.get(n).lines), [])]));
  const golden = {
    set: name, engine: result.engine, airTypes: plain(result.airTypes, []), sheets: plain(result.sheets.map((s) => ({ n: s.n, number: s.number, title: s.title, kind: s.kind, views: (s.views || []).map((v) => ({ title: v.title, scale: v.scale, ptPerFt: v.ptPerFt })) })), []),
    legend: plain(result.legend, []), plans, layers, keynotes, flags: result.flags,
  };
  // what it hands on: the file named as the set's PDF (no folder)
  const file = `${name}.pdf`;
  const designs = result.plans.map((pl) => designTakeoff(result, pl, { file }));
  const groups = sheetGroups(result.plans);
  const sheetDesigns = groups.map((g) => sheetDesign(g.plans.map((pi) => ({ plan: result.plans[pi], design: designs[pi] })), { file }));
  const job = engineJob(result, { file, designs });
  job.job.created = '';
  const exportsOut = {
    set: name, file, takeoffSchedules: plain(result.takeoffSchedules, []), vdRunouts: !!result.vdRunouts, spec: plain(result.spec ?? null, []),
    sheets: plain(result.sheets.map((s) => ({ n: s.n, number: s.number, kind: s.kind, planWhy: s.planWhy || '', turned: s.turned || 0, w: s.w, h: s.h, frame: s.frame })), []),
    // (the takeoffs as JSON writes them - the files AlmostCAD reads: a key left undefined is not there)
    flags: result.flags, designs, groups, sheetDesigns,
    forAlmostcad: sheetDesigns.map((d) => (d ? forAlmostcad(d, result.airTypes || {}) : null)), job, csv: takeoffCsv(result, { file, designs }),
  };
  fs.writeFileSync(path.join(OUT, `${name}.exports.json`), JSON.stringify(exportsOut, null, 1));
  // the review's lists as the review screen builds them (ui/model.js): every row's id, state as read, why, cells, fields
  const m = buildModel(result, { file });
  const reviewOut = {
    set: name,
    sheets: m.sheets.map((s) => ({ n: s.n, number: s.number, kindWord: s.kindWord, read: s.read, chars: s.chars })),
    lists: m.lists.map((l) => ({
      id: l.id, group: l.group, kind: l.kind, label: l.label, title: l.title, unit: l.unit, sheets: l.sheets, columns: l.columns.map((c) => c.key),
      rows: l.rows.map((r) => ({ id: r.id, label: r.label, page: r.page ?? null, sheet: r.sheet, plan: r.plan ?? null, status0: r.status0, why: r.why, cells: r.cells, fields: r.fields.map((f) => ({ key: f.key, type: f.type, rule: f.rule ?? null })), box: r.box ?? null })),
    })),
  };
  fs.writeFileSync(path.join(OUT, `${name}.review.json`), JSON.stringify(reviewOut, null, 1));
  fs.writeFileSync(path.join(OUT, `${name}.pages.json`), JSON.stringify(pagesOut));
  fs.writeFileSync(path.join(OUT, `${name}.golden.json`), JSON.stringify(golden, null, 1));
  console.log(name, 'pages', pages.length, 'plans', plans.length, 'runs', plans.map((p) => p.runs.length).join(','));
  await set.close();
  result.close();
}
