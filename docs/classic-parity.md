# The new AlmostTakeoff against the classic one (the screen)

`docs/parity.md` holds the readers to the classic engine rule by rule. This survey does the same for what a person
uses: the classic AlmostTakeoff's commands (its ribbon and the Ctrl+K list, which lists the ribbon), its keys, and the
review screen's panels, each against the new AlmostTakeoff (the window in `crates/ui`, run in the hub's AlmostTakeoff
tab as the web build in `apps/almosttakeoff-web`, with the hub's host page `src/almosttakeoff-rs/host.js`).

Classic files are under the hub's `src/jdtakeoff/`. **Ported**: a person does the same thing and gets the same
takeoff. **Partly**: the thing is there, with a difference said. **Missing**: not in the new one. "Before" is main at
c72b27a (the start of round 11, after round 10's survey), "Now" is this branch. Round 10's own before (main at 8608800)
was 36 ported, 11 partly, 17 missing; round 9's (main at 3a98f17) 16 ported, 17 partly, 31 missing.

## Commands (the ribbon and Ctrl+K: `ui/app.js` `#commands`, `RIBBON`)

| Classic command | Group | New | Before | Now |
|---|---|---|---|---|
| Open Drawing Set… (Ctrl+O) | READ | `set.open` Open… (the hub's Open box) | ported | ported |
| Read Again | READ | `set.reread` Read Again: read anew through the glyph library as it is, the review kept | ported | ported |
| Read a Duct Plan… (a box dragged round a plan, its scale) | READ | `plan.read` Read a Duct Plan… (toolbar): the box dragged on the sheet, its name and scale, the set read again with it; kept in the review's `sheetPlans` (no step of Undo), read the same by Read Again and the next opening, the other plans' checks following their views; held to the classic's readSet with sheetPlans (`tools/marked-plans.mjs`, `crates/review/tests/marked.rs`) | ported | ported |
| Compare With Earlier Set… (`engine/compare.js`) | READ | `set.compare` Compare With Earlier Set… (toolbar; the hub's dialog through `almosttakeoff:pick` for compare and the `compare` call): `review::compare`, held to the classic's compareSets / changesList / changesCsv (`tools/compare-walk.mjs`, `crates/review/tests/compare.rs`) | ported | ported |
| Get the ODA File Converter… | READ | the hub converts a DWG before it hands it over (no command of the program's) | partly | partly |
| Previous Set / Next Set (Ctrl+PageUp / PageDown) | SETS | `set.prev` / `set.next` Previous Set / Next Set (the arrows after the tabs, Ctrl+PageUp / Ctrl+PageDown): the tab before / after, round again at the ends (building models' tabs too: they share the strip) | partly | ported |
| Close Set (Ctrl+W) | SETS | `set.close` Close Set, a tab's close, Ctrl+W | ported | ported |
| Next to Check (N; Shift+N back) | REVIEW | `review.next` Next to Check (toolbar, N, Shift+N): the classic's `nextToCheck`, held to it (`crates/review/tests/walk.rs`) | ported | ported |
| Accept (A) | REVIEW | `review.accept`, each row's Accept, A: on to the next to check, "That was the last one to check"; a character is taught | ported | ported |
| Edit… (F2; `ui/dialogs.js` editRowDialog) | REVIEW | `review.edit` Fix… / each row's Fix, F2: every value of the row with what was read, checked as the classic checks, Leave it out; Use the Reading and Forget are the row's own buttons | ported | ported |
| Ask AI… (one row, a cropped picture, LM Studio) | REVIEW | `review.ask_ai` Ask AI… (toolbar, the row's card and its right-click): the picture of the row outlined in orange, the strict schema, the messages, the words as they come, the answer and Use This Answer's gate in `review::ask`, held to the classic's dialogs.js / askstream.js / app.js / sheetview.js (`tools/ask-walk.mjs`, `crates/review/tests/ask.rs`, the crop also in `crates/ui/tests/it/ask.rs`); the question asked through the hub (`almosttakeoff:ai` -> the hub's Local AI channel, its settings file, LAN only; `ai_answer`, `ai_chunk`); Stop / Esc keeps what came; Start Over; Server… (the shop's network only); the thread kept in the review's `threads` | missing | ported |
| AI Fill… (every row to check, the AI Score) | REVIEW | `review.ai_fill` AI Fill… (toolbar): the sheet's rows to check one picture at a time, each answer through the gate, marked AI's; Score on the rows corrected (the engine's reading asked), the AI Score window, Keep This Score (ai.json's `eval` through the hub); Stop / Esc keeps what was done; held to the classic's #aiFillRows / #aiScoreRows on made-up answers | missing | ported |
| To AlmostCAD TAKEOFF | SEND | `send.almostcad` Send to AlmostCAD (the sheet shown; the host opens it in TAKEOFF; a DXF drawing's plotted PDF goes along as "<drawing> (from DXF).pdf", named by the takeoff's sheet); Export for AlmostCAD saves the file | ported | ported |
| To AlmostCAM | SEND | `send.almostcam` Send to AlmostCAM (This sheet / All sheets) | ported | ported |
| Export CSV… (`ui/exporttemplates.js` chooseExport: a layout to pick) | SEND | `export.csv` Export CSV: with layouts of your own, the Layout (Standard or yours) and its fill-ins asked first | ported | ported |
| Export Layouts… (your own CSV layouts) | SEND | `export.layouts` Export Layouts…: the layouts' window (new, edit, delete; the sections and columns ticked, renamed, moved; the preview), kept as the suite's export templates (the folder on a PC; the hub's library through `almosttakeoff:layout` / `layouts`); `exports::layout` held to the classic's exportlayout.js (`tools/layout-walk.mjs`, `crates/exports/tests/layout.rs`) | ported | ported |
| Export Changes CSV… (after a compare) | SEND | `export.changes` Export Changes CSV (toolbar after a compare) | ported | ported |
| Use the Classic AlmostTakeoff (the hub's) | - | the hub's Ctrl+K row | ported | ported |
| Help's Show me on the ribbon's buttons | - | the toolbar's and each row's buttons (`ui.find`, `ui.reveal`; the classic ids mapped in host.js) | ported | ported |

## Keys (`ui/app.js` `#bindKeys`)

| Classic key | New | Before | Now |
|---|---|---|---|
| N, Shift+N | Next to Check, the one before | ported | ported |
| A (held: one row) | Accept the picked row (a held key accepts one) | ported | ported |
| F2 | Fix the picked row | ported | ported |
| F6 | Fit the sheet | ported | ported |
| Arrow Down / Up, Home, End | the row below / above, the first, the last in the list shown | ported | ported |
| Enter | show the picked row on its sheet | ported | ported |
| Escape | let go of the picked row | ported | ported |
| Ctrl+O, Ctrl+W, Ctrl+PageUp / PageDown | Ctrl+O the hub's Open box (as for the classic page); Ctrl+W Close Set, Ctrl+PageUp / PageDown Previous / Next Set: the program's own | partly | ported |

## The review screen

### Left: the set (`ui/panels.js` SetPanel)

| Classic | New | Before | Now |
|---|---|---|---|
| Drawing set: its name, DXF / DWG and how it was converted, the sheet count | the set's own line above the sheet list (`sets_view::set_line`: the name, DXF, DWG and the converter the hub says it used, the sheets; the file's place as its tip) | partly | ported |
| The sheet list: a dot by its state, number, title (or "(skipped)"), to-check count, a tip with characters read, OCR, turned, why no plan was read | number, title (or "<kind> (skipped)"), kind, Check (a dot by its state - the classic's sheetState - and the rows to check), Notes (OCR, scan, turned); the title's tip: characters read, why no plan was read, the plans marked | ported | ported |
| A sheet's right-click: Read a Duct Plan… | the same (and a plan marked on it changed or taken away) | ported | ported |
| Found on the schedules: each schedule's list, its count and "n to check" | Found on the schedules | ported | ported |
| Found on the plans: Air devices, Duct runs, Dampers & access, VAV boxes, Rooms, Legend symbols ("no plan view read" when none) | Found on the plans, the same lists and words | ported | ported |
| Changes (after a compare) | Changes, its rows to check | ported | ported |
| Done by AI: each list's rows AI control did, a click shows only those | Done by AI: each list with its AI count, a click shows it with Only what AI did; the new one also counts the values Ask AI and AI Fill put in that wait for Accept (`Item::from_ai`), as asked | ported | ported |
| Characters: Not read, From the library | Characters: Not read, From the library | ported | ported |
| To check (the classic's flagged rows are reached by Next to Check) | To check: every row the reading flagged, first in the lists | ported | ported |
| Layers (a plan sheet): Show as layers, Color by layer, the class tree with a box and a count each, fold, Show All (`ui/layerdraw.js`, `engine/layers.js` layerTree) | Layers: the same (`review::layered` sorts the sheet as layersFor does, the marks laid over as #applyLayerMarks; held to the classic by `tools/layer-walk.mjs`, `crates/review/tests/layered.rs`); the sheet drawn from its own lines and words (`ui::layers_view`), the state kept in the review's `layers` | ported | ported |
| Notes on this set | Notes on this set | ported | ported |

### Middle: the sheet (`ui/sheetview.js`, `ui/app.js` pickAt / #marks / #caption / menuAt)

| Classic | New | Before | Now |
|---|---|---|---|
| The sheet, wheel zoom, drag, F6 | the same | ported | ported |
| The picked row outlined (a run by its centreline, anything else its box) | the picked row outlined: a run by its centreline, anything else by its box; Show rings it for three seconds | ported | ported |
| A click picks the row there: the list shown first, then the smallest (`pickAt`) | the same, held to the classic's `pickAt` (`crates/review/tests/walk.rs`); a click on nothing lets go | ported | ported |
| The caption: the sheet's number and the row outlined | the same words (the classic's #caption), at the sheet's foot | ported | ported |
| A schedule list's table outlined on its sheet | the same | ported | ported |
| The plans marked by hand (boxes with their name and scale) | the same (dashed) | ported | ported |
| A click with layers on names the line or word under it | the same (hitLayers held to the classic), outlined, its layer marked in the list | ported | ported |
| Right-click: Read a Duct Plan Here…, Mark As… (a line or word marked as another layer: the review's `layers.marks`), Show All Layers | the same, with Hide <layer>, Change "<plan>"… and Stop Reading "<plan>" | ported | ported |
| The duct runs read, in their systems' colours with their sizes | (new: the classic shows only the picked row) | - | - |

### Right: the list and the row (`ui/panels.js` ListPanel)

| Classic | New | Before | Now |
|---|---|---|---|
| The list shown: its title and count | the list's name, count and how many to check | ported | ported |
| Rows as a table of the list's columns, sortable, a state mark each | the same (a State column, AI's part said; the classic's sortValue; the sheet shown's rows first); the picked row's card under it. To check (the new one's own list) keeps a card per row | ported | ported |
| Only what AI did (a filter) | the same | ported | ported |
| A row's right-click: Accept, Edit…, Ask AI…, Zoom To, Use the Reading | a right-click on the row's name on its card: Accept, Fix…, Ask AI…, Show, Use the Reading; and each row's buttons (Leave out, Forget on a library row) | partly | ported |
| The picked row's card: Status, From, To, Length, System, Made of, Neck, Known by, Times on the set, Font, why; Accept / Edit… / Ask AI… | the row's card, highlighted when picked: its values and length / from / to / cfm / room, why; its buttons, Ask AI… among them | partly | ported |
| The schedules on the sheet (the schedule lists) | Schedules on this sheet, as tables | ported | ported |

### Around it

| Classic | New | Before | Now |
|---|---|---|---|
| A tab per open set (`ui/sets.js`) | DocumentTabs: sets and building models | ported | ported |
| The start screen with the recent sets | Home | ported | ported |
| The status bar | the status bar (counts, what the last action said) | ported | ported |
| A PDF dropped on the tab opens | a set (PDF, DXF, DWG) or a model dropped on the window opens: in the hub the host page takes the drop and opens the file through the hub, its answers kept beside it; the native window opens it by its path | partly | ported |
| Reading with progress, Stop (Esc) | progress in the status bar with Stop, Esc (`set.stop`, Ctrl+K's Stop Reading; AI control's stop): the set is not opened, a Read Again leaves the set as it was | partly | ported |
| The review kept per set, at once; the recovery copies (`ui/recovery.js`) | kept beside the set at once (nothing to recover) | ported | ported |
| OCR of scans and SHX text (`ui/ocr.js`, the hub's Tesseract) | the hub's Tesseract through `almosttakeoff:ocr` | ported | ported |
| The glyph library learned by hand (Edit a character, Forget It) | Fix a character (taught to the hub's library, shared with the classic), Read Again, Forget | ported | ported |
| The glyph library learned from the fonts installed on the PC (`#learnFromFonts`, `engine/fontlearn.js`) | the hub learns them when a set opens (`almosttakeoff:fonts`) and the set is read again; the standalone native window does not | ported (in the hub) | ported (in the hub) |
| Building models (IFC, .rvt) in the Building Model window | a model's tab: levels, the level drawn, To AlmostCAD / To AlmostCAM / CSV | ported | ported |
| AI control (the `almosttakeoff` tool, `ui/automation.js`) | `tool.call`: the same 21 actions | ported | ported |
| Help's F1 context (what the pointer is over, the commands run lately) | `help_context`: the button under the pointer as its command (the classic's id for Help: a row's, the toolbar's, the arrows after the tabs), else the panel's area (READ: the sheet list and the notes; REVIEW: the lists, the sheet, the rows), the commands run lately, newest first | missing | ported |

## Counts

Rows above: 64 (commands 19, keys 8, left 11, middle 8, right 6, around 12; the new-only runs row is not counted).

- Before (round 11's start): 53 ported, 8 partly, 3 missing.
- Now: 63 ported, 1 partly, 0 missing.

Round 11 also made the layered drawing draw closer to the sheet (the Layers row was ported already): a dashed line with
its own dashes and gaps as drawn (`Path::pat`, kept by the PDF reader; `crates/pdfread/tests/dash.rs`), where the
classic draws every dashed line four widths on, three off; each word along its baseline as wide as it is on the sheet,
in the window's plain or fixed-width face by its font's name; any filled outline (a notch, a crossing, a hole) filled
exactly row by row by the nonzero rule, a convex one as before (`layers_view::fill_mesh`, tested on an L, a ring and a
star).

## What is left, in the order a real job meets it

1. **Get the ODA File Converter…**: the hub's, left to it (the hub converts a DWG before it hands it over).
2. Layers: words are drawn in the window's faces, not in the sheet's own embedded fonts (the classic draws them in a
   plain sans too).
3. Done by AI counts Ask AI's and AI Fill's answers waiting for Accept as well as AI control's (asked for this round);
   the classic's counts AI control's alone.
