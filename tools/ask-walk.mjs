// What the classic AlmostTakeoff's Ask AI and AI Fill do with a row, for the Rust port to be held to
// (crates/review/tests/ask.rs, crates/ui/tests/it/ask.rs): the question asked by default, the answer's JSON schema, the
// messages sent (the picture as a data URL, what the engine read, the earlier questions of a follow-up), the words shown
// while the answer is written, the answer made into a thread entry and into the row's values, the values an AI may put in
// a row (the gate a typed value passes), the score of an answer against a person's corrections, the picture's crop and
// its orange outline on the sheet, and AI Fill and Score over a sheet's rows with made-up answers. Every piece is the
// classic page's own code: askstream.js imported, the rest cut out of dialogs.js, app.js and sheetview.js by their first
// lines and run on the classic engine's reading of the made-up sets (no model is asked: the answers are made up here).
//   tests/fixtures/ask-walk.json
// Run: node tools/ask-walk.mjs [engineRoot] [outFile]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const ROOT = process.argv[2] || process.env.ALMOSTCAD_SRC || (console.error('usage: node tools/ask-walk.mjs <AlmostCAD JavaScript source folder> (or set ALMOSTCAD_SRC to it)'), process.exit(1));
const OUT = process.argv[3] || path.join(here, '..', 'tests', 'fixtures', 'ask-walk.json');
const imp = (p) => import(pathToFileURL(path.join(ROOT, p)).href);
const pdfjs = await imp('node_modules/pdfjs-dist/legacy/build/pdf.mjs');
const { readSet } = await imp('src/jdtakeoff/engine/index.js');
const { shownFrame, invertMatrix } = await imp('src/jdtakeoff/engine/pageread.js');
const model = await imp('src/jdtakeoff/ui/model.js');
const { buildModel, effective, setItem, rowsToCheck, isGlyphRow, fieldError, countWords, systemOf, addThread, clearThread } = model;
const stream = await imp('src/jdtakeoff/ui/askstream.js');
const { askMessages, liveAnswer, historyMessages, endWords, partialString } = stream;

const FIX = path.join(ROOT, 'test', 'fixtures', 'jdtakeoff');
const RULE_SETS = fs.readFileSync(path.join(here, '..', 'tests', 'fixtures', 'rule-sets.txt'), 'utf8').split(/\s+/).filter(Boolean);
const pdfOf = (name) => (RULE_SETS.includes(name) ? path.join(here, '..', 'tests', 'pdf', `${name}.pdf`) : path.join(FIX, `${name}.pdf`));
const SETS = ['sample-set', 'sample-set-r90', 'sample-set-r270', 'arch-rcp', 'rules-tags', 'rules-sched', 'rules-ducts'];

/** A top-level function of a classic file cut out by its first line (to the next line that is a lone `}`). */
function fn(src, head, imports) {
  const at = src.indexOf(head);
  if (at < 0) throw new Error(`no ${head}`);
  const end = src.indexOf('\n}\n', at);
  const text = src.slice(at, end + 2).replace(/^export /, '');
  // eslint-disable-next-line no-new-func
  return new Function(...Object.keys(imports), `return ${text}`)(...Object.values(imports));
}
/** A method of a classic class cut out by its first line, its private names (#x) made plain (_x), taking `this`. */
function method(src, head, imports) {
  const at = src.indexOf(`\n  ${head}`);
  if (at < 0) throw new Error(`no ${head}`);
  const end = src.indexOf('\n  }\n', at);
  const text = src.slice(at + 3, end + 4).replace(/^async /, '').replace(/this\.#/g, 'this._').replace(/^#/, '_');
  const isAsync = src.slice(at + 3, at + 9) === 'async ';
  // eslint-disable-next-line no-new-func
  return new Function(...Object.keys(imports), `return ${isAsync ? 'async ' : ''}function ${text}`)(...Object.values(imports));
}
/** Lines of a classic method's body, from the line starting `from` to the line starting `to` (both kept). */
function lines(src, from, to) {
  const a = src.indexOf(from);
  const b = src.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error(`no lines ${from}`);
  return src.slice(a, src.indexOf('\n', b));
}
const DIALOGS = fs.readFileSync(path.join(ROOT, 'src/jdtakeoff/ui/dialogs.js'), 'utf8');
const APP = fs.readFileSync(path.join(ROOT, 'src/jdtakeoff/ui/app.js'), 'utf8');
const VIEW = fs.readFileSync(path.join(ROOT, 'src/jdtakeoff/ui/sheetview.js'), 'utf8');

const defaultQuestion = fn(DIALOGS, 'export function defaultQuestion(row) {', { isGlyphRow });
const answerSchema = fn(DIALOGS, 'export function answerSchema(row) {', {});
const scoreAnswer = fn(DIALOGS, 'export function scoreAnswer(row, corrected, values) {', {});
const aiCells = method(APP, '#aiCells(row, values) {', { systemOf, fieldError });
let toasts = [];
const toast = (text, kind) => toasts.push({ text, kind: kind || '' });
const aiFillRows = method(APP, 'async #aiFillRows(rows, model, signal, done) {', { setItem, countWords, toast, console: { warn() {} } });
const aiScoreRows = method(APP, 'async #aiScoreRows(pairs, model, signal, done) {', { scoreAnswer });
// Ask AI's answer made into its values and the thread's words (askAi, the lines after the model answered)
// eslint-disable-next-line no-new-func
const answerText = new Function('row', 'ans', 'r', 'model', `${lines(APP, '        const values = Object.fromEntries(row.fields.map((f) => [f.key, String(ans?.values?.[f.key]', ': `No answer in the form asked for. It said:')}\n return { values, text };`);
// #askRow's answer made into its values (AI Fill and Score)
// eslint-disable-next-line no-new-func
const askRowAnswer = new Function('row', 'r', 'model', `${lines(APP, '    const ans = r.answer && typeof r.answer === \'object\' ? r.answer : null;', '    return { values: Object.fromEntries(row.fields.map((f) => [f.key, String(ans.values?.[f.key]')}`);
// AI Fill's rows (the open sheet's still to check, with a place to show) and Score's (the person's corrections): the two
// arrow functions of aiFill, run with the page as `this`
/** An arrow function of aiFill (its one line `const <name> = () => ...;`) as a function of the page and the sheet. */
function lambda(name) {
  const line = lines(APP, `    const ${name} = () =>`, `    const ${name} = () =>`).trim();
  // eslint-disable-next-line no-new-func
  return new Function('rowsToCheck', 'sheet', `return function () { ${line} return ${name}(); }`);
}
const rowsOnSheet = (page, sheet) => lambda('toCheck')(rowsToCheck, sheet).call(page);
const correctedOf = (page) => lambda('corrected')(rowsToCheck, 0).call(page);
// the picture of a row for the AI: its crop and its outline (sheetview.js picture, #rectPx, #vpPt)
const apply = (m, x, y) => [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
const picture = method(VIEW, 'async picture(box, { pad = 0.25, px = 1100, maxPx = 1600, whole = false } = {}) {', { pdfjs: { AnnotationMode: { ENABLE: 1 } }, getComputedStyle: () => ({ getPropertyValue: () => '#f08a24' }) });
const rectPx = method(VIEW, '#rectPx(box) {', {});
const vpPt = method(VIEW, '#vpPt(x, y) {', { apply });

/** A canvas that keeps what is drawn on it. */
function fakeCanvas() {
  const c = { width: 0, height: 0, drawn: [] };
  const ctx = { strokeStyle: '', lineWidth: 0, dash: null, setLineDash(d) { this.dash = d; }, strokeRect(...a) { c.drawn.push({ rect: a, lineWidth: this.lineWidth, dash: this.dash, color: this.strokeStyle }); } };
  c.getContext = () => ctx;
  c.toDataURL = () => 'data:image/png;base64,';
  return c;
}
globalThis.document = { createElement: () => fakeCanvas() };

/** Made-up values an AI may give for a field: [good, bad]. */
function made(f, i) {
  switch (f.type) {
    case 'num': return ['250', 'lots'];
    case 'size': return ['12x10', '9 by'];
    case 'sizes': return ['12x10 > 10Ø', 'big'];
    case 'sys': return ['supply air', 'steam'];
    case 'letter': return ['A', 'QQ'];
    case 'char': return ['Qx', ''];
    default: return [`MADE UP ${i}`, ''];
  }
}

const out = { note: 'made by tools/ask-walk.mjs: the classic Ask AI and AI Fill (askstream.js, dialogs.js, app.js, sheetview.js) on made-up sets and made-up answers', root: path.basename(ROOT), sets: [] };
// what the model may have written so far (a tool call's arguments as they come), and plain words
const historyCases = [];
const longQ = 'Q'.repeat(2100);
const threads = [
  [],
  [{ q: 'What does the tag say?', a: 'Type: A\nSure: yes', model: 'm', at: '2026-11-30T00:00:00Z' }],
  [{ q: ' ', a: 'x' }, { q: 'one', a: '' }, null, { q: longQ, a: 'long', end: 'stopped' }, ...Array.from({ length: 7 }, (_, i) => ({ q: `q${i}`, a: `a${i}` }))],
];
for (const t of threads) historyCases.push({ thread: t, keep6: historyMessages(t), keep2: historyMessages(t, 2) });
out.history = historyCases;
out.ends = ['stopped', 'quiet', 'cut', 'done', '', 'other'].map((e) => ({ end: e, words: endWords(e) }));
out.partial = [['{"values":{"type":"A","cfm":"25', 'cfm'], ['{"values":{"type":"A\\"B","cfm":"25', 'type'], ['{"note":"half \\u00', 'note'], ['{"note":"esc\\', 'note'], ['{"a" : "b"}', 'a'], ['{}', 'x']].map(([j, k]) => ({ json: j, key: k, got: partialString(j, k) }));

for (const name of SETS) {
  const bytes = new Uint8Array(fs.readFileSync(pdfOf(name)));
  const result = await readSet(bytes, { pdfjs });
  const m = buildModel(result, { file: `${name}.pdf` });
  const airTypes = result.airTypes || null;
  const app = { result, model: m, review: { v: 1, engine: 'test', items: {} } };
  const rows = [];
  for (const l of m.lists) for (const r of l.rows.slice(0, 4)) rows.push(r);
  const doc = await pdfjs.getDocument({ data: bytes.slice(), disableFontFace: true, isEvalSupported: false }).promise;
  const cases = [];
  for (const [ri, row] of rows.entries()) {
    const q = defaultQuestion(row);
    const schema = answerSchema(row);
    const cells = effective(row, app.review).cells;
    const thread = ri % 3 === 0 ? [] : threads[ri % 3];
    const messages = askMessages(row, cells, q, 'data:image/png;base64,QUJD', thread);
    const good = Object.fromEntries(row.fields.map((f, i) => [f.key, made(f, i)[0]]));
    const bad = Object.fromEntries(row.fields.map((f, i) => [f.key, made(f, i)[(i + ri) % 2]]));
    const answer = { values: good, sure: ri % 2 === 0, note: `Read from "${row.label}"` };
    const json = JSON.stringify(answer);
    const live = [];
    for (let k = 0; k <= json.length; k += 5) live.push({ text: json.slice(0, k), thinking: k === 0, got: liveAnswer(row, json.slice(0, k), k === 0) });
    live.push({ text: '  The tag says A.  ', thinking: false, got: liveAnswer(row, '  The tag says A.  ') });
    live.push({ text: '', thinking: false, got: liveAnswer(row, '') });
    const gate = [good, bad, {}, Object.fromEntries(row.fields.map((f) => [f.key, `  ${made(f, 0)[0]}  `]))].map((values) => ({ values, got: aiCells.call({ result }, row, values) }));
    const told = [
      { r: { answer, model: 'served-model', raw: json }, model: 'asked-model' },
      { r: { answer: { values: { [row.fields[0]?.key || 'x']: ' 7 ' }, sure: false, note: '' }, raw: '' }, model: 'asked-model' },
      { r: { answer: null, raw: 'I cannot tell.' }, model: 'asked-model' },
      { r: { answer: 'words', raw: '' }, model: 'asked-model' },
    ].map(({ r, model: mm }) => ({ r, model: mm, got: answerText(row, r.answer && typeof r.answer === 'object' ? r.answer : null, r, mm), row: r.answer && typeof r.answer === 'object' ? askRowAnswer(row, r, mm) : null }));
    const corrected = {};
    row.fields.forEach((f, i) => { if (i % 3 === 0) corrected[f.key] = 'Twelve By Ten'; else if (i % 3 === 1) corrected[f.key] = good[f.key]; });
    const scored = [good, { ...Object.fromEntries(Object.keys(good).map((k) => [k, 'twelve by  ten'])) }, {}].map((values) => ({ values, got: scoreAnswer(row, corrected, values) }));
    let crop = null;
    if (row.box && row.page) {
      const pg = await doc.getPage(row.page);
      const rot = ((((pg.rotate ?? 0) % 360) + 360) % 360);
      const view = { rot, vp1: pg.getViewport({ scale: 1, rotation: rot }), toUser: invertMatrix(shownFrame(pg.view, rot).m), el: {}, doc: {}, n: row.page };
      view.W = view.vp1.width; view.H = view.vp1.height;
      let rendered = null;
      view.pg = { render: (o) => { rendered = { transform: o.transform, viewport: [o.viewport.width, o.viewport.height] }; return { promise: Promise.resolve() }; } };
      view._viewport = (s) => pg.getViewport({ scale: s, rotation: rot });
      view._rectPx = rectPx;
      view._vpPt = vpPt;
      const pic = await picture.call(view, row.box);
      crop = { W: view.W, H: view.H, rect: rectPx.call(view, row.box), width: pic.canvas.width, height: pic.canvas.height, transform: rendered.transform, viewport: rendered.viewport, drawn: pic.canvas.drawn };
      const small = await picture.call(view, row.box, { pad: 0.5, px: 300, maxPx: 200 });
      crop.small = { width: small.canvas.width, height: small.canvas.height, transform: rendered.transform, drawn: small.canvas.drawn };
    }
    cases.push({ row: row.id, question: q, schema, cells, thread, messages, live, gate, told, corrected, scored, crop });
  }
  // AI Fill on each sheet with rows to check: made-up answers (none, empty, good, partly bad) in turn
  const fills = [];
  // (the reviews AI Fill starts from: nothing reviewed, and every row with a place on its sheet holding an earlier AI
  // answer - so to check again)
  const earlier = { v: 1, engine: 'test', items: {} };
  for (const l of m.lists) for (const r of l.rows) if (r.box && r.page) earlier.items[r.id] = { s: 'edited', ai: { model: 'earlier', at: '' }, t: '' };
  for (const [start, s] of m.sheets.flatMap((x) => [[0, x], [1, x]])) {
    app.review = start ? JSON.parse(JSON.stringify(earlier)) : { v: 1, engine: 'test', items: {} };
    const from = JSON.parse(JSON.stringify(app.review));
    const sheetRows = rowsOnSheet(app, s.n);
    if (!sheetRows.length) continue;
    const answers = sheetRows.map((row, i) => {
      if (i % 4 === 0) return null;
      if (i % 4 === 1) return { values: Object.fromEntries(row.fields.map((f) => [f.key, ''])), sure: false, note: '', model: 'fill-model' };
      if (i % 4 === 2) return { values: Object.fromEntries(row.fields.map((f, k) => [f.key, made(f, k)[0]])), sure: true, note: 'ok', model: 'fill-model' };
      return { values: Object.fromEntries(row.fields.map((f, k) => [f.key, made(f, k)[(k + 1) % 2]])), sure: false, note: 'mixed', model: 'served' };
    });
    toasts = [];
    const self = { ...app, review: app.review, _askRow: async (row) => answers[sheetRows.indexOf(row)], _aiCells: aiCells, _setReview(rv) { this.review = rv; } };
    await aiFillRows.call(self, sheetRows, 'fill-model', {}, { text() {} });
    const items = JSON.parse(JSON.stringify(self.review.items));
    for (const it of Object.values(items)) { delete it.t; if (it.ai) it.ai.at = ''; }
    fills.push({ sheet: s.n, from, rows: sheetRows.map((r) => r.id), answers, items, toasts });
    // Score: the rows a person corrected by hand (every third row filled kept as the person's own: ai taken away), the
    // engine's reading asked again with the same made-up answers
    let corr = self.review;
    for (const [id, it] of Object.entries(corr.items)) if (it.ai) corr = { ...corr, items: { ...corr.items, [id]: { ...it, ai: undefined } } };
    corr = JSON.parse(JSON.stringify(corr));
    const pairs = correctedOf({ model: m, review: corr });
    const asked = {};
    const scoreSelf = {
      _askRow: async (row) => {
        const i = sheetRows.indexOf(row);
        const a = i % 3 === 0 ? null : i % 3 === 1 ? answers[i] ?? null : { values: Object.fromEntries(row.fields.map((f, k) => [f.key, k % 2 ? ' twelve  BY ten ' : made(f, k)[0]])), sure: true, note: '', model: 'score-model' };
        asked[row.id] = a ? a.values : {};
        return a;
      },
    };
    const scoredAll = await aiScoreRows.call(scoreSelf, pairs, 'score-model', {}, { text() {} });
    fills[fills.length - 1].score = { review: corr, pairs: pairs.map(([r, c]) => [r.id, c]), total: scoredAll.total, n: scoredAll.n, rows: scoredAll.rows.map(({ row, s: sc }) => ({ row: row.id, values: asked[row.id], s: sc })) };
  }
  // the thread of a row: questions added (the last 12 kept), Start Over
  let rv = { v: 1, engine: 'test', items: {} };
  const r0 = rows[0];
  for (let i = 0; i < 14; i++) rv = addThread(rv, r0, { q: `q${i}`, a: `a${i}`, model: 'm', at: `t${i}` });
  const threadKept = rv.threads[r0.id].map((t) => t.q);
  const cleared = clearThread(rv, r0).threads;
  out.sets.push({ set: name, airTypes: airTypes ? Object.keys(airTypes).sort() : null, cases, fills, thread: { row: r0.id, kept: threadKept, cleared } });
  console.log(name, 'rows', cases.length, 'fills', fills.length, 'crops', cases.filter((c) => c.crop).length);
  await (doc.destroy ? doc.destroy() : doc.loadingTask?.destroy?.());
  result.close?.();
}
fs.writeFileSync(OUT, JSON.stringify(out, null, 1));
