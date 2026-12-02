//! Reading one plan view (plan.js): rooms, air devices, tags and VAV labels.

use almosttakeoff_model::JsHypot;
use crate::symbols::{find_air_devices, find_round_devices, find_wall_grilles, RoundSize};
use crate::tags::{drop_open_end_by_size, find_cfm_labels, find_tags, find_type_tags, link_tags};
use crate::{Device, Room, Tag, TextRef, TypeInfo, Vav};
use almosttakeoff_geom::{drawn_segs, is_dark, SegIndex};
use almosttakeoff_model::{AirType, Line, Page, Path, Pt, Rect, Seg, View, Word};
use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

static ROOM_NO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]{0,2}\d{2,4}(\.\d{1,2})?[A-Z]?$|^[A-Z]{0,2}\d{1,2}\.\d{2,3}$").unwrap());
static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z][A-Za-z0-9 /&().,'#-]+$").unwrap());
static EQUIP_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]{1,6}-[A-Z0-9]*\d[A-Z0-9-]*(\s*\([A-Z]\))?$").unwrap());
static NOT_A_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(EXIST(ING)?|NEW|TYP\.?|\([A-Z]\))$").unwrap());
static ROOM_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]{1,2}\d{1,3}[A-Z]?$").unwrap());
static CFM_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bCFM\b").unwrap());
static WORD_CAP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z][a-z]{2,}$|^[\d&/-]+$").unwrap());
static VAV_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(VAV|FPB|TU|CAV)-?[\w-]+$").unwrap());
static WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

/// The lay-in modules looked for when the schedule gives no face size (standards.json plan.layInFacesIn).
pub const LAY_IN_FACES_IN: [[f64; 2]; 3] = [[24.0, 24.0], [24.0, 12.0], [12.0, 12.0]];
/// Furthest an air device can be from a CFM label that names no type, ft (standards.json plan.cfmLabelReachFt).
pub const CFM_LABEL_REACH_FT: f64 = 4.0;

fn collapse(s: &str) -> String {
    WS.replace_all(s, " ").trim().to_string()
}

fn room_name(t: &str) -> bool {
    let s = collapse(t);
    if EQUIP_TAG.is_match(&s) || NOT_A_NAME.is_match(&s) || s.split(' ').count() > 5 {
        return false;
    }
    !s.chars().any(|c| c.is_ascii_lowercase()) || s.split(' ').all(|w| WORD_CAP.is_match(w))
}

/// The thin line leaving a box (a room tag's frame, a label), followed end to end: its far end, or None.
pub fn leader_from_box(bx: Rect, segs: &[Seg], index: &SegIndex, pad: f64, max_hops: usize, min_len: f64) -> Option<Pt> {
    let [x0, y0, x1, y1] = bx;
    let near = |x: f64, y: f64| x >= x0 - pad && x <= x1 + pad && y >= y0 - pad && y <= y1 + pad;
    let mut start: Option<(usize, f64, Pt)> = None;
    for i in index.query(x0 - pad, y0 - pad, x1 + pad, y1 + pad) {
        let g = &segs[i];
        let l = (g.x2 - g.x1).jhypot(g.y2 - g.y1);
        if l < min_len {
            continue;
        }
        let (a, b) = (near(g.x1, g.y1), near(g.x2, g.y2));
        if a == b {
            continue;
        }
        let end = if a { [g.x2, g.y2] } else { [g.x1, g.y1] };
        if start.is_none_or(|s| l > s.1) {
            start = Some((i, l, end));
        }
    }
    let (g0, _, end) = start?;
    let mut used = HashSet::from([g0]);
    let [mut x, mut y] = end;
    for _ in 0..max_hops {
        let mut next = None;
        for i in index.query(x - 1.0, y - 1.0, x + 1.0, y + 1.0) {
            let g = &segs[i];
            if used.contains(&i) || (g.x2 - g.x1).jhypot(g.y2 - g.y1) < 0.8 {
                continue;
            }
            if (g.x1 - x).jhypot(g.y1 - y) < 0.8 {
                next = Some((i, [g.x2, g.y2]));
                break;
            }
            if (g.x2 - x).jhypot(g.y2 - y) < 0.8 {
                next = Some((i, [g.x1, g.y1]));
                break;
            }
        }
        let Some((i, e)) = next else { break };
        used.insert(i);
        [x, y] = e;
    }
    Some([x, y])
}

/// Room tags: a room number with its name just above it; where the room is: its leader's end, else the tag.
pub fn find_rooms(words: &[Word], lines: &[Line], segs: &[Seg], index: &SegIndex, region: Option<Rect>, taken: &HashSet<usize>, not_names: &HashSet<String>) -> Vec<Room> {
    let in_r = |w: &Word| region.is_none_or(|r| w.cx >= r[0] && w.cx <= r[2] && w.cy >= r[1] && w.cy <= r[3]);
    let mut rooms = vec![];
    let mut seen = HashSet::new();
    for (ni, n) in words.iter().enumerate() {
        if !ROOM_NO.is_match(&n.t) || taken.contains(&ni) || !in_r(n) || n.ang % 360.0 != 0.0 {
            continue;
        }
        if let Some(own) = lines.iter().find(|l| l.words.contains(&ni)) {
            if CFM_WORD.is_match(&own.t) {
                continue;
            }
        }
        let name_ok = |l: &Line| NAME.is_match(&l.t) && room_name(&l.t) && (l.size - n.size).abs() < 0.35 * n.size;
        let mut above: Vec<&Line> = lines
            .iter()
            .filter(|l| l.cy > n.cy && l.cy - n.cy < 2.4 * n.size && (l.cx - n.cx).abs() < 4.0 * n.size && !l.words.contains(&ni) && name_ok(l) && !not_names.contains(l.t.trim()))
            .collect();
        above.sort_by(|a, b| a.cy.total_cmp(&b.cy));
        let Some(&a0) = above.first() else { continue };
        if lines.iter().any(|q| !std::ptr::eq(q, a0) && q.cy > a0.cy && q.cy - a0.cy < 1.8 * n.size && (q.x0 - a0.x0).abs() < 2.0 * n.size && q.t.split_whitespace().count() > 5) {
            continue;
        }
        let mut name = a0.t.clone();
        let mut number = n.t.clone();
        let second = lines.iter().find(|l| !std::ptr::eq(*l, a0) && l.cy > a0.cy && l.cy - a0.cy < 1.6 * n.size && (l.cx - a0.cx).abs() < 3.0 * n.size && name_ok(l));
        if ROOM_CODE.is_match(a0.t.trim()) {
            let Some(sec) = second else { continue };
            number = a0.t.trim().to_string();
            name = sec.t.clone();
        } else if let Some(sec) = second {
            name = format!("{} {}", sec.t, name);
        }
        let name = collapse(&name);
        if !seen.insert(format!("{number}|{name}")) {
            continue;
        }
        let tag_box = [n.x0.min(a0.x0) - 1.0, n.y0 - 1.0, n.x1.max(a0.x1) + 1.0, second.unwrap_or(a0).y1 + 1.0];
        let end = leader_from_box([n.x0, n.y0, n.x1, n.y1], segs, index, 3.0, 6, 3.0);
        let far = end.filter(|e| (e[0] - n.cx).jhypot(e[1] - n.cy) > 2.0 * n.size);
        rooms.push(Room {
            number,
            name,
            x: far.map(|f| f[0]).unwrap_or(n.cx),
            y: far.map(|f| f[1]).unwrap_or(n.cy),
            tag: [n.cx, n.cy],
            tag_box,
            leader: far.is_some(),
            word: Some(TextRef::Word(ni)),
        });
    }
    rooms
}

/// VAV box labels (the schedule's tags) on the plan: where each label is.
pub fn find_vavs(words: &[Word], vav_tags: &[String], region: Option<Rect>) -> Vec<Vav> {
    let known: HashSet<&str> = vav_tags.iter().map(String::as_str).collect();
    let mut out = vec![];
    for (wi, w) in words.iter().enumerate() {
        if region.is_some_and(|r| !(w.cx >= r[0] && w.cx <= r[2] && w.cy >= r[1] && w.cy <= r[3])) {
            continue;
        }
        if !(known.contains(w.t.as_str()) || (known.is_empty() && VAV_TAG.is_match(&w.t))) {
            continue;
        }
        out.push(Vav { tag: w.t.clone(), x: w.cx, y: w.cy, label: Some([w.x0, w.y0, w.x1, w.y1]), word: Some(TextRef::Word(wi)), ..Default::default() });
    }
    out
}

/// The heaviest pen of the lines lying in a box (pt; -1 when none).
fn heaviest(bx: Rect, segs: &[Seg], index: &SegIndex, paths: &[Path], pad: f64) -> f64 {
    let mut w = -1.0f64;
    let inb = |x: f64, y: f64| x >= bx[0] - pad && x <= bx[2] + pad && y >= bx[1] - pad && y <= bx[3] + pad;
    for i in index.query(bx[0] - pad, bx[1] - pad, bx[2] + pad, bx[3] + pad) {
        let s = &segs[i];
        if inb(s.x1, s.y1) && inb(s.x2, s.y2) {
            w = w.max(paths.get(s.p).map(|p| p.w).unwrap_or(-1.0));
        }
    }
    w
}

/// Air devices drawn in a lighter pen than the new ones (round 7, a renovation): existing, not new work - marked.
pub fn existing_devices(devices: &mut [Device], tags: &mut [Tag], segs: &[Seg], index: &SegIndex, paths: &[Path], pt_per_ft: Option<f64>, thin: f64) {
    let by_tag = |d: &Device| d.letter.is_some() && d.how.as_deref().is_some_and(|h| h != "size");
    let pens: Vec<f64> = devices.iter().filter(|d| by_tag(d)).map(|d| heaviest([d.x0, d.y0, d.x1, d.y1], segs, index, paths, 0.5)).collect();
    if pens.is_empty() || pens.iter().cloned().fold(f64::INFINITY, f64::min) < 0.6 {
        return;
    }
    for d in devices.iter_mut() {
        if by_tag(d) {
            continue;
        }
        let w = heaviest([d.x0, d.y0, d.x1, d.y1], segs, index, paths, 0.5);
        if w > 0.0 && w <= thin {
            d.existing = true;
        }
    }
    let ppf = pt_per_ft.filter(|v| *v != 0.0).unwrap_or(9.0);
    let r = ppf * 0.75;
    for t in tags.iter_mut() {
        let Some(l) = t.leader else { continue };
        if !t.letter.is_empty() || !t.devices.is_empty() {
            continue;
        }
        let w = heaviest([l[0] - r, l[1] - r, l[0] + r, l[1] + r], segs, index, paths, 0.5);
        if w > 0.0 && w <= thin {
            t.existing = true;
        }
    }
    let rr = ppf * 2.0;
    for t in tags.iter_mut() {
        if !t.letter.is_empty() || !t.devices.is_empty() || t.leader.is_some() || t.existing || t.style.as_deref() != Some("cfm") {
            continue;
        }
        let h = t.r + rr;
        let mut w = -1.0f64;
        for i in index.query(t.cx - h, t.cy - h, t.cx + h, t.cy + h) {
            w = w.max(paths.get(segs[i].p).map(|p| p.w).unwrap_or(-1.0));
        }
        if w > 0.0 && w <= thin {
            t.existing = true;
        }
    }
}

/// What a plan view reads to: rooms, devices, tags, VAV labels, and the view's linework with its index.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub region: Rect,
    pub pt_per_ft: Option<f64>,
    pub rooms: Vec<Room>,
    pub devices: Vec<Device>,
    pub tags: Vec<Tag>,
    pub vavs: Vec<Vav>,
    pub flags: Vec<String>,
    /// The view's drawn lines (within 30 pt of it).
    pub segs: Vec<Seg>,
    pub index: SegIndex,
}

/// What readPlan is handed beside the page and view.
#[derive(Clone, Debug, Default)]
pub struct PlanOpts<'a> {
    /// The air device schedule's types, in the JS engine's order.
    pub air_types: &'a [(String, AirType)],
    pub vav_tags: &'a [String],
    /// Points per foot (else the view's).
    pub pt_per_ft: Option<f64>,
}

/// Reads one plan view. view: one of its sheet's views (None: the whole sheet).
pub fn read_plan(page: &Page, view: Option<&View>, opts: &PlanOpts) -> Plan {
    let pg = &page.pg;
    let region = view.map(|v| v.region()).unwrap_or(pg.view);
    let ppf = opts.pt_per_ft.filter(|v| *v != 0.0).or(view.and_then(|v| v.pt_per_ft).filter(|v| *v != 0.0));
    let pad = 30.0;
    let segs: Vec<Seg> = drawn_segs(pg).into_iter().filter(|s| s.x1.max(s.x2) >= region[0] - pad && s.x1.min(s.x2) <= region[2] + pad && s.y1.max(s.y2) >= region[1] - pad && s.y1.min(s.y2) <= region[3] + pad).collect();
    let index = SegIndex::new(&segs);
    let mut flags = vec![];
    let mut types: Vec<(String, TypeInfo)> = vec![];
    let mut faces: Vec<[f64; 2]> = vec![];
    for (letter, t) in opts.air_types {
        let face_pt = match (t.face_in, ppf) {
            (Some(f), Some(p)) => Some([(f.w / 12.0) * p, (f.d / 12.0) * p]),
            _ => None,
        };
        let rect_neck: Vec<f64> = t.neck.as_ref().filter(|n| n.shape != "round").map(|n| vec![n.w, n.d]).unwrap_or_default();
        let wall_pt: Vec<f64> = match ppf {
            Some(p) => rect_neck.iter().copied().chain([t.face_in.map(|f| f.w), t.face_in.map(|f| f.d)].into_iter().flatten()).filter(|v| *v > 0.0).map(|v| (v / 12.0) * p).collect(),
            None => vec![],
        };
        types.push((letter.clone(), TypeInfo { service: t.service.clone(), face_pt, neck_in: t.neck_in, wall_pt, open_end: t.open_end }));
        if let Some(f) = face_pt {
            if !faces.iter().any(|[a, b]| (a - f[0]).abs() < 0.3 && (b - f[1]).abs() < 0.3) {
                faces.push(f);
            }
        }
    }
    let guessed_faces = ppf.is_some() && faces.is_empty();
    if guessed_faces {
        let p = ppf.unwrap();
        for [a, b] in LAY_IN_FACES_IN {
            faces.push([(a / 12.0) * p, (b / 12.0) * p]);
        }
    }
    if ppf.is_none() {
        flags.push("no scale for this view: air devices are not measured".to_string());
    }
    let inside = |cx: f64, cy: f64| cx >= region[0] && cx <= region[2] && cy >= region[1] && cy <= region[3];
    let dark_seg = |sg: &Seg| {
        let p = pg.paths.get(sg.p);
        is_dark(p.map(|p| if p.paint == "f" { p.fill.as_str() } else { p.color.as_str() }).unwrap_or("#000000"))
    };
    let dark: Vec<Seg> = segs.iter().filter(|s| dark_seg(s)).cloned().collect();
    let mut devices: Vec<Device> = if !faces.is_empty() { find_air_devices(&dark, &faces).into_iter().filter(|d| inside(d.cx, d.cy)).collect() } else { vec![] };
    let mut round_sizes = vec![];
    for (_, t) in &types {
        if let Some(f) = t.face_pt {
            if (f[0] - f[1]).abs() < 0.5 {
                round_sizes.push(RoundSize { dia: f[0], face: true });
            }
        }
    }
    if !round_sizes.is_empty() && !guessed_faces {
        let words = &page.words;
        let callout = |r: &Device| words.iter().any(|w| ((w.x0 + w.x1) / 2.0 - r.cx).jhypot((w.y0 + w.y1) / 2.0 - r.cy) < 0.75 * r.w / 2.0 && w.t.chars().any(|c| c.is_ascii_alphanumeric()));
        let hatched = |r: &Device| {
            let (mut up, mut down) = (vec![], vec![]);
            for g in &segs {
                let (dx, dy) = (g.x2 - g.x1, g.y2 - g.y1);
                let l = dx.jhypot(dy);
                if l < 6.0 || l > r.w || (dx.abs() - dy.abs()).abs() > 0.25 * l {
                    continue;
                }
                if ((g.x1 + g.x2) / 2.0 - r.cx).jhypot((g.y1 + g.y2) / 2.0 - r.cy) > r.w / 2.0 {
                    continue;
                }
                if dx * dy > 0.0 {
                    up.push(l)
                } else {
                    down.push(l)
                }
            }
            let rows = |ls: &[f64]| {
                if ls.len() < 8 {
                    return false;
                }
                let m = almosttakeoff_geom::upper_median(ls).unwrap();
                ls.iter().filter(|l| (*l - m).abs() <= 0.1 * m).count() >= 8
            };
            rows(&up) || rows(&down)
        };
        let found = find_round_devices(&dark, &round_sizes, None);
        let keep: Vec<Device> = found.into_iter().filter(|r| inside(r.cx, r.cy)).filter(|r| !devices.iter().any(|d| r.cx > d.x0 && r.cx < d.x1 && r.cy > d.y0 && r.cy < d.y1) && !callout(r) && !hatched(r)).collect();
        devices.extend(keep);
    }
    let mut wall_lens: Vec<f64> = vec![];
    for (_, t) in &types {
        for &v in &t.wall_pt {
            if !wall_lens.contains(&v) {
                wall_lens.push(v);
            }
        }
    }
    if !wall_lens.is_empty() {
        let found = find_wall_grilles(&dark, &wall_lens, ppf.unwrap_or(0.0), None);
        let keep: Vec<Device> = found.into_iter().filter(|r| inside(r.cx, r.cy)).filter(|r| !devices.iter().any(|d| r.cx > d.x0 && r.cx < d.x1 && r.cy > d.y0 && r.cy < d.y1)).collect();
        devices.extend(keep);
    }
    let letters: HashSet<String> = types.iter().map(|(l, _)| l.clone()).collect();
    let letters_order: Vec<String> = types.iter().map(|(l, _)| l.clone()).collect();
    let mut tags = find_tags(&page.words, &segs, &index, &letters, Some(region));
    let words_of = |tags: &[Tag]| -> HashSet<usize> { tags.iter().flat_map(|t| [t.word, t.cfm_word, t.typ_word]).flatten().filter_map(TextRef::word).collect() };
    let diamond_words = words_of(&tags);
    let more = find_type_tags(&page.words, &segs, &index, &letters, &letters_order, Some(region), &diamond_words, Some(&pg.paths), Some(&page.lines));
    tags.extend(more);
    let tag_words = words_of(&tags);
    let more = find_cfm_labels(&page.words, &page.lines, &letters, Some(region), &tag_words, CFM_LABEL_REACH_FT);
    tags.extend(more);
    link_tags(&mut tags, &mut devices, &types, ppf);
    existing_devices(&mut devices, &mut tags, &segs, &index, &pg.paths, ppf, 0.45);
    for t in &tags {
        if t.style.as_deref() == Some("cfm") && t.letter.is_empty() {
            for &d in &t.devices {
                devices[d].flags.push("no type on the plan: its cfm label only".into());
            }
        }
    }
    // keep the devices (and the tags' links to them by index)
    let keep: Vec<bool> = devices.iter().map(|d| if guessed_faces { d.tag.is_some() } else { d.wall.is_none() || d.tag.is_some() }).collect();
    let (devices, remap) = filter_devices(devices, &keep);
    let kept_flags: Vec<bool> = {
        let after = drop_open_end_by_size(devices.clone(), &types);
        // (which survived: drop_open_end_by_size keeps order, so walk both)
        let mut k = vec![false; devices.len()];
        let mut j = 0;
        for (i, d) in devices.iter().enumerate() {
            if j < after.len() && after[j] == *d {
                k[i] = true;
                j += 1;
            }
        }
        k
    };
    let (mut devices, remap2) = filter_devices(devices, &kept_flags);
    for t in tags.iter_mut() {
        t.devices = t.devices.iter().filter_map(|&i| remap[i]).filter_map(|i| remap2[i]).collect();
    }
    for t in tags.iter_mut() {
        if !t.unknown_type {
            continue;
        }
        let f = format!("type {} is not on the air device schedule", t.letter);
        t.flags.push(f.clone());
        for &d in &t.devices {
            devices[d].flags.push(f.clone());
        }
    }
    let taken: HashSet<usize> = words_of(&tags);
    let not_names: HashSet<String> = letters.clone();
    let rooms = find_rooms(&page.words, &page.lines, &segs, &index, Some(region), &taken, &not_names);
    let vavs = find_vavs(&page.words, opts.vav_tags, Some(region));
    for d in devices.iter_mut() {
        let mut best: Option<&Room> = None;
        let mut bd = f64::INFINITY;
        for r in &rooms {
            let dd = (r.x - d.cx).jhypot(r.y - d.cy);
            if dd < bd {
                bd = dd;
                best = Some(r);
            }
        }
        d.room = match (best, ppf) {
            (Some(b), Some(p)) if bd < 25.0 * p => Some(b.number.clone()),
            _ => None,
        };
    }
    Plan { region, pt_per_ft: ppf, rooms, devices, tags, vavs, flags, segs, index }
}

/// Devices kept by a mask, with the old index -> new index map (None: dropped). The kept devices' `tag` index is the
/// tag's, which is unchanged.
fn filter_devices(devices: Vec<Device>, keep: &[bool]) -> (Vec<Device>, Vec<Option<usize>>) {
    let mut remap = vec![None; devices.len()];
    let mut out = vec![];
    for (i, d) in devices.into_iter().enumerate() {
        if keep[i] {
            remap[i] = Some(out.len());
            out.push(d);
        }
    }
    (out, remap)
}
