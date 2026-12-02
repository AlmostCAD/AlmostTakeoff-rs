# AlmostTakeoff's control channel

The web build (`index.html?control`) puts `window.almosttakeoff` on the page:

- `request(method, params) -> Promise<result>`: one method below. The promise resolves with the method's result,
  or rejects with an `Error` that says why not (in words a person can read).
- `execute(command, params)`: runs one of the window's commands (`request("execute", {command, params})`).
- `commands()`: the commands and whether each can run now.
- `docInspect()`: the same as `request("state")`.

Params and results travel as JSON, with two exceptions made for files:

- `bytes` in the params of `request` may be an `ArrayBuffer` or a typed array (`Uint8Array`): the bytes go to the
  window as they are, not through JSON. This is how the hub hands over a set (`open`).
- A result that carries a file as `base64` (`export`, and `execute` of an export command) also carries it as `data`,
  a `Uint8Array`, ready for the hub's Save box.

Every call is answered in the window's next frame. A set is read a few sheets a frame, so `open` answers at once and
`state` tells when the set is open (`reading` is null and the set is under `sets`). The native window answers the
same methods through the same dispatch (`almosttakeoff_ui::control::handle`).

## Methods

| method | params | result |
| --- | --- | --- |
| `state` | none | `{ sets: [{ id, name, path, active, dirty, sheets, schedules, to_check, sheet: { page, number, title, kind }, list, picked }], models: [{ id, name, path, from, active, levels: [{ name, lines, devices, vavs, units }], level, notes }], documents: [{ doc, name, path, dirty, active }], shown, dirty, reading: { name, done, total, ocr_waiting } \| null, error }`. A set is `dirty` when its review changed since the host last took it with `save_review` (on the web the window keeps no files, so a changed review stays dirty until then). `models` are the building models open (`from`: "ifc" or "rvt"; `level`: the level drawn). `documents` lists the same sets and models the way the hub's other programs list theirs (`doc` is the set's or model's id; a model is never dirty). `shown` is the id of the set or model shown. A set's `list` is the list shown on the right (a list's id; null: To check) and `picked` the row being looked at (null: none). |
| `open` | `{ name, bytes, review? }`: `bytes` an `ArrayBuffer` or `Uint8Array` (or, in JSON, `base64`, or an array of numbers) | `{ reading: true, name }`. The file is a PDF set or a DXF drawing (a DWG is refused: save it as a DXF; an empty file is refused). `review`: the text (or JSON) of the `<name>.review.json` the host keeps beside the set; its answers are read back. `path`: the file the set came from (state lists it): a set of the same path already open is replaced; two sets of one name from two folders stay two sets. With no path, a set of the same name opened with no path is replaced. A set's sheets that need OCR (a scan, text drawn as lines) are not read by OCR on the web (there is no OCR program in a browser): the set's flags say they need OCR. |
| `open` (a building model) | `{ name: "<model>.ifc" \| "<model>.rvt", ifc?, params?, note?, path?, bytes? }` | `{ opened: true, model: id, name, from, levels: [{ name, lines }] }`, at once: the model is read into its levels' takeoffs and shown in a tab of its own. An `.ifc` comes as its bytes (or its text as `ifc`). A `.rvt` comes as the IFC text the hub's Revit reader wrote for it (`ifc`), with the parameters Revit saved (`params`, the reader's `savedParameters.elements`) and the reader's `note`; a `.rvt` without `ifc` is refused. Refused in words when the file is not IFC (`<name> is not an IFC file`, said as `<name>: it is not an IFC file`) or has no duct (`<name>: no duct in this model`). A model of the same path already open is read again in its tab. |
| `close` | `{ set? }` or `{ model? }` | `{ closed: id }`. `set` is a set's id or name (or a model's); `model` a model's id or name; none: the one shown. |
| `model_takeoff` | `{ model?, level? }` | `{ model, name, level, path, takeoff, csv_name, csv, lines, devices }`: one level of a building model (the one shown, the level drawn when none is named; `level` its number from 0 or its name) as AlmostCAD TAKEOFF reads it (`takeoff`, feet; `name` "<model> <level>"), and its CSV (UTF-8 with a BOM, CRLF). For the host to send it on (`almosttakeoff:send { model }`). |
| `almostcam_parts` | `{ sheet, group? }` | `{ name, proj?, all, parts: [{ sheet, prefix, takeoff }], nothing }`: what the host makes the AlmostCAM job of (each part's `takeoff` as AlmostCAD TAKEOFF reads it, made into the job by the hub's own engine). `sheet`: a sheet's number, or "all" (every sheet with duct runs; `proj` the set's name, each piece's name prefixed by its sheet). `nothing`: the words to refuse with when no part has a duct run. |
| `save_review` | `{ set? }` | `{ set, name, file: "<name>.review.json", review: <JSON>, text }`: what to write beside the set. The set is clean after it (`dirty: false`). |
| `set_review` | `{ set?, review }` | `{ set, items, to_check }`. For a set opened by the host message `almosttakeoff:open` (which carries no review): its kept review, handed in after. |
| `export` | `{ kind: "almostcad" \| "csv" \| "json", set?, sheet? }` | `{ name, mime, base64, data, bytes }`: the file for the host's Save box (`data` its bytes as a `Uint8Array`, `bytes` its length). `almostcad`: the takeoff of one sheet (`sheet`: its number; the one shown by default) as AlmostCAD TAKEOFF opens it (`<set> <sheet>.takeoff.json`). `csv`: the takeoff list (UTF-8 with a BOM, CRLF). `json`: the takeoff as tables. All from the reading with the review applied. |
| `tool.call` | `{ name, args }` | The answer of one action of the `almosttakeoff` tool (the review crate's `Automation`, the same 21 actions as the command-line tool: state, open, read, stop, close, switch, sheets, lists, plans, rows, row, to_check, flags, snapshot, accept, reject, fix, reset, send, export, save). `name` is the action (or `args.action` names it). It works on the sets open in the window; an accept or fix shows in the window at once and makes the set dirty. The window gives the tool no folders: the actions that read or write files (open by path, read, save, send, export to a path) are refused, so the host opens, saves and exports through the methods above. |
| `ocr_host` | `{ reads, missing? }` | `{ reads }`. The host says whether it reads OCR's pictures (it runs Tesseract): call it before opening a set. `reads: true`: a set's sheets that need OCR are read by asking the host (`almosttakeoff:ocr`, then `ocr_answers`). `reads: false` (the default): they are said to need OCR; `missing` is how the set's note ends then (default: the web version cannot run it). |
| `ocr_answers` | `{ answers: [{ key, tsv }], error? }` | `{ waiting }`. Tesseract's TSV for each picture the reading asked for (by its key). The reading asks in rounds (a page's title block, its way up, its tiles...) until it needs nothing more; `state.reading.ocr_waiting` is the pictures still waiting. `error`: the host could not read them: the reading goes on without, the set's note saying why. |
| `ui.inspect` | none | `{ window: [width, height] }`: the window's size in its own points (to scale `ui.find`'s places to the page). |
| `ui.find` | `{ name, row? }` | `{ widgets: [{ name, rect: [left, top, width, height], enabled }] }`: the window's buttons of that name (or starting with it; no case), in reading order, where they were last drawn (the toolbar's, Home, each row's Accept, Fix, Leave out, Show, Use the Reading and Forget in the list shown, and a building model's To AlmostCAD, To AlmostCAM and CSV; `row`: only that item's, or that level's). A name ending in … finds the button without it ("Fix…" finds Fix). For Help's Show me. |
| `ui.reveal` | `{ row }` | `{ row }`: the row picked (its own list shown when the list shown does not hold it) and its list scrolled to it, so `ui.find` finds its buttons a frame or two later. |
| `glyphs` | `{ library }` | `{ characters }`: the glyph library the host keeps (`library`: its JSON, fingerprint -> character, or that as text): the sets read from then on are read through it. Call it before opening a set. A character the person teaches or forgets in the window goes back as `almosttakeoff:glyphs`. |
| `commands` | none | `{ commands: [{ id, label, enabled, keys?, row? }] }`: `keys` the command's key, `row` the row a row command acts on (the row being looked at). |
| `execute` | `{ command, params }` | `{ ran: command }`, or for an export the `export` result. |

## Commands (`execute`)

`set.reread` `{ set? }` (Read Again: the set shown, or the one named, read anew through the glyph library as it is now, its review kept),
`review.next` `{ back? }` (Next to Check, N: the next row to check after the one looked at, picked and shown; `{ ran, row
}`), the row commands on the row looked at (or `{ row }`) - `review.accept` (A), `review.edit` (Fix…, F2: its value
opened to type), `review.leave_out`, `review.show`, `review.reset` (Use the Reading) - answering `{ ran, row }`,
`view.home`, `view.fit`, `view.sheet` `{ sheet: "M-101" }`, `review.undo`, `review.redo`, `set.close` (the set
or the building model shown), `set.open` (Open: the host's `almosttakeoff:pick`), `export.almostcad` `{ sheet? }`,
`export.csv`, `export.json`, `send.almostcam` `{ sheet?: "all" }` (Send to AlmostCAM: the host's
`almosttakeoff:send`), `send.almostcad` `{ sheet? }` (Send to AlmostCAD: the sheet shown, or the one named, to AlmostCAD
TAKEOFF: the host's `almosttakeoff:send { to: "almostcad", sheet }`), and for the building model shown `model.almostcad` and `model.almostcam` `{ level? }` (the
host's `almosttakeoff:send { model, level }`) and `model.csv` `{ level? }` (in the hub: `{ name, text }` for its Save
box).

## Host messages (`?host=parent`, or `data-host="page"` on the canvas)

The Craft host bridge (`craft-web-host`) with the `almosttakeoff:` prefix:

- to the host: `almosttakeoff:ready` once the window listens, `almosttakeoff:dirty { dirty }` when any open set's
  review changes from kept to not kept, or back; `almosttakeoff:save { name, bytes, saveAs: true }` when the person
  exports from the window's toolbar (`bytes` a transferred `ArrayBuffer`: the host's Save box writes it);
  `almosttakeoff:pick` when the person presses Open (the host asks for a set with its own dialog and opens it with
  `open`); `almosttakeoff:ocr { asks: [{ key, psm, pgm }] }` when the reading needs pictures read (`pgm` a transferred
  `ArrayBuffer` holding a PGM picture, `psm` Tesseract's page segmentation: "11" sparse text, "7" one line; answer with
  `ocr_answers`); `almosttakeoff:send { to: "almostcam", sheet }` when the person presses Send to AlmostCAM (`sheet`
  the number of the sheet shown, or "all": the host asks `almostcam_parts` and sends the job); `almosttakeoff:send {
  to: "almostcad" | "almostcam", model, level }` when the person presses a building model level's To AlmostCAD or To
  AlmostCAM (`model` its id, `level` its number as text: the host asks `model_takeoff` and sends it on);
  `almosttakeoff:glyphs { key, char? }` when the person teaches the glyph library a character (`char`) or has it forget
  one (no `char`): the host keeps the library (and hands it in with `glyphs` the next time); `almosttakeoff:fonts { set,
  glyphs }` once, when a set just opened has glyphs no font names (`glyphs` JSON text: `[{ key, font }]`): the host
  may learn them from the same fonts installed on the PC, hand the library in with `glyphs` and run `set.reread {
  set }`; `almosttakeoff:send { to: "almostcad", sheet }` when the person presses Send to AlmostCAD (the host asks
  `export { kind: "almostcad", sheet }` and opens it in AlmostCAD TAKEOFF);
- from the host: `almosttakeoff:open { name, bytes }` (an `ArrayBuffer`, transferable): opens the set, as `open`
  does without a review (hand it in with `set_review` once `state` shows the set).

## Opening a set and keeping its answers (the hub's order)

1. Load `index.html?host=parent&control` in a same-origin iframe; wait for `almosttakeoff:ready` (from then on
   `window.almosttakeoff` is on the iframe's window).
2. Read the set's file and, when there is one, `<file>.review.json` beside it (its text).
3. `request("open", { name, bytes, review })`: `bytes` the file's `ArrayBuffer` or `Uint8Array`, `review` that text
   (left out when there is none).
4. Poll `request("state")` (every 200 ms or so) until `reading` is null; the set is then under `sets` and shown
   (`shown` is its `id`), or `error` says why it could not be read.
5. Whenever `almosttakeoff:dirty { dirty: true }` arrives (or `state` shows a set `dirty`), and before the set or the
   hub closes: `request("save_review", { set: id })`, then write its `text` to `<file>.review.json` beside the set.
6. Exports: `request("export", { kind, sheet? })`, then the hub's Save box with `name`, writing `data`.
7. AI control: `request("tool.call", { name: "<action>", args })`, then `save_review` as in step 5 when the set is
   dirty after it.
