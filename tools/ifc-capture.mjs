// Captures the made-up building models AlmostCAD's own tests read (every IFC text, and the Revit parameters handed with
// it, that its readIfc is given), for the model reader's golden tests (tools/dump-ifc-golden.mjs).
//
//   IFC_CAPTURE=<dir> node --import <this file> <a test file of AlmostCAD's>
//
// Each model is written once to <dir>/<sha1>.ifc (and <sha1>.params.json when it came with parameters). Nothing of the
// test changes: readIfc is wrapped, not replaced.
import { isMainThread } from 'node:worker_threads';
import { register } from 'node:module';

if (isMainThread && !globalThis.__ifcCaptureHooked) {
  globalThis.__ifcCaptureHooked = true;
  register(import.meta.url);
}

export async function load(url, context, next) {
  const r = await next(url, context);
  if (!/\/engine\/ifc\.js$/.test(url)) return r;
  const src = String(r.source).replace('export function readIfc(', 'function readIfc__(');
  const wrap = `
import * as __fs from 'node:fs';
import * as __crypto from 'node:crypto';
export function readIfc(text, o = {}) {
  const dir = process.env.IFC_CAPTURE;
  if (dir) {
    const params = o && o.params ? JSON.stringify(o.params) : null;
    const h = __crypto.createHash('sha1').update(text).update(params || '').digest('hex').slice(0, 12);
    __fs.mkdirSync(dir, { recursive: true });
    __fs.writeFileSync(dir + '/' + h + '.ifc', text);
    if (params) __fs.writeFileSync(dir + '/' + h + '.params.json', params);
  }
  return readIfc__(text, o);
}
`;
  return { ...r, source: src + wrap, shortCircuit: true };
}
