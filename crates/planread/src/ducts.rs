//! index.js readDucts: the duct runs of one plan view.

use almosttakeoff_model::JsHypot;
use crate::{Equipment, Louver};
use almosttakeoff_ducts::ducts::{any_leader_end, duct_segs, label_leaders, label_stretches, leader_of_label, leave_out_units, on_leaders, pair_walls, pen_label_support, scale_from_labels, size_label, size_labels_of, stretches_of, symbol_pen_segs, walls_of, PairOpts, SizedAt, TraceOpts, UnitShape, UnitTag};
use almosttakeoff_ducts::endsymbols::{end_symbol, existing_across, existing_at, round_risers, EndAt, EndSymbol};
use almosttakeoff_ducts::graph::{carry_sizes, chain_runs, drop_over_casings, link_stretches, mark_vavs, Link, LinkOpts, Run};
use almosttakeoff_ducts::notduct::{cabinets_of, lines_side_by_side, liner_inside, louver_outline, name_cabinets, not_duct, pipe_labels, tag_bars, texts, units_beside, NotDuct, PipeLabel, INSTRUMENT_TAG};
use almosttakeoff_ducts::vavbox::{cut_casings, place_vav_boxes};
use almosttakeoff_ducts::{Label, Linework, Stretch};
use almosttakeoff_geom::{is_dark, seg_set, SegIndex, SegKey};
use almosttakeoff_model::{Line, Page, Path, Pt, Rect, Seg};
use almosttakeoff_plan::Plan;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// A unit's tag on a plan (its outline is drawn in the duct's pen).
pub static UNIT_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:CUH|UH|EUH|EF|RF|SF|TF|RTU|AHU|ERV|HRV|FCU|MAU|DOAS|ACCU|ACU|CU|HP|DH|UV|PTAC|ERU)-[A-Z0-9]+(?:[-.][A-Z0-9]+){0,3}$").unwrap());
static LOUVER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bLOUVERS?\b|\bLVR\b").unwrap());
static RELIEF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bRELIEF\b|\bEXHAUST\b|\bEXH\b").unwrap());
static RELIEF_ONLY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bRELIEF\b").unwrap());

/// What readDucts is handed beside the page and the plan.
pub struct DuctOpts<'a> {
    pub pt_per_ft: f64,
    pub vav_inlets: &'a HashMap<String, Option<f64>>,
    pub vav_hot: &'a HashMap<String, f64>,
    pub equip_tags: &'a [String],
    pub checked_scale: bool,
    /// Keynotes about pipes: (their text, their arrows' tips, where the tag is).
    pub pipe_keyed: &'a [(String, Vec<Pt>, Pt)],
}

/// What readDucts reads.
#[derive(Clone, Debug, Default)]
pub struct Ducts {
    /// Its size labels say its ducts are drawn at this many times its scale (read again at theirs).
    pub scale_off: Option<f64>,
    pub stretches: Vec<Stretch>,
    pub links: Vec<Link>,
    pub runs: Vec<Run>,
    pub labels: Vec<Label>,
    pub duct_width: Option<f64>,
    pub equipment: Vec<Equipment>,
    pub unit_boxes: Vec<String>,
    pub unit_shapes: Vec<UnitShape>,
    pub not_duct: Vec<NotDuct>,
    pub louvers: Vec<Louver>,
    pub picture: bool,
    pub free_tags: Vec<(String, f64, f64, Option<Pt>)>,
}

fn in_region(r: Rect, x: f64, y: f64) -> bool {
    x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3]
}

/// A stroked solid dark pen.
fn solid_dark(p: Option<&Path>) -> bool {
    let Some(p) = p else { return false };
    (p.paint == "s" || p.paint == "b") && !p.dash && is_dark(&p.color)
}

/// The sides of a view where its drawing is cropped: a side where a dozen lines of every kind stop together.
pub fn crop_edges(segs: &[Seg], region: Rect, duct: &[Seg]) -> [Option<f64>; 4] {
    let in_r = |x: f64, y: f64| in_region(region, x, y);
    let is_duct: HashSet<SegKey> = seg_set(duct);
    let mut pts: Vec<(f64, f64, f64, f64, bool)> = vec![];
    for s in segs {
        let l = (s.x2 - s.x1).jhypot(s.y2 - s.y1);
        if l < 0.3 {
            continue;
        }
        let d = is_duct.contains(&SegKey::of(s));
        for (x, y) in [(s.x1, s.y1), (s.x2, s.y2)] {
            if in_r(x, y) {
                pts.push((x, y, (s.x2 - s.x1).abs() / l, (s.y2 - s.y1).abs() / l, d));
            }
        }
    }
    let mut dp: Vec<Pt> = vec![];
    for s in duct {
        for (x, y) in [(s.x1, s.y1), (s.x2, s.y2)] {
            if in_r(x, y) {
                dp.push([x, y]);
            }
        }
    }
    if dp.len() < 20 {
        return [None; 4];
    }
    let robust = |ax: usize| {
        let mut v: Vec<f64> = dp.iter().map(|q| q[ax]).collect();
        v.sort_by(f64::total_cmp);
        (v[3], v[v.len() - 4])
    };
    let mut out = [None; 4];
    for (k, slot) in out.iter_mut().enumerate() {
        let ax = k % 2;
        let sgn = if k < 2 { 1.0 } else { -1.0 };
        let (lo, hi) = robust(ax);
        let rf = if k < 2 { lo } else { hi };
        let (alo, ahi) = robust(1 - ax);
        let ext = ahi - alo;
        let mut vals: Vec<f64> = vec![];
        for q in &dp {
            let v = (q[ax] * 2.0 + 0.5).floor() / 2.0;
            if (v - rf).abs() <= 6.0 && !vals.contains(&v) {
                vals.push(v);
            }
        }
        vals.sort_by(|a, b| (sgn * (a - b)).total_cmp(&0.0));
        for v in vals {
            if (v - region[k]).abs() < 1.0 {
                continue;
            }
            let on: Vec<&(f64, f64, f64, f64, bool)> = pts.iter().filter(|q| ((if ax == 0 { q.0 } else { q.1 }) - v).abs() < 0.4 && (if ax == 0 { q.2 } else { q.3 }) > 0.5).collect();
            let past = dp.iter().filter(|q| sgn * (v - q[ax]) > 0.5).count();
            let alongs: Vec<f64> = on.iter().map(|q| if ax == 0 { q.1 } else { q.0 }).collect();
            let wall = segs.iter().any(|g| {
                let (a1, a2) = if ax == 1 { (g.y1, g.y2) } else { (g.x1, g.x2) };
                (a1 - v).abs() < 0.6 && (a2 - v).abs() < 0.6 && (if ax == 1 { g.x2 - g.x1 } else { g.y2 - g.y1 }).abs() > 0.15 * ext
            });
            let spread = alongs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - alongs.iter().cloned().fold(f64::INFINITY, f64::min);
            if !wall && on.len() >= 12 && on.iter().filter(|q| !q.4).count() >= 6 && spread >= 0.3 * ext && past as f64 <= 0.02 * dp.len() as f64 {
                *slot = Some(v);
                break;
            }
        }
    }
    out
}

/// A short unlabelled stretch inside a wider one's corridor (index.js insideWider).
fn inside_wider(xi: usize, stretches: &[Stretch], pt_per_ft: f64) -> bool {
    let x = &stretches[xi];
    if x.size.is_some() || x.vav.is_some() || x.u1 - x.u0 > (2.5 * x.d_pt).max(2.0 * pt_per_ft) {
        return false;
    }
    let mid = x.mid();
    for (ai, a) in stretches.iter().enumerate() {
        if ai == xi {
            continue;
        }
        let c = a.dir[0] * x.dir[0] + a.dir[1] * x.dir[1];
        let r = a.nrm[0] * mid[0] + a.nrm[1] * mid[1];
        if c.abs() >= 0.995 {
            if a.d_pt < x.d_pt + 3.0 || (r - a.rho).abs() + x.d_pt / 2.0 > a.d_pt / 2.0 + 0.5 {
                continue;
            }
        } else if c.abs() < 0.05 {
            let (ra, rb) = (a.nrm[0] * x.a[0] + a.nrm[1] * x.a[1], a.nrm[0] * x.b[0] + a.nrm[1] * x.b[1]);
            if (ra - a.rho).abs().max((rb - a.rho).abs()) > a.d_pt / 2.0 + 3.0 {
                continue;
            }
            let um = a.dir[0] * mid[0] + a.dir[1] * mid[1];
            if um >= a.u0 - 1.5 * a.d_pt && um <= a.u1 + 1.5 * a.d_pt {
                return true;
            }
            continue;
        } else {
            continue;
        }
        let u = a.dir[0] * mid[0] + a.dir[1] * mid[1];
        if u >= a.u0 && u <= a.u1 {
            return true;
        }
        let gap_end = if u > a.u1 { a.u1 } else { a.u0 };
        if (u - gap_end).abs() > 3.0 * a.d_pt {
            continue;
        }
        for (bi, b) in stretches.iter().enumerate() {
            if bi == ai || bi == xi || ((b.dir[0] * a.dir[0] + b.dir[1] * a.dir[1]).abs() - 1.0).abs() > 0.005 {
                continue;
            }
            let bm = b.mid();
            if (a.nrm[0] * bm[0] + a.nrm[1] * bm[1] - a.rho).abs() > (a.d_pt - b.d_pt).abs() / 2.0 + 1.0 {
                continue;
            }
            let (e0, e1) = (a.dir[0] * b.a[0] + a.dir[1] * b.a[1], a.dir[0] * b.b[0] + a.dir[1] * b.b[1]);
            if if u > a.u1 { e0.min(e1) >= u - 1.0 } else { e0.max(e1) <= u + 1.0 } {
                return true;
            }
        }
    }
    false
}

/// The pen a view's size tags' leaders are drawn in when heavier than the fine pens (index.js midLeaderPen).
fn mid_leader_pen(page: &Page, plan: &Plan, labels: &[Label], duct_pen: f64, region: Rect, lw: &Linework) -> Option<f64> {
    if labels.is_empty() {
        return None;
    }
    let mut pens: Vec<(f64, usize, usize)> = vec![];
    for g in &plan.segs {
        let p = page.pg.paths.get(g.p);
        if !solid_dark(p) {
            continue;
        }
        let w0 = p.unwrap().w;
        if w0 <= 0.4 || w0 >= duct_pen - 0.03 {
            continue;
        }
        let w = (w0 * 100.0 + 0.5).floor() / 100.0;
        let short = (g.x2 - g.x1).jhypot(g.y2 - g.y1) < 5.0;
        match pens.iter_mut().find(|e| e.0 == w) {
            Some(e) => {
                e.1 += 1;
                e.2 += short as usize;
            }
            None => pens.push((w, 1, short as usize)),
        }
    }
    let mut best: Option<(f64, usize)> = None;
    for (w, n, short) in pens {
        if short as f64 >= 0.5 * n as f64 {
            continue;
        }
        let thin_w = |g: &Seg| { let p = page.pg.paths.get(g.p); solid_dark(p) && (p.unwrap().w - w).abs() < 0.005 };
        let ls = size_labels_of(&page.lines, &page.words, Some(region), Some(lw), &thin_w);
        let led = ls.iter().enumerate().filter(|(i, l)| l.at.is_some() && labels.get(*i).is_none_or(|x| x.at.is_none())).count();
        if led >= 3 && led as f64 >= labels.len() as f64 / 3.0 && best.is_none_or(|b| led > b.1) {
            best = Some((w, led));
        }
    }
    best.map(|b| b.0)
}

/// The lines that are a unit's tag, and the tag words of lines that carry more (index.js tagLines).
pub fn tag_lines(page: &Page, lines: &[&Line], is_tag: &dyn Fn(&str) -> bool) -> Vec<Line> {
    let mut out = vec![];
    for l in lines {
        let t = l.t.to_uppercase().trim().to_string();
        if is_tag(&t) {
            out.push((*l).clone());
            continue;
        }
        for &wi in &l.words {
            let w = &page.words[wi];
            let u = w.t.to_uppercase().trim().to_string();
            if !is_tag(&u) || !w.x0.is_finite() {
                continue;
            }
            let mut x = (*l).clone();
            x.t = w.t.clone();
            x.x0 = w.x0;
            x.y0 = w.y0;
            x.x1 = w.x1;
            x.y1 = w.y1;
            x.cx = (w.x0 + w.x1) / 2.0;
            x.cy = (w.y0 + w.y1) / 2.0;
            x.words = vec![wi];
            out.push(x);
        }
    }
    out
}

/// (0.119.0) The louvers a view's notes name, and where each note's leader ends.
fn louver_notes(view_lines: &[&Line], all_lines: &[Line], lw: &Linework, thin: &dyn Fn(&Seg) -> bool) -> Vec<Louver> {
    let mut out = vec![];
    let mut used: HashSet<*const Line> = HashSet::new();
    for l in view_lines {
        if used.contains(&(*l as *const Line)) || !LOUVER.is_match(&l.t) {
            continue;
        }
        let h = 4f64.max(if l.y1 - l.y0 != 0.0 { l.y1 - l.y0 } else if l.size != 0.0 { l.size } else { 6.0 });
        let mut block: Vec<&Line> = vec![l];
        let mut grow = true;
        while grow {
            grow = false;
            for q in all_lines {
                if block.iter().any(|b| std::ptr::eq(*b, q)) || (q.x0 - l.x0).abs() > 2.0 * h {
                    continue;
                }
                if block.iter().any(|b| (b.cy - q.cy).abs() <= 1.8 * h && (b.cy - q.cy).abs() > 0.2 * h) {
                    block.push(q);
                    grow = true;
                }
            }
            if block.len() > 6 {
                break;
            }
        }
        for b in &block {
            used.insert(*b as *const Line);
        }
        let text = block.iter().map(|b| b.t.as_str()).collect::<Vec<_>>().join(" ").to_uppercase();
        let sys = if RELIEF.is_match(&text) { "EA" } else { "OA" };
        let mut at = None;
        for b in &block {
            let pad = if b.ocr.is_none() { 5.0 } else { 5f64.max(0.7 * b.size) };
            at = leader_of_label(b.bbox(), lw, thin, &TraceOpts { ang: b.ang, pad, ..Default::default() });
            if at.is_some() {
                break;
            }
        }
        out.push(Louver { at: at.unwrap_or([l.cx, l.cy]), led: at.is_some(), sys: sys.into(), relief: RELIEF_ONLY.is_match(&text), text: text.chars().take(80).collect() });
    }
    out
}

/// Duct runs of one plan view (stretches, links, runs); VAV boxes are placed on their casings.
pub fn read_ducts(page: &Page, plan: &mut Plan, o: &DuctOpts) -> Ducts {
    let ppf = o.pt_per_ft;
    let region = plan.region;
    let pg = &page.pg;
    let mut pen = duct_segs(pg, region);
    if pen.cands.len() > 1 {
        let sized: Vec<SizedAt> = page.lines.iter().filter(|l| in_region(region, l.cx, l.cy)).filter_map(|l| size_label(&l.t).filter(|z| z.w != 0.0).map(|z| SizedAt { cx: l.cx, cy: l.cy, w: z.w, d: if z.d != 0.0 { z.d } else { z.w } })).collect();
        if sized.len() >= 2 {
            let sup: Vec<(f64, usize)> = pen.cands.iter().map(|&w| (w, pen_label_support(&pen.lines_of(w), &sized, ppf))).collect();
            let top = sup.iter().map(|x| x.1).max().unwrap_or(0);
            let first = sup[0];
            if top >= 2 && (first.1 as f64) < top as f64 / 2.0 {
                let best = sup.iter().find(|x| x.1 == top).unwrap().0;
                let (segs, width) = pen.pick(Some(best));
                pen.segs = segs;
                pen.width = width;
            }
        }
    }
    let width = pen.width;
    let view_lines: Vec<&Line> = page.lines.iter().filter(|l| in_region(region, l.cx, l.cy)).collect();
    let bars = tag_bars(&view_lines, &pen.segs);
    let segs: Vec<Seg> = if bars.is_empty() { pen.segs.clone() } else { pen.segs.iter().enumerate().filter(|(i, _)| !bars.contains(i)).map(|(_, s)| s.clone()).collect() };
    let index = SegIndex::new(&segs);
    let duct_lw = Linework::new(&segs, &index);
    let walls = walls_of(&segs, 1.2, 0.35, 1.0);
    let inner = match width {
        Some(w) => walls_of(&symbol_pen_segs(pg, region, w), 2.0, 0.35, 1.0),
        None => vec![],
    };
    let tiny: Vec<Seg> = segs.iter().filter(|s| (s.x2 - s.x1).jhypot(s.y2 - s.y1) < 1.2).cloned().collect();
    let tiny_walls = walls_of(&tiny, 0.1, 0.35, 1.0);
    let bands = pair_walls(&walls, &PairOpts { min_pt: (3.5 / 12.0) * ppf, max_pt: (100.0 / 12.0) * ppf, min_overlap: 4.0, rung_extra: &tiny_walls, inner: &inner, segs: &segs });
    let in_box = |p: Pt, d: &almosttakeoff_plan::Device| p[0] >= d.x0 - 2.0 && p[0] <= d.x1 + 2.0 && p[1] >= d.y0 - 2.0 && p[1] <= d.y1 + 2.0;
    let mut stretches: Vec<Stretch> = stretches_of(&bands, Some(ppf), Some(&duct_lw))
        .into_iter()
        .filter(|s| s.u1 - s.u0 >= 5f64.max(0.6 * s.d_pt))
        .filter(|s| !plan.devices.iter().any(|d| in_box(s.a, d) && in_box(s.b, d)))
        .filter(|s| { let m = s.mid(); in_region(region, m[0], m[1]) })
        .collect();
    let thin = |g: &Seg| {
        let Some(p) = pg.paths.get(g.p) else { return false };
        if (p.paint != "s" && p.paint != "b") || p.dash || p.w > 0.4 || width.is_some_and(|w| p.w >= w - 0.03) {
            return false;
        }
        is_dark(&p.color)
    };
    let plan_lw = Linework::new(&plan.segs, &plan.index);
    let mut labels = size_labels_of(&page.lines, &page.words, Some(region), Some(&plan_lw), &thin);
    let leader_pen = width.and_then(|w| mid_leader_pen(page, plan, &labels, w, region, &plan_lw));
    let leads = |g: &Seg| thin(g) || leader_pen.is_some_and(|lp| { let p = pg.paths.get(g.p); p.is_some_and(|p| (p.w - lp).abs() < 0.005) && solid_dark(p) });
    if leader_pen.is_some() {
        labels = size_labels_of(&page.lines, &page.words, Some(region), Some(&plan_lw), &leads);
    }
    if !o.checked_scale {
        if let Some(k) = scale_from_labels(&stretches, &labels, Some(ppf)) {
            return Ducts { scale_off: Some(k), ..Default::default() };
        }
    }
    stretches = label_stretches(stretches, &labels, Some(ppf));
    let mut pipe_lbls: Vec<PipeLabel> = pipe_labels(&page.lines, region, Some(&plan_lw), &leads);
    for (text, tips, at) in o.pipe_keyed {
        for tip in tips {
            pipe_lbls.push(PipeLabel { t: text.clone(), cx: at[0], cy: at[1], size: 6.0, at: Some(*tip) });
        }
    }
    let inst_lbls: Vec<(String, Option<Pt>)> = view_lines.iter().filter(|l| INSTRUMENT_TAG.is_match(&l.t.trim().to_uppercase())).map(|l| (l.t.clone(), leader_of_label(l.bbox(), &plan_lw, &leads, &TraceOpts { ang: l.ang, pad: 5.0, ..Default::default() }))).collect();
    let tag_set0: HashSet<String> = o.equip_tags.iter().map(|t| t.to_uppercase()).collect();
    let vav_tags: HashSet<String> = plan.vavs.iter().map(|v| v.tag.to_uppercase()).collect();
    let is_equip = |t: &str| tag_set0.contains(t) || vav_tags.contains(t) || UNIT_TAG.is_match(t);
    let vtexts = texts(&view_lines);
    let (kept, mut nd_out) = not_duct(stretches, &pipe_lbls, &inst_lbls, &vtexts, ppf, &is_equip, Some(&walls));
    stretches = kept;
    {
        let leaders: Vec<&Seg> = label_leaders(&view_lines.iter().map(|l| (*l).clone()).collect::<Vec<_>>(), &plan_lw, Some(region)).into_iter().map(|i| &plan.segs[i]).collect();
        let mut keep = vec![];
        for st in stretches {
            if st.vav.is_some() || !on_leaders(&st, &leaders, 1.5, 0.6, st.size.is_none()) {
                keep.push(st);
                continue;
            }
            nd_out.push(NotDuct::of(&st, "leader", "leaders", ""));
        }
        stretches = keep;
    }
    stretches.retain(|s| s.size.is_some() || !(s.w_in.unwrap_or(f64::NAN) < 4.6));
    stretches.retain(|s| !lines_side_by_side(s));
    let liners: Vec<bool> = (0..stretches.len()).map(|i| liner_inside(i, &stretches)).collect();
    stretches = stretches.into_iter().zip(liners).filter(|(_, l)| !l).map(|(s, _)| s).collect();
    let louvers = louver_notes(&view_lines, &page.lines, &plan_lw, &leads);
    let louver_at: Vec<Pt> = louvers.iter().filter(|v| v.led).map(|v| v.at).collect();
    if !louver_at.is_empty() {
        stretches.retain(|st| !louver_outline(st, &louver_at));
    }
    let widest = labels.iter().filter_map(|l| size_label(&l.text)).map(|z| z.w.max(z.d)).fold(0.0, f64::max);
    if widest > 0.0 {
        stretches.retain(|s| s.size.is_some() || !(s.w_in.unwrap_or(f64::NAN) > 48f64.max(1.6 * widest)));
    }
    let mut units: Vec<String> = vec![];
    let mut unit_shapes: Vec<UnitShape> = vec![];
    let all_lines: Vec<&Line> = page.lines.iter().collect();
    let unit_tag_lines: Vec<UnitTag> = tag_lines(page, &all_lines, &|t| tag_set0.contains(t) || UNIT_TAG.is_match(t))
        .into_iter()
        .map(|l| {
            let pad = if l.ocr.is_none() { 5.0 } else { 5f64.max(0.7 * l.size) };
            let at = leader_of_label(l.bbox(), &plan_lw, &leads, &TraceOpts { ang: l.ang, pad, ..Default::default() });
            UnitTag { t: l.t.clone(), cx: l.cx, cy: l.cy, size: l.size, x0: l.x0, y0: l.y0, x1: l.x1, y1: l.y1, ang: l.ang, ocr: l.ocr, at }
        })
        .collect();
    stretches = leave_out_units(stretches, &unit_tag_lines, ppf, &mut units, &mut unit_shapes);
    stretches = units_beside(stretches, &unit_tag_lines, ppf, &mut units, &mut unit_shapes);
    for v in plan.vavs.iter_mut() {
        let Some(label) = v.label else { continue };
        if v.lead.is_some() {
            continue;
        }
        let ang = v.word.and_then(|w| w.word()).map(|i| page.words[i].ang).unwrap_or(0.0);
        if let Some(at) = leader_of_label(label, &plan_lw, &leads, &TraceOpts { ang, pad: 5.0, bend: true, ..Default::default() }) {
            if (at[0] - v.x).jhypot(at[1] - v.y) > 1.5 * ppf {
                v.lead = Some(at);
            }
        }
    }
    let places = place_vav_boxes(&stretches, &plan.vavs, &plan_lw, &thin, Some(&duct_lw), ppf, 10.0);
    stretches = cut_casings(stretches, &mut plan.vavs, &places);
    let placed: HashSet<String> = plan.vavs.iter().filter(|v| v.bx.as_ref().is_some_and(|b| b.at.as_deref() == Some("controls"))).map(|v| v.tag.clone()).collect();
    let rest_idx: Vec<usize> = (0..plan.vavs.len()).filter(|&i| !placed.contains(&plan.vavs[i].tag)).collect();
    let lines_lw = Linework::with_paths(&plan.segs, &plan.index, &pg.paths);
    let duct_pen = width.unwrap_or(1.2);
    let sym_of = |st: &Stretch| -> [Option<EndSymbol>; 2] {
        [end_symbol(&EndAt { p: st.a, out: [-st.dir[0], -st.dir[1]], d: st.d_pt }, &lines_lw, duct_pen), end_symbol(&EndAt { p: st.b, out: st.dir, d: st.d_pt }, &lines_lw, duct_pen)]
    };
    stretches.retain(|st| {
        if st.vav.is_some() {
            return true;
        }
        let [a, b] = sym_of(st);
        let deep = [&a, &b].iter().map(|x| x.as_ref().and_then(|x| x.along).map(|al| 1.2 * al + 2.0).unwrap_or(f64::INFINITY)).fold(f64::INFINITY, f64::min);
        !(a.as_ref().is_some_and(|a| a.kind == "turn") && b.as_ref().is_some_and(|b| b.kind == "turn") && {
            let (a, b) = (a.as_ref().unwrap(), b.as_ref().unwrap());
            (a.center[0] - b.center[0]).jhypot(a.center[1] - b.center[1]) < 1.5
        } && st.u1 - st.u0 <= (1.4 * st.d_pt).min(deep))
    });
    let wider: Vec<bool> = (0..stretches.len()).map(|i| inside_wider(i, &stretches, ppf)).collect();
    stretches = stretches.into_iter().zip(wider).filter(|(_, w)| !w).map(|(s, _)| s).collect();
    let mut symbols: HashMap<(usize, char), EndSymbol> = HashMap::new();
    for (i, st) in stretches.iter().enumerate() {
        let [a, b] = sym_of(st);
        if let Some(a) = a {
            symbols.insert((i, 'a'), a);
        }
        if let Some(b) = b {
            symbols.insert((i, 'b'), b);
        }
    }
    for s in symbols.values() {
        if s.kind != "turn" {
            continue;
        }
        for d in plan.devices.iter_mut() {
            if d.letter.is_none() && (d.cx - s.center[0]).abs() < 2.5 && (d.cy - s.center[1]).abs() < 2.5 {
                d.turn_box = true;
            }
        }
    }
    let crop = crop_edges(&plan.segs, region, &segs);
    let risers = round_risers(&lines_lw, region, duct_pen);
    let mut rest: Vec<almosttakeoff_plan::Vav> = rest_idx.iter().map(|&i| plan.vavs[i].clone()).collect();
    mark_vavs(&mut stretches, &mut rest, ppf, o.vav_inlets, o.vav_hot);
    stretches = drop_over_casings(stretches, &mut rest, ppf);
    let links = link_stretches(&mut stretches, LinkOpts { devices: &plan.devices, vavs: &[], boxless: &mut rest, vav_inlets: o.vav_inlets, duct: Some(&duct_lw), pt_per_ft: ppf, symbols: &symbols, lines: Some(&lines_lw), risers: &risers, crop });
    for &i in &links.cleared {
        stretches[i].vav = None;
    }
    for (k, &i) in rest_idx.iter().enumerate() {
        plan.vavs[i] = rest[k].clone();
    }
    let link_list: Vec<&Link> = links.links();
    let cabinets = cabinets_of(&stretches, &link_list, ppf);
    let taken_units: HashSet<String> = units.iter().cloned().collect();
    let named = name_cabinets(&stretches, &cabinets, &unit_tag_lines, ppf, &taken_units);
    for &ci in &cabinets {
        stretches[ci].dropped = true;
        let tag = named.get(&ci);
        if let Some(t) = tag {
            let mut sh = UnitShape::of(t, &stretches[ci]);
            sh.beside = true;
            unit_shapes.push(sh);
        }
        nd_out.push(NotDuct::of(&stretches[ci], "unit", if tag.is_some() { "tagged" } else { "cabinet" }, tag.map(|s| s.as_str()).unwrap_or("")));
    }
    carry_sizes(&mut stretches, &link_list);
    let mut runs = chain_runs(&stretches, &links);
    for (i, s) in stretches.iter_mut().enumerate() {
        s.id = format!("s{}", i + 1);
    }
    for r in runs.iter_mut() {
        for w in ["start", "end"] {
            let l = if w == "start" { &r.start } else { &r.end };
            if l.as_ref().is_some_and(|l| l.kind != "open" && l.kind != "cap") {
                continue;
            }
            let n = r.pts.len();
            if n < 2 {
                continue;
            }
            let (p, q) = if w == "start" { (r.pts[0], r.pts[1]) } else { (r.pts[n - 1], r.pts[n - 2]) };
            let si = if w == "start" { r.parts.first().and_then(|x| x.first()) } else { r.parts.last().and_then(|x| x.first()) };
            let Some(st) = si.and_then(|&i| stretches.get(i)) else { continue };
            let len = (p[0] - q[0]).jhypot(p[1] - q[1]);
            if len < 1e-6 {
                continue;
            }
            let out = [(p[0] - q[0]) / len, (p[1] - q[1]) / len];
            let end = EndAt { p, out, d: st.d_pt };
            let was_cap = l.as_ref().is_some_and(|l| l.kind == "cap");
            let base = l.clone();
            let mk = |tap: bool| {
                let mut x = base.clone().unwrap_or_else(|| Link::new("open", almosttakeoff_ducts::graph::End { s: 0, w: 'a', p, out, d: st.d_pt }, None, p));
                x.kind = "open".into();
                x.existing = true;
                if tap {
                    x.tap_existing = true;
                }
                x
            };
            let new = if existing_at(&end, &lines_lw, duct_pen, ppf) {
                Some(mk(false))
            } else if !was_cap && existing_across(&end, &lines_lw, duct_pen, ppf) {
                Some(mk(true))
            } else {
                None
            };
            if let Some(nl) = new {
                if w == "start" {
                    r.start = Some(nl);
                } else {
                    r.end = Some(nl);
                }
            }
        }
    }
    for v in plan.vavs.iter_mut() {
        let Some(c) = stretches.iter().find(|st| st.vav.as_deref() == Some(v.tag.as_str())) else { continue };
        let ends = [EndAt { p: c.a, out: [-c.dir[0], -c.dir[1]], d: c.d_pt }, EndAt { p: c.b, out: c.dir, d: c.d_pt }];
        if ends.iter().any(|e| existing_across(e, &lines_lw, duct_pen, ppf) || existing_at(e, &lines_lw, duct_pen, ppf)) {
            v.existing_inlets = true;
        }
    }
    let tag_set: HashSet<String> = o.equip_tags.iter().map(|t| t.to_uppercase()).collect();
    let equipment: Vec<Equipment> = tag_lines(page, &view_lines, &|t| tag_set.contains(t) || UNIT_TAG.is_match(t)).into_iter().map(|l| Equipment { tag: l.t.trim().to_string(), x: l.cx, y: l.cy, size: l.size }).collect();
    let area = (region[2] - region[0]) * (region[3] - region[1]);
    let in_pictures: f64 = pg.images.iter().map(|im| 0f64.max(region[2].min(im.x1) - region[0].max(im.x0)) * 0f64.max(region[3].min(im.y1) - region[1].max(im.y0))).sum();
    let picture = area > 0.0 && in_pictures >= 0.7 * area;
    let used: HashSet<usize> = stretches.iter().filter_map(|s| s.li).collect();
    let free_tags = if picture {
        labels.iter().enumerate().filter(|(i, _)| !used.contains(i)).map(|(_, l)| (l.text.clone(), l.x, l.y, l.at.or_else(|| any_leader_end(l.bx, l.ang, &plan_lw)))).collect()
    } else {
        vec![]
    };
    let links_out: Vec<Link> = link_list.into_iter().cloned().collect();
    Ducts { scale_off: None, stretches, links: links_out, runs, labels, duct_width: width, equipment, unit_boxes: units, unit_shapes, not_duct: nd_out, louvers, picture, free_tags }
}
