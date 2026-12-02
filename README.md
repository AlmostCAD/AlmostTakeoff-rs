# AlmostTakeoff (Rust)

The next AlmostTakeoff engine, in Rust: reads a mechanical drawing set (PDF) into its sheet index,
schedules, plan counts and duct runs, for review and for AlmostCAD and AlmostCAM.

- License: MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`). The licenses of everything it is
  built from are in `THIRD-PARTY-LICENSES.md` (made by `python3 tools/third_party_licenses.py`). The AlmostCAD-family
  names, logos and icons are not covered by those licenses: all rights reserved.

## The plan readers

- `crates/model`: the page model the readers read (glyphs, words, lines, segments with their pens, the shown frame,
  sheets with their views and scales, schedules), in the JavaScript engine's own JSON shape.
- `crates/geom`: the segment grid index and line helpers.
- `crates/plan`: rooms, air devices found by their faces, their tags (diamonds, bars, ovals, cfm labels, TYP n), VAV
  box labels.
- `crates/ducts`: wall pairs, stretches, size labels and leaders, what is not duct, VAV boxes on their casings, end
  symbols, links, carried sizes, runs, dampers and access panels, keynotes, legend symbols.
- `crates/planread`: every plan view of a set read from the model.
- `crates/systems`: each run's system down the tree of taps, and a view's runs settled.
- `crates/layers`: every line and word of a plan sheet given a class.
- `crates/pipeline`: a set read end to end from its PDF (the reading layer, the legend, every plan view, the flags).
- `crates/review`: the review - rows to check with why, accept / fix / leave out with undo, AI control's part badged
  AI and its values kept to check, kept beside the set as `<file>.review.json` - and the `almosttakeoff` tool's actions.
- `apps/almosttakeoff-cli`: `run <set> '<json request>'`, and `mcp --automation-read-root DIR --automation-write-root
  DIR`, an MCP server over stdio with AlmostCAD's `almosttakeoff` tool (it refuses files outside those folders).
- `crates/exports`: what is handed on - each plan view's design takeoff for AlmostCAD TAKEOFF, a sheet's takeoff with
  its air devices joined to its ducts, the takeoff engine's job.json, the CSV.
- `crates/modelread`: building models - an IFC file (or a Revit file the hub's Revit reader wrote as IFC, with the
  parameters Revit saved) read into its levels, systems, duct, air devices, boxes, units and rooms, each level put
  together into the design takeoff AlmostCAD TAKEOFF builds, and its CSV (the classic engine's ifc.js, rvtduct.js and
  ifcTakeoff.js). `tools/ifc-capture.mjs` captures the made-up models AlmostCAD's own tests read, and
  `tools/dump-ifc-golden.mjs` writes them to `tests/ifc` with the JavaScript reading of each as `tests/golden/ifc`.

How the readers are held to the JavaScript engine rule by rule, and what that found: `docs/parity.md`. The screen against
the classic AlmostTakeoff's, command by command and panel by panel (ported, partly, missing, and what is left):
`docs/classic-parity.md`; Next to Check and a click on the sheet are held to the classic page's own code
(`tools/review-walk.mjs` -> `tests/fixtures/review-walk.json`, `crates/review/tests/walk.rs`); so are Read a Duct Plan
(`tools/marked-plans.mjs`), the sheet's layers, marks and clicks (`tools/layer-walk.mjs`), Compare With Earlier Set
(`tools/compare-walk.mjs`) and the export layouts (`tools/layout-walk.mjs`), each writing its `tests/fixtures/*.json`. The rule cases
(`tests/fixtures/rules`, every call the JS engine makes in its own unit tests, written by `tools/rule-recorder/record.sh`)
are made again on the port by each crate's `tests/rule_cases.rs`; `tools/rules-fixtures.py` draws the made-up rule sets
(`tests/pdf/rules-*.pdf`, listed in `tests/fixtures/rule-sets.txt`) that every golden test reads beside the sample sets.

`tools/dump-fixtures.mjs` dumps the made-up fixture sets' pages and the JavaScript engine's results to
`tests/fixtures` (with what the JS engine hands on, `<set>.exports.json`); the crates' golden tests compare against
them, the pipeline's and the exports' reading the fixture PDFs in `tests/pdf` themselves.
