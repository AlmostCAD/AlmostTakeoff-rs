//! Glyphs -> words -> lines (words.js). A word is glyphs that touch along one baseline; a line is the words of one
//! baseline that sit close (a gap of about a space or two). Rotated text (duct sizes along a vertical duct) reads along
//! its own baseline. Everything keeps where it sits: the box of every word and line in page points. The sorts are
//! V8's (jsort), so the words come out in the JS engine's order.

use crate::jsort::js_sort;
use almosttakeoff_model::{Glyph, Line, Word};
use std::collections::HashMap;

const ASC: f64 = 0.74; // the top of a capital above the baseline, in ems
const DESC: f64 = 0.21; // a descender below it

fn box_of(dx: f64, dy: f64, a0: f64, a1: f64, n: f64, size: f64) -> [f64; 4] {
    let lo = n - DESC * size;
    let hi = n + ASC * size;
    let pts = [(a0, lo), (a1, lo), (a1, hi), (a0, hi)].map(|(a, m)| (dx * a - dy * m, dy * a + dx * m));
    let xs = pts.map(|p| p.0);
    let ys = pts.map(|p| p.1);
    [
        xs.iter().copied().fold(f64::INFINITY, f64::min),
        ys.iter().copied().fold(f64::INFINITY, f64::min),
        xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    ]
}

/// Options: break a word at a gap of `word_gap` ems, a line at `line_gap` ems.
#[derive(Clone, Copy, Debug)]
pub struct WordOpts {
    pub word_gap: f64,
    pub line_gap: f64,
}
impl Default for WordOpts {
    fn default() -> Self {
        WordOpts { word_gap: 0.15, line_gap: 1.2 }
    }
}

struct Item {
    i: usize,
    a: f64,
    n: f64,
    size: f64,
}

struct Cur {
    t: String,
    a0: f64,
    a1: f64,
    n: f64,
    size: f64,
    f: String,
    gi: Vec<usize>,
    unk: usize,
    keys: Vec<String>,
    ocr: Option<f64>,
}

/// Words and lines of decoded glyphs (each with its `ch`). -> (words, lines); a line's `words` index the words.
pub fn build_words(glyphs: &[Glyph], opts: WordOpts) -> (Vec<Word>, Vec<Line>) {
    // by baseline direction (to the degree), in the order the directions first come
    let mut groups: Vec<(i64, Vec<usize>)> = vec![];
    let mut at: HashMap<i64, usize> = HashMap::new();
    for (i, g) in glyphs.iter().enumerate() {
        if !(g.size > 0.0) {
            continue;
        }
        let deg = ((((g.dy.atan2(g.dx) * 180.0) / std::f64::consts::PI + 0.5).floor() as i64 % 360) + 360) % 360;
        let k = *at.entry(deg).or_insert_with(|| {
            groups.push((deg, vec![]));
            groups.len() - 1
        });
        groups[k].1.push(i);
    }
    // (words with their line's id; sorted at the end)
    let mut words: Vec<(Word, usize)> = vec![];
    let mut lines: Vec<(Line, Vec<usize>)> = vec![];
    for (deg, idx) in &groups {
        let r = (*deg as f64 * std::f64::consts::PI) / 180.0;
        let (dx, dy) = (r.cos(), r.sin());
        let mut items: Vec<Item> = idx.iter().map(|&i| {
            let g = &glyphs[i];
            Item { i, a: dx * g.x + dy * g.y, n: -dy * g.x + dx * g.y, size: g.size }
        }).collect();
        js_sort(&mut items, |p, q| p.n - q.n);
        // baselines: glyphs within a quarter of an em of each other across the baseline
        struct Row {
            n: f64,
            size: f64,
            items: Vec<Item>,
            sum: f64,
        }
        let mut rows: Vec<Row> = vec![];
        for it in items {
            let new_row = match rows.last() {
                None => true,
                Some(row) => it.n - row.n > 0.25 * row.size.min(it.size),
            };
            if new_row {
                rows.push(Row { n: it.n, size: it.size, sum: it.n, items: vec![it] });
            } else {
                let row = rows.last_mut().unwrap();
                row.sum += it.n;
                row.size = row.size.max(it.size);
                row.items.push(it);
                row.n = row.sum / row.items.len() as f64;
            }
        }
        for mut rw in rows {
            js_sort(&mut rw.items, |p, q| p.a - q.a);
            // drop a glyph drawn twice in the same place (bold made by drawing twice)
            let mut its: Vec<Item> = vec![];
            for it in rw.items {
                if let Some(last) = its.last() {
                    if glyphs[last.i].ch == glyphs[it.i].ch && (last.a - it.a).abs() < 0.1 * it.size && (last.n - it.n).abs() < 0.1 * it.size {
                        continue;
                    }
                }
                its.push(it);
            }
            let mut cur: Option<Cur> = None;
            let mut row_words: Vec<usize> = vec![];
            let close = |cur: &mut Option<Cur>, words: &mut Vec<(Word, usize)>, row_words: &mut Vec<usize>| {
                let Some(c) = cur.take() else { return };
                let b = box_of(dx, dy, c.a0, c.a1, c.n, c.size);
                words.push((
                    Word {
                        t: c.t,
                        x0: b[0],
                        y0: b[1],
                        x1: b[2],
                        y1: b[3],
                        cx: (b[0] + b[2]) / 2.0,
                        cy: (b[1] + b[3]) / 2.0,
                        size: c.size,
                        ang: *deg as f64,
                        dx,
                        dy,
                        a0: c.a0,
                        a1: c.a1,
                        n: c.n,
                        f: c.f,
                        gi: c.gi,
                        unk: c.unk,
                        keys: c.keys,
                        ocr: c.ocr,
                    },
                    usize::MAX,
                ));
                row_words.push(words.len() - 1);
            };
            let mut prev_end = f64::NEG_INFINITY;
            for it in &its {
                let g = &glyphs[it.i];
                let end = it.a + g.adv;
                if g.ch == " " || (g.sp && (g.ch == " " || g.ch == "\u{fffd}")) {
                    close(&mut cur, &mut words, &mut row_words);
                    prev_end = end;
                    continue;
                }
                let gap = it.a - prev_end;
                let same_size = cur.as_ref().is_some_and(|c| c.size.max(it.size) / c.size.min(it.size) < 1.6);
                if cur.is_none() || gap > opts.word_gap * it.size || gap < -0.6 * it.size || !same_size {
                    close(&mut cur, &mut words, &mut row_words);
                    cur = Some(Cur { t: String::new(), a0: it.a, a1: end, n: it.n, size: it.size, f: g.f.clone(), gi: vec![], unk: 0, keys: vec![], ocr: None });
                }
                let c = cur.as_mut().unwrap();
                c.t.push_str(&g.ch);
                c.gi.push(it.i);
                if let Some(o) = g.ocr {
                    c.ocr = Some(c.ocr.unwrap_or(100.0).min(o));
                }
                c.a1 = c.a1.max(end);
                if g.ch == "\u{fffd}" {
                    c.unk += 1;
                    if let Some(k) = &g.key {
                        c.keys.push(k.clone());
                    }
                }
                prev_end = prev_end.max(end);
            }
            close(&mut cur, &mut words, &mut row_words);
            // lines: the words of this baseline that sit within line_gap ems of each other
            struct Ln {
                parts: Vec<String>,
                words: Vec<usize>,
                a0: f64,
                a1: f64,
                n: f64,
                size: f64,
            }
            let mut ln: Option<Ln> = None;
            let close_line = |ln: &mut Option<Ln>, lines: &mut Vec<(Line, Vec<usize>)>, words: &mut Vec<(Word, usize)>| {
                let Some(l) = ln.take() else { return };
                let b = box_of(dx, dy, l.a0, l.a1, l.n, l.size);
                let oc: Vec<f64> = l.words.iter().filter_map(|&w| words[w].0.ocr).collect();
                let id = lines.len();
                for &w in &l.words {
                    words[w].1 = id;
                }
                lines.push((
                    Line {
                        t: l.parts.concat(),
                        words: vec![],
                        x0: b[0],
                        y0: b[1],
                        x1: b[2],
                        y1: b[3],
                        cx: (b[0] + b[2]) / 2.0,
                        cy: (b[1] + b[3]) / 2.0,
                        size: l.size,
                        ang: *deg as f64,
                        dx,
                        dy,
                        n: l.n,
                        a0: l.a0,
                        a1: l.a1,
                        ocr: if oc.is_empty() { None } else { Some(oc.iter().copied().fold(f64::INFINITY, f64::min)) },
                    },
                    l.words,
                ));
            };
            for &wi in &row_words {
                let w = &words[wi].0;
                let joins = ln.as_ref().is_some_and(|l| w.a0 - l.a1 <= opts.line_gap * w.size && l.size.max(w.size) / l.size.min(w.size) < 1.3);
                if joins {
                    let l = ln.as_mut().unwrap();
                    l.parts.push(" ".into());
                    l.parts.push(w.t.clone());
                    l.words.push(wi);
                    l.a1 = l.a1.max(w.a1);
                } else {
                    close_line(&mut ln, &mut lines, &mut words);
                    let w = &words[wi].0;
                    ln = Some(Ln { parts: vec![w.t.clone()], words: vec![wi], a0: w.a0, a1: w.a1, n: w.n, size: w.size });
                }
            }
            close_line(&mut ln, &mut lines, &mut words);
        }
    }
    // reading order: top to bottom, then left to right (page y is up)
    let order = |p: (f64, f64, f64), q: (f64, f64, f64)| if (p.0 - q.0).abs() > 0.5 * p.2.min(q.2) { q.0 - p.0 } else { p.1 - q.1 };
    let wkey = |w: &Word| (w.cy, w.x0, w.size);
    let mut widx: Vec<usize> = (0..words.len()).collect();
    js_sort(&mut widx, |&a, &b| order(wkey(&words[a].0), wkey(&words[b].0)));
    let mut pos = vec![0usize; words.len()];
    for (k, &i) in widx.iter().enumerate() {
        pos[i] = k;
    }
    let mut lidx: Vec<usize> = (0..lines.len()).collect();
    js_sort(&mut lidx, |&a, &b| order((lines[a].0.cy, lines[a].0.x0, lines[a].0.size), (lines[b].0.cy, lines[b].0.x0, lines[b].0.size)));
    let mut slots: Vec<Option<(Line, Vec<usize>)>> = lines.into_iter().map(Some).collect();
    let out_lines: Vec<Line> = lidx.iter().map(|&i| {
        let (mut l, ws) = slots[i].take().unwrap();
        l.words = ws.iter().map(|&w| pos[w]).collect();
        l
    }).collect();
    let mut wslots: Vec<Option<Word>> = words.into_iter().map(|(w, _)| Some(w)).collect();
    let out_words: Vec<Word> = widx.iter().map(|&i| wslots[i].take().unwrap()).collect();
    (out_words, out_lines)
}

/// The words (or lines) whose middle is inside a box.
pub fn within<'a, T>(list: &'a [T], b: [f64; 4], mid: impl Fn(&T) -> (f64, f64)) -> Vec<&'a T> {
    list.iter().filter(|w| {
        let (cx, cy) = mid(w);
        cx >= b[0] && cx <= b[2] && cy >= b[1] && cy <= b[3]
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(ch: &str, x: f64, y: f64, adv: f64) -> Glyph {
        Glyph { ch: ch.into(), x, y, dx: 1.0, dy: 0.0, size: 10.0, adv, sp: ch == " ", ..Default::default() }
    }

    #[test]
    fn glyphs_that_touch_are_a_word_and_close_words_a_line() {
        let gs = vec![g("M", 0.0, 0.0, 8.0), g("-", 8.0, 0.0, 3.0), g("1", 11.0, 0.0, 5.0), g(" ", 16.0, 0.0, 3.0), g("P", 19.0, 0.0, 6.0), g("X", 200.0, 0.0, 6.0), g("A", 0.0, 50.0, 6.0)];
        let (w, l) = build_words(&gs, WordOpts::default());
        let ts: Vec<&str> = w.iter().map(|w| w.t.as_str()).collect();
        assert_eq!(ts, vec!["A", "M-1", "P", "X"], "top to bottom, then left to right");
        let lt: Vec<&str> = l.iter().map(|l| l.t.as_str()).collect();
        assert_eq!(lt, vec!["A", "M-1 P", "X"]);
        assert_eq!(l[1].words.iter().map(|&i| w[i].t.as_str()).collect::<Vec<_>>(), vec!["M-1", "P"]);
    }

    #[test]
    fn vertical_text_reads_along_its_baseline() {
        let up = |ch: &str, y: f64| Glyph { ch: ch.into(), x: 100.0, y, dx: 0.0, dy: 1.0, size: 10.0, adv: 6.0, ..Default::default() };
        let (w, _) = build_words(&[up("2", 0.0), up("4", 6.0), up("x", 12.0), up("1", 18.0), up("2", 24.0)], WordOpts::default());
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].t, "24x12");
        assert_eq!(w[0].ang, 90.0);
        assert!(w[0].y1 - w[0].y0 > w[0].x1 - w[0].x0, "a vertical word is tall");
    }

    #[test]
    fn a_glyph_drawn_twice_counts_once() {
        let (w, _) = build_words(&[g("A", 0.0, 0.0, 6.0), g("A", 0.2, 0.0, 6.0), g("B", 6.0, 0.0, 6.0)], WordOpts::default());
        assert_eq!(w[0].t, "AB");
    }
}
