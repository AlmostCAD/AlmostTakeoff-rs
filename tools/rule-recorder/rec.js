// The recording half of tools/rule-recorder (copied into the engine copy as __rec.js by record.sh).
// Records each call of a wrapped engine function: its arguments as they were handed in, what it returned, and the
// arguments after (what it changed in them), written as JSON at exit to $REC_OUT.
import fs from 'node:fs';
const cases = [];
const per = new Map();
const MAX = Number(process.env.REC_MAX || 80), MAXB = Number(process.env.REC_MAXB || 400000);
let depth = 0;
function snap(v) {
  const stack = new Set();
  const go = (x) => {
    if (x === undefined) return { __u: 1 };
    if (x === null || typeof x === 'boolean' || typeof x === 'string') return x;
    if (typeof x === 'number') return Number.isFinite(x) ? (Object.is(x, -0) ? 0 : x) : { __num: String(x) };
    if (typeof x === 'function') return { __fn: x.name || 'fn' };
    if (typeof x === 'bigint') return Number(x);
    if (stack.has(x)) return { __cycle: 1 };
    if (x instanceof WeakMap || x instanceof WeakSet) return { __weak: 1 };
    if (ArrayBuffer.isView(x)) return Array.from(x);
    const name = x.constructor && x.constructor !== Object && x.constructor !== Array ? x.constructor.name : null;
    if (name === 'SegIndex') return { __index: 1 };
    stack.add(x);
    let o;
    if (x instanceof Map) o = { __map: [...x.entries()].map(([k, y]) => [go(k), go(y)]) };
    else if (x instanceof Set) o = { __set: [...x].map(go) };
    else if (Array.isArray(x)) o = x.map(go);
    else {
      o = name && !(x instanceof Map) ? { __class: name } : {};
      for (const [k, y] of Object.entries(x)) o[k] = go(y);
    }
    stack.delete(x);
    return o;
  };
  return go(v);
}
// a function handed in, evaluated where the call will use it (what the port is handed instead)
const fnOver = (fn, items) => (typeof fn === 'function' ? items.map((x) => { try { return !!fn(x); } catch { return null; } }) : null);
const HOOKS = {
  'systems.assignSystems': (a) => ({ devSys: typeof a[1]?.devSys === 'function' ? a[0].map((r) => { try { return a[1].devSys(r) ?? null; } catch { return null; } }) : null, vavLike: fnOver(a[1]?.vavLike, a[0]) }),
  'ducts.sizeLabelsOf': (a) => ({ thin: fnOver(a[1]?.thin, a[1]?.segs || []) }),
  'ducts.leaderOfLabel': (a) => ({ thin: fnOver(a[3], a[1] || []) }),
  'vavbox.placeVavBoxes': (a) => ({ thin: fnOver(a[2]?.thin, a[2]?.segs || []) }),
  'vavbox.controlsBoxesNear': (a) => ({ thin: fnOver(a[4], a[2] || []) }),
  'notduct.tagBoxOf': (a) => ({ equip: fnOver(a[3], (a[1] || []).map((l) => l.t)) }),
  'fontorder.solveOrder': (a) => {
    const gids = new Set([...(a[0]?.uses?.keys?.() || []), ...(a[0]?.runs || []).flat().filter((g) => g != null)]);
    const box = typeof a[0]?.box === 'function' ? Object.fromEntries([...gids].map((g) => [g, a[0].box(g) ?? null])) : null;
    const empty = typeof a[0]?.empty === 'function' ? Object.fromEntries([...gids].map((g) => [g, !!a[0].empty(g)])) : null;
    return { box, empty };
  },
  'notduct.notDuct': (a) => ({ equip: fnOver(a[1]?.isEquipTag, (a[1]?.lines || []).map((l) => l.t)) }),
};
export function __rec(mod, name, f) {
  return function (...args) {
    // (only the outermost call of a wrapped function: an inner one is part of it)
    if (depth > 0) return f.apply(this, args);
    const key = `${mod}.${name}`;
    const n = per.get(key) || 0;
    if (n >= MAX) return f.apply(this, args);
    let before, ev = null;
    try { ev = HOOKS[key] ? JSON.parse(JSON.stringify(HOOKS[key](args))) : null; } catch { ev = null; }
    try { before = JSON.stringify(snap(args)); } catch { before = null; }
    depth++;
    let out;
    try { out = f.apply(this, args); } finally { depth--; }
    if (before && before.length < MAXB && !(out && typeof out.then === 'function')) {
      try {
        const o = JSON.stringify(snap(out)), after = JSON.stringify(snap(args));
        if (o.length < MAXB) {
          cases.push({ fn: key, test: process.env.REC_TEST || '', args: JSON.parse(before), out: JSON.parse(o), after: after === before ? null : JSON.parse(after), ...(ev ? { eval: ev } : {}) });
          per.set(key, n + 1);
        }
      } catch { /* not recordable */ }
    }
    return out;
  };
}
process.on('exit', () => {
  if (process.env.REC_OUT && cases.length) fs.writeFileSync(process.env.REC_OUT, JSON.stringify(cases));
});
