// Gathers the calls a recording copy of the JS engine made while its own unit tests ran (made-up geometry only: the
// engine's test files, never a drawing set) into tests/fixtures/rules/<module>.json: per call the function, the test
// file it came from, its arguments as handed in, what it returned and its arguments after (null when unchanged), and
// what a function handed in gave where the call uses it (eval: a seg predicate over the segs, a run's system...). The
// Rust crates' rule_cases tests call their own port of each function on the same arguments and compare.
//
//   node tools/rule-cases.mjs <dir of recordings (one JSON per JS test file)>
//
// The recording copy wraps each listed engine function (scratch: an engine copy with `f = __rec(mod, name, f)` after
// each function, its calls written at exit); a call nested in another recorded one is left out.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const OUT = path.join(here, '..', 'tests', 'fixtures', 'rules');
const dir = process.argv[2];
const PER_FN = 40, MAX_CASE = 150000;
const byMod = new Map();
const seen = new Set();
for (const f of fs.readdirSync(dir).sort()) {
  for (const c of JSON.parse(fs.readFileSync(path.join(dir, f), 'utf8'))) {
    const s = JSON.stringify([c.fn, c.args]);
    if (s.length > MAX_CASE) continue;
    const h = crypto.createHash('sha1').update(s).digest('hex');
    if (seen.has(h)) continue;
    seen.add(h);
    const [mod, fn] = c.fn.split('.');
    const m = byMod.get(mod) || new Map();
    const list = m.get(fn) || [];
    if (list.length >= PER_FN) continue;
    list.push({ test: c.test, args: c.args, out: c.out, after: c.after, ...(c.eval ? { eval: c.eval } : {}) });
    m.set(fn, list);
    byMod.set(mod, m);
  }
}
fs.mkdirSync(OUT, { recursive: true });
for (const [mod, m] of byMod) {
  const obj = Object.fromEntries([...m.entries()].sort());
  fs.writeFileSync(path.join(OUT, `${mod}.json`), JSON.stringify(obj));
  console.log(mod, [...m.entries()].map(([k, v]) => `${k} ${v.length}`).join(', '));
}
