# Parity with the JavaScript engine (engine 1.22)

What the Rust readers do against what the JavaScript AlmostTakeoff engine does, rule by rule: every ground truth the
engine was built on and every reading function of its modules, checked as **ported**, **partly** or **missing**, with
what proves it. "Before" is the Rust port as it stood at 7d68066 (the start of this work), "Now" is this branch.

## How it is held to the JS engine

Three kinds of test, each comparing with what the JS engine itself gives (never with numbers typed by hand):

- **Rule cases** (`RC n` below): every call of 80 reading functions the JS engine made while its own unit tests ran on
  made-up geometry, kept in `tests/fixtures/rules/<module>.json` (924 calls; `tools/rule-recorder/record.sh` runs the
  engine's test files through a recording copy of the engine, `tools/rule-cases.mjs` gathers the calls). Each crate's
  `tests/rule_cases.rs` makes the same call on the port and compares every field (`tests/rule_cases_common.rs`). A call
  the port cannot be handed as it is (a function handed in that was not recorded where it is used) is left out and
  counted: 2 of 924 are left out (`notDuct` calls whose faces are none of the walls handed in).
- **Page fixtures** (`FX`): made-up sets read end to end, PDF in, by both engines - the eight sample sets and four sets
  drawn to put the rules to work (`tools/rules-fixtures.py` -> `tests/pdf/rules-*.pdf`: rules-ducts, rules-tags,
  rules-sched, rules-pens). `tools/golden.mjs` and `tools/dump-fixtures.mjs` dump what the JS engine reads; the golden
  tests of setread, model, plan, planread, systems, layers, pipeline, exports and review compare, and
  `crates/planread/tests/parity.rs` compares every field of every plan view (not only the fields the golden test names).
- The crates' own unit tests ported from the JS tests where a scenario needs more than one call (ducts `links.rs`,
  `marks.rs`, plan `tags.rs`, pipeline `legend.rs`, `ocr.rs`).

## What was found and changed

| # | Finding | Rule(s) | Before | Now |
|---|---|---|---|---|
| F1 | Distances were a correctly rounded hypot; JS's `Math.hypot` (V8) differs in the last bit for about a third of drawing coordinates, which broke ties the other way (three round devices of one score came out in another order). `js_hypot` / `.jhypot()` in the model crate reproduces V8's to the bit (checked on a million random pairs) and every reading crate uses it. | every distance rule | partly | ported |
| F2 | The sheet's lines were classed by the settled runs' systems, not the design takeoff's: a run past an inline fan (renamed by `systemsAcrossFans`), a riser's label or a louver gave another system in JS. `layer_runs_of_design` takes the design's runs as `classifyPage` does. | layers: duct lines by system | partly | ported |
| F3 | The page model could not read a schedule row flagged as JS writes it (`{ key, text }`): a JS dump of a set with "One row for RTU-3,4" failed. | model: schedule rows | partly | ported |
| F4 | The Layers list's tree, a class's label and parent, whether a class shows when its parent is hidden. | layers.js layerTree / layerShown / layerLabel / layerParent | missing | ported |
| F5 | `systemsAcrossFans`, `systemsAtFans`, `facesUnit`, `turnsInto` were written inline / private; now functions of their own (as in JS), held to the JS calls. | exports | ported | ported |
| F6 | A duct link written by the port could not be read back (its false flags left out, then required). | model of links | partly | ported |
| F7 | The tests read the fixtures' numbers up to an ulp off (serde_json's fast float parsing): `float_roundtrip` on. The pipeline's golden test compared the air types' order with a sorted map: it reads the JS object's order now. | test harness | - | - |

Known and left as it is: JS's `Math.sin / cos / atan2` (V8's own library) and the system's can differ in the last bit
too; no difference they make has shown in any fixture or rule case. A rule whose result hangs on such a bit would show
in the parity test the way F1 did.

## Ground truths (the takeoff-engine skill)

| GT | Rule | Rust | Evidence | Before | Now |
|---|---|---|---|---|---|
| 1-3 | Text judged per font; dead text of a model export by glyph id (cmap -> gid -> post name / Mac order), outline fingerprints and the glyph library; walking pdf.js's operator list | fonts (decode, truetype, library), pdfread (walk, ops) | FX glyph-set, sample sets (dead TrueType + CID), setread golden; review/library tests | ported | ported |
| 4 | Wall pairs (fit, rungs, side-by-side gap, cross lines, narrower well-made pair, broken wall), 1 1/4" one-width rule, size tags by plan width, leaders (dot / one shoulder), sizes carried, runouts to necks, VAV inlets, pieces inside fittings | ducts (ducts, graph), systems settle | RC wallsOf 36, pairWalls 33, stretchesOf 15, labelStretches 9, linkStretches 34, chainRuns 7, neckSize 8; FX all | ported | ported |
| 4b | VAV boxes by their controls box and bar; casing cut out; older fallbacks; boxes hung on the casing (0.120.0) | ducts vavbox | RC placeVavBoxes 10, controlsBoxesNear 1, hungBoxesNear 1, cutCasings 4, markVavs 8; FX sample sets, rules-ducts | ported | ported |
| 5, 20 | Ruled grids (rules snapped along their own line, 3 pt merge), typed columns, sections inheriting the head's headers, headerless tables, unknown kind kept only titled SCHEDULE | schedules grid / schedules, setread | FX sample sets, raster-table, rules-sched (head + three section tables); pipeline golden takeoff schedules | ported | ported |
| 6 | Scale per view; plan views 1/8" to 1/4" (enlarged to 1/2") | sheets, planread default_plan_view | RC scaleOf 11; FX all | ported | ported |
| 7, 21 | Air devices geometry-first; tags: diamonds, type over bar, ovals of chords, cfm alone, TYP forms, unit tags and OED no device, unknown type written like listed ones, lay-in faces | plan tags / symbols | RC findTags 7, findTypeTags 12, findCfmLabels 10, linkTags 6, dropOpenEndBySize 3, findRoundDevices 3; FX rules-tags (bar, oval, cfm, TYP. OF, TYPICAL OF, 545 CFM, EF-1 over CFM) | ported | ported |
| 8 | Ask AI one row at a time, never counting | review (automation) | review tests | ported | ported |
| 9 | Heights not read; risers: boxes at ends, round risers, keynotes naming risers | ducts endsymbols, keynotes | RC endSymbol 26, roundRisers 4, readKeynotes 6, keyedTags 5; FX rules-ducts (riser box, round riser) | ported | ported |
| 10 | Dampers and access panels as marks; "volume dampers in all runouts" | ducts marks | RC readMarks 32, dampersInRunouts 16; FX rules-ducts (FD, AP, VD) | ported | ported |
| 11 | Over / under crossings, runout elbows, offsets, tee into a transition, turn symbol at a corner, two tags of one width, cropped views, open-ended tag, keynotes, units in the duct pen, wall grilles, transfer ducts | ducts graph, planread crop | RC linkStretches 34 (ducts4, hidden, crossing), offsetsOf 3, cropEdges 4; ducts links.rs | ported | ported |
| 12 | A branch is its main's system: label > VAV > main > device service > tag letters > tree vote (close call) > carried / symbol / default; flags, label-vs-label capped | systems | RC assignSystems 28, sysOfTag 37; FX all (settled systems golden) | ported | ported |
| 13 | Every line and word classed (OCG names, the engine's reading, pens and geometry) | layers | RC classOfLayerName 10; FX layers golden (12 sets) | partly (F2) | ported |
| 14 | Pages read as shown (/Rotate) | pdfread frame, exports sheetPlacement | FX sample-set-r90 / -r270 | ported | ported |
| 15 | A font with no names keeps an order of its own (shift proved from the text, pooled, read again) | fonts fontorder, setread rereads | RC letterScore 3, shapeOf 10, solveOrder 19; FX order-set | ported | ported |
| 16, 23 | Sheet index: DUCTWORK titles, views decide the kind, KEY PLAN never a view, scales in pieces, two-line titles, title size, letter-spaced numbers, notes blocks never end an area | sheets | RC readSheet 33, kindOf 18, scaleOf 11; FX rules-tags (notes column, key plan, section at plan scale) | ported | ported |
| 17, 24 | SHX text beside a live title block to OCR; tiles | pipeline ocr | ocr golden, ocr.rs | ported | ported |
| 18 | Optional-content groups read | pdfread | FX layered | ported | ported |
| 19 | Schedule rules plotted as picture tiles | pdfread raster | FX raster-table | ported | ported |
| 22 | Units drawn as boxes in the duct pen left out (leaveOutUnits) | ducts | RC leaveOutUnits 10; FX rules-ducts (RTU box) | ported | ported |
| 25 | Leaders and the duct pen by set: middle leader pen, arrowheads, OCR pad; duct pen the heaviest with 15% / 10% of long lines | planread ducts (mid_leader_pen, duct pen), ducts arrowTip | RC arrowTip 3, labelLeaders 8, leaderOfLabel 4, sizeLabelsOf 8, ductSegs 5; FX rules-pens (1.7 / 0.72 pens, 0.54 leaders to arrowheads) | ported | ported |
| 26 | Pipes and tag boxes pair like ducts: pipe labels, one side dashed, tag boxes | ducts notduct | RC pipeText 40, pipeLabelOf 9, oneSideDashed 7, closedBox 4, tagBoxOf 12, notDuct 15, notDuctFlags 9; FX rules-ducts | ported | ported |
| 27 | Shoe taps, ducts passing under (dashes, ticks), hidden runouts, stacked ducts | ducts graph | RC linkStretches (shoes, hidden); FX rules-ducts (shoe, dashed crossing) | ported | ported |
| 28 | Round 7: existing work, units, risers (box as deep as the duct, own label), side registers, round devices, scale read from labels, every leader followed, crossings drawn thin, rooms, OCR cache | plan, ducts, planread | RC existingAcross 19, endSymbol 26, findRooms 13, onLeaders 20; FX rules-pens (roof plan read at 1/4"), rules-ducts (existing label) | ported | ported |
| 29 | Round 8: units by their tags (cabinets, unitsBeside), services FLUE / CAI, the spec (clear inside, liner), dual duct boxes, hidden branch, list schedules / tag lists / head split / dashes, pipe labels past an end | ducts notduct / graph, schedules, pipeline spec | RC unitsBeside 14, cabinetsOf 5, tagBars 5, markVavs 8, ductSpec 4, sizeLabel 21; FX rules-sched (list, RTU-3,4, ITEM NO. split, GS—DW, UH-X), rules-ducts (spec) | partly (F3) | ported |
| 30 | Round 12: view titles as big as their scale line, side views at plan scale, column gaps, lined ducts, refrigerant lines, liner outlines, louvers, condensing units, instruments, pipe notes, duct pen by label support, facing a unit, S-bends, systems at / across fans | sheets, ducts, notduct, exports | RC linesSideBySide 16, linerInside 16, louverOutline 4, instrumentOf 2, penLabelSupport 2, offsetsOf 3, facesUnit 13, turnsInto 13, systemsAcrossFans 14, systemsAtFans 13; FX rules-sched (a title as big as its scale line, lined duct, louver), rules-tags (inline fan) | ported | ported |

## Engine modules

| Module | Functions | Rust | Evidence | Before | Now |
|---|---|---|---|---|---|
| vavbox.js | placeVavBoxes, controlsBoxesNear, hungBoxesNear, cutCasings, casingOf | ducts::vavbox | RC 16; FX | ported | ported |
| endsymbols.js | endSymbol, existingAcross, roundRisers, breaks | ducts::endsymbols | RC 49; FX | ported | ported |
| marks.js | readMarks, dampersInRunouts, triangles, words | ducts::marks | RC 48; ducts marks.rs | ported | ported |
| tags.js | findTags, findTypeTags, findCfmLabels, linkTags, dropOpenEndBySize, typicalOf | plan::tags | RC 38; FX rules-tags; plan tags.rs | ported | ported |
| symbols.js | findAirDevices, findRoundDevices, side registers | plan::symbols | RC 3; FX | partly (F1) | ported |
| plan.js | readPlan, findRooms, findVavs, existing devices | plan::plan | RC findRooms 13; FX plan golden | ported | ported |
| rasterlines.js | picture rules for grid.js (pictureOf / luma are pdf.js's picture wait: the port decodes pictures itself) | pdfread raster | FX raster-table | ported | ported |
| grid.js | pageTables, snapping, headers / inherit | schedules::grid, setread | FX sample sets, raster-table, rules-sched | ported | ported |
| schedules.js | readSchedule, scheduleKind, numOf, sizeOf, readCells, splitHeadIntoData, readList, TAG_LIST, unitPrefix, repairTag, takeoffSchedules | schedules | RC 73; FX rules-sched; pipeline golden | ported | ported |
| sheets.js | readSheet, kindOf, scaleOf, titledAsPlan, views | sheets, planread | RC 62; FX | ported | ported |
| fontorder.js | letterScore, shapeOf, solveOrder | fonts::fontorder | RC 32; FX order-set | ported | ported |
| layers.js | classifyPage (ocg, engine, style tiers; grid lines, dimensions, hatches) | layers | FX layers golden (12 sets) | partly (F2) | ported |
| layers.js | classOfLayerName | layers | RC 10 | ported | ported |
| layers.js | layerTree, layerShown, layerLabel, layerParent | layers | RC 5 | missing (F4) | ported |
| systems.js | assignSystems, sysOfTag, devSays | systems | RC 65; FX | ported | ported |
| ducts.js | ductSegs, penLabelSupport, symbolPenSegs, wallsOf, pairWalls, sizeLabel, leaveOutUnits, sizeLabelsOf, leaderOfLabel, labelLeaders, anyLeaderEnd, onLeaders, traceLeader, smallShapes, arrowTip, stretchesOf, scaleFromLabels, labelStretches | ducts::ducts | RC 174; FX | ported | ported |
| ductgraph.js | linkStretches (shoeAt, hiddenTo, hiddenLeg, solidOver, wallRunsOn, xCrossed, stacked), markVavs, vavPoint, offsetsOf, chainRuns, dropOverCasings | ducts::graph | RC 52; ducts links.rs; FX | ported | ported |
| notduct.js | pipeText, tagBars, pipeLabelOf, oneSideDashed, closedBox, cabinetsOf, nameCabinets, linesSideBySide, louverOutline, linerInside, unitsBeside, tagBoxOf, lineIndex, dashOfLine, instrumentOf, notDuct, notDuctFlags | ducts::notduct, exports | RC 166 | ported | ported |
| keynotes.js | readKeynotes, keyedTags | ducts::keynotes | RC 11; FX | ported | ported |
| legend.js | readLegend, findSymbols, placement | ducts::legend | pipeline legend.rs; FX sample sets | ported | ported |
| spec.js | ductSpec | pipeline::spec | RC 4; FX rules-ducts | ported | ported |
| index.js | readDucts, midLeaderPen, louverNotes, cropEdges, planWhy, defaultPlanView, readSet's flags | planread, pipeline | RC cropEdges 4; FX all (midLeaderPen: rules-pens) | ported | ported |
| words.js, vocab.js, pageread.js, fontdecode.js, truetype.js, pdffonts.js, textlayer.js | words and lines, the text gate, the page walk, font programs, broken text layers | words, fonts, pdfread, setread | setread golden (12 fixtures), words tests | ported | ported |
| setread.js | openSet, rereads, OCR places | setread, pipeline | setread golden, model test | ported | ported |
| exports.js | settlePlan (bindNearDevices, necks, systems), designTakeoff, facesUnit, turnsInto, systemsAcrossFans, systemsAtFans, teesAtElbows, flexBack, connectTerminals / forJdcad, engineJob, takeoffCsv, sheetDesign | systems::settle, exports | RC 95; exports golden (12 sets) | ported | ported |
| exports.js | jductcamItems (the AlmostCAM job) | - | the review tool says it is not in this AlmostTakeoff yet | missing | missing |
| ocr.js | strokeText, ocrTiles, coreWords, OCR picture reads | pipeline::ocr | ocr golden, ocr.rs | ported | ported |
| dxf.js, dxfpage.js, dxfpdf.js | a DXF plotted and read | dxf | dxf golden and plot golden | ported | ported |

## Counts

Ground truths (25 rows above, all 30 numbered truths): before 23 ported, 2 partly, 0 missing; now 25 ported.
Engine modules (28 rows above): before 24 ported, 2 partly, 2 missing; now 27 ported, 1 missing (`jductcamItems`,
the AlmostCAM job: not a reading rule, out of the reading crates).
Altogether (53 rows): before 47 ported, 4 partly, 2 missing; now 52 ported, 0 partly, 1 missing.
Findings (F1-F6): 1 missing and 4 partly before, all ported now.

## Running it again

```
python3 tools/rules-fixtures.py                       # the rule fixtures (made up, reproducible byte for byte)
node tools/golden.mjs                                 # the JS reading layer's goldens (ONLY=a.pdf,b.pdf to limit)
node tools/dump-fixtures.mjs "$ALMOSTCAD_SRC" tests/fixtures [set,set]   # the JS plan readers and exports
bash tools/rule-recorder/record.sh "$ALMOSTCAD_SRC"  # the rule cases from the JS engine's own unit tests
cargo test --workspace --no-fail-fast -- --skip tesseract_
```
A new rule fixture set goes in `tests/fixtures/rule-sets.txt` and in the golden tests' `SETS` lists.
