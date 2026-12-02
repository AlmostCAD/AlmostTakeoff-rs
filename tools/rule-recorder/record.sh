#!/bin/bash
# Records the calls the JS engine makes while its own unit tests run (made-up geometry only: the engine's test files,
# never a drawing set) and gathers them into tests/fixtures/rules (tools/rule-cases.mjs).
#   bash tools/rule-recorder/record.sh [engine repo (default: $ALMOSTCAD_SRC)] [work dir (default a new temp dir)]
# A copy of the engine is made in the work dir with each listed function wrapped (instrument.py: `f = __rec(mod, name,
# f)` after it, rec.js writing its calls at exit); the rest of the repo is linked; each test file runs on the copy.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
J=${1:-${ALMOSTCAD_SRC:?give the AlmostCAD JavaScript source folder as the first argument or set ALMOSTCAD_SRC}}
W=${2:-$(mktemp -d)}
mkdir -p "$W/src/jdtakeoff" "$W/test" "$W/out"
ln -sfn "$J/node_modules" "$W/node_modules"
cp "$J/package.json" "$W/"
for d in "$J"/src/*; do b=$(basename "$d"); [ "$b" = jdtakeoff ] || ln -sfn "$d" "$W/src/$b"; done
rm -rf "$W/src/jdtakeoff/engine" && cp -r "$J/src/jdtakeoff/engine" "$W/src/jdtakeoff/"
cp "$J/src/jdtakeoff/standards.json" "$W/src/jdtakeoff/"
ln -sfn "$J/test/fixtures" "$W/test/fixtures"
cp "$HERE/rec.js" "$W/src/jdtakeoff/engine/__rec.js"
python3 "$HERE/instrument.py" "$W/src/jdtakeoff/engine"
rm -f "$W"/out/*.json
for t in crossing-r7 dualduct-r8 ducts ducts3 ducts4 existing-label fontorder hidden hiddenleg-r8 layers leaders marks notduct-r8 notduct riserbox rooms round round10 round11 round12 round9 scalecheck sheetindex shoes systems tables tags units wallgrille schedules-r8; do
  cp "$J/test/jdtakeoff-$t.test.mjs" "$W/test/"
  (cd "$W" && REC_TEST=$t REC_OUT="$W/out/$t.json" timeout 300 node --test "test/jdtakeoff-$t.test.mjs" 2>&1 | grep -E "^# fail [1-9]" && echo "FAILED $t") || true
done
node "$HERE/../rule-cases.mjs" "$W/out"
echo "recorded in $W"
