//! Fonts that name nothing, in an order of their own (fontorder.js). A TrueType font with no glyph names and no
//! Unicode cmap is read by the standard Macintosh order: every Windows TrueType font starts with it, a model's PDF
//! exports keep it. Some fonts do not: the TrueType Roman fonts a drawing program plots and the fonts a PostScript
//! printer driver re-embeds keep the Mac order with a glyph or two taken out or put in, so the Mac order reads them
//! shifted: "PARTIAL" as "O@QSH@K", "M101" as "O323".
//!
//! [`solve_order`] finds the shift and reads every glyph the text uses:
//! - letters: the shift whose letters read like English (letter pairs) by a clear margin; the Mac order itself verified
//!   this way is left alone;
//! - digits: with too few letters to tell, the one shift whose digits look like digits (0 6 9 two contours, 8 three,
//!   only a 1 narrow);
//! - the rest by its shape (a space has no outline; a full stop is a dot on the line, a comma dips under it, a hyphen
//!   is a flat stroke half way up, " ' marks at the top, a colon two dots), among the Mac order's marks near the shift;
//!   another mark takes the shift of the glyphs either side of it when they agree, else stays unread.
//!
//! A shift is never guessed: unverified, the Mac order stands.

use crate::tables::STANDARD_MAC_CHARS;
use crate::truetype::GlyphBox;
use std::collections::{BTreeMap, BTreeSet, HashMap};

// ln P(next letter | letter), A..Z and _ (a word's edge), as levels 0..35 of LO + STEP * level
const PAIRS: [&str; 27] = [
    "0npq5ho6n5orqt0n4spslmmgn3s", // A
    "rka8u666mi6sdgt66rnbr669o6t", // B
    "t5i6rd2tl2trndt62njso292d2n", // C
    "m7lmtok2q82g9api2pqkpeiik2w", // D
    "pgopokfai57pmrlmbsrpbllmn4w", // E
    "p44hps44u44rf4sb4qmpl4b9j4v", // F
    "pdfcu5jro55ncqp75spoq55575v", // G
    "s62ax224q22g62s62keoia26g2t", // H
    "lirqpnp151hqmvpm1nsugk1h1mm", // I
    "gccwrcccccccccxkccococcccch", // J
    "h95dwgf5q55dfl5555pjp5e5c5w", // K
    "tidpui83t3aqp3rm3hollhb5n3t", // L
    "upfpuf44n449qjsp44ncj474f4u", // M
    "n1nusgt5l1kkdmq957qqnfb1j8v", // N
    "hmlmlqn1lfkpqtoq1toqrnrl76s", // O
    "tbipt3fir33rcdqm3sqom373m3t", // P
    "jfffjffffffffffffkfoyfmfffr", // Q
    "sdkpucj1p1okjnsd4lpqnhe1n1u", // R
    "ofm7s81rq1niigmlh1osmfh1h1w", // S
    "q9ogs00vq6ghb8rf0npol0j6l0v", // T
    "mnrmmbn7s44pqsdr4sst444874s", // U
    "q88by8b8u88888m88af8i888b8q", // V
    "q5abp8dtu55b5psd5nrb5555b5v", // W
    "palarqajqaaaaaatadauaaaafaw", // X
    "6ed9n6i9f66kk8uq69rl66q666x", // Y
    "ldddydddldddddukddddddddddr", // Z
    "sorpnpmmqkmoonqqeostmjodlf0", // _
];
const LO: f64 = -11.0;
const STEP: f64 = 11.0 / 35.0;

fn lp(a: usize, b: usize) -> f64 {
    let c = PAIRS[a].as_bytes()[b] as char;
    LO + STEP * c.to_digit(36).unwrap_or(0) as f64
}

/// How English a text's letters read: the mean ln P of its letter pairs (words of 2 letters or more) and their count.
pub fn letter_score(text: &str) -> (f64, usize) {
    let up = text.to_uppercase();
    let mut sum = 0.0;
    let mut n = 0;
    for w in up.split(|c: char| !c.is_ascii_uppercase()) {
        if w.chars().count() < 2 {
            continue;
        }
        let mut prev = 26;
        for ch in w.bytes() {
            let c = (ch - b'A') as usize;
            sum += lp(prev, c);
            n += 1;
            prev = c;
        }
        sum += lp(prev, 26);
        n += 1;
    }
    (if n > 0 { sum / n as f64 } else { 0.0 }, n)
}

const KS: [i32; 13] = [-6, -5, -4, -3, -2, -1, 0, 1, 2, 3, 4, 5, 6];

fn mac(gid: u32, k: i32) -> Option<&'static str> {
    let i = gid as i64 + k as i64;
    if i >= 3 && i < STANDARD_MAC_CHARS.len() as i64 {
        let c = STANDARD_MAC_CHARS[i as usize];
        if c.is_empty() { None } else { Some(c) }
    } else {
        None
    }
}
fn is_alnum(c: Option<&str>) -> bool {
    matches!(c, Some(s) if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric())
}
fn is_digit(c: Option<&str>) -> bool {
    matches!(c, Some(s) if s.len() == 1 && s.as_bytes()[0].is_ascii_digit())
}
fn digit_nc(d: &str) -> &'static [i32] {
    match d {
        "0" => &[2],
        "1" | "2" | "3" | "5" | "7" => &[1],
        "4" => &[1, 2],
        "6" | "9" => &[2],
        "8" => &[3],
        _ => &[],
    }
}

/// The kind of mark a glyph's box says it is (h: the cap height).
pub fn shape_of(b: Option<&GlyphBox>, h: f64) -> &'static str {
    let Some(b) = b else { return "other" };
    if h == 0.0 {
        return "other";
    }
    let w = (b.x1 - b.x0) as f64;
    let ht = (b.y1 - b.y0) as f64;
    let (y0, y1) = (b.y0 as f64, b.y1 as f64);
    if b.nc == 0 {
        return "space";
    }
    if y0 >= 0.45 * h {
        return if b.nc >= 2 && w >= 0.6 * ht { "top2" } else if b.nc == 1 { "top1" } else { "other" };
    }
    if ht <= 0.22 * h && w <= 0.32 * h && y0 >= -0.06 * h && y1 <= 0.25 * h {
        return "dot";
    }
    if w <= 0.35 * h && y0 < -0.06 * h && y1 <= 0.3 * h && ht <= 0.55 * h {
        return "comma";
    }
    if b.nc == 1 && ht <= 0.18 * h && w >= 1.6 * ht && y0 >= 0.12 * h && y1 <= 0.75 * h {
        return "dash";
    }
    if b.nc == 2 && ht <= 0.55 * h && w >= 1.2 * ht && y0 >= 0.1 * h && y1 <= 0.8 * h {
        return "equals";
    }
    if b.nc >= 2 && w <= 0.35 * h && y1 >= 0.4 * h && y1 <= 0.85 * h {
        return if y0 >= -0.06 * h { "colon" } else { "semicolon" };
    }
    "other"
}

fn class_of(c: &str) -> &'static str {
    match c {
        " " => "space",
        "." => "dot",
        "," => "comma",
        "-" => "dash",
        "=" => "equals",
        "\"" | "°" => "top2",
        "'" | "`" => "top1",
        ":" => "colon",
        ";" => "semicolon",
        _ => "other",
    }
}
fn class_char(c: &str) -> &'static str {
    match c {
        "dot" => ".",
        "comma" => ",",
        "dash" => "-",
        "equals" => "=",
        "top2" => "\"",
        "top1" => "'",
        "colon" => ":",
        "semicolon" => ";",
        _ => " ",
    }
}

/// The text of runs of glyph ids (None: a gap between words) read by the Mac order shifted by k; a blank glyph is a
/// space.
fn text_at(runs: &[Vec<Option<u32>>], k: i32, empty: &dyn Fn(u32) -> bool) -> String {
    let mut s = String::new();
    for r in runs {
        for gid in r {
            match gid {
                None => s.push(' '),
                Some(g) if empty(*g) => s.push(' '),
                Some(g) => s.push_str(mac(*g, k).unwrap_or("?")),
            }
        }
        s.push(' ');
    }
    s
}

fn by_letters(runs: &[Vec<Option<u32>>], empty: &dyn Fn(u32) -> bool) -> Option<(i32, f64)> {
    let mut res: Vec<(i32, f64, usize)> = KS.iter().map(|&k| {
        let (score, n) = letter_score(&text_at(runs, k, empty));
        (k, score, n)
    }).collect();
    // (stable: a tie keeps the shifts' order)
    res.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let (a, b) = (res[0], res[1]);
    if a.2 < 24 || a.1 < -3.6 || a.1 - b.1 < 0.5 {
        return None;
    }
    Some((a.0, a.1 - b.1))
}

fn by_digits(uses: &BTreeMap<u32, usize>, bx: &dyn Fn(u32) -> Option<GlyphBox>) -> Option<i32> {
    let mut fit = vec![];
    for &k in &KS {
        let ds: Vec<(u32, &str, GlyphBox)> = uses.keys().filter_map(|&gid| {
            let d = mac(gid, k);
            let b = bx(gid);
            match (d, b) {
                (Some(d), Some(b)) if is_digit(Some(d)) && b.nc > 0 => Some((gid, d, b)),
                _ => None,
            }
        }).collect();
        if ds.iter().map(|q| q.1).collect::<BTreeSet<_>>().len() < 2 {
            continue;
        }
        let width = |b: &GlyphBox| (b.x1 - b.x0) as f64;
        let mut others: Vec<f64> = ds.iter().filter(|q| q.1 != "1").map(|q| width(&q.2)).collect();
        others.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let wide = if others.is_empty() { 0.0 } else { others[others.len() >> 1] };
        let (mut bad, mut strong) = (0, 0);
        for q in &ds {
            if !digit_nc(q.1).contains(&q.2.nc) {
                bad += 1;
            } else if q.2.nc >= 2 {
                strong += 1;
            }
            if q.1 == "1" && wide != 0.0 && width(&q.2) <= 0.75 * wide {
                strong += 1; // a 1 is narrow (unless it stands on a foot)
            } else if q.1 != "1" && wide != 0.0 && width(&q.2) <= 0.5 * wide {
                bad += 1; // only a 1 is that narrow
            }
        }
        if bad == 0 && strong > 0 {
            fit.push(k);
        }
    }
    if fit.len() == 1 { Some(fit[0]) } else { None }
}

/// What an order says: the shift, how it was told ('letters', 'digits', 'before') and the characters of the glyphs the
/// text uses (None for the Mac order itself, verified).
#[derive(Clone, Debug)]
pub struct Order {
    pub k: i32,
    pub by: &'static str,
    pub chars: Option<HashMap<u32, Option<String>>>,
}

/// uses: the glyphs the text uses (gid -> count); runs: the text (None: a gap between words); bx(gid) -> its box;
/// empty(gid) -> blank; k: a shift found before (the same font on an earlier page) to read the glyphs by.
/// -> None (nothing says yet), the Mac order verified (k 0, no chars) or the shift with every used glyph's character.
pub fn solve_order(
    uses: &BTreeMap<u32, usize>,
    runs: &[Vec<Option<u32>>],
    bx: &dyn Fn(u32) -> Option<GlyphBox>,
    empty: &dyn Fn(u32) -> bool,
    k: Option<i32>,
) -> Option<Order> {
    let mut by = "before";
    let k = match k {
        Some(k) => k,
        None => {
            if let Some((k, _)) = by_letters(runs, empty) {
                by = "letters";
                k
            } else {
                let d = by_digits(uses, bx)?;
                by = "digits";
                d
            }
        }
    };
    if k == 0 {
        return Some(Order { k: 0, by, chars: None });
    }
    // the cap height: the capitals' and digits' tops
    let mut tops: Vec<i32> = uses.keys().filter(|&&gid| matches!(mac(gid, k), Some(c) if c.len() == 1 && (c.as_bytes()[0].is_ascii_uppercase() || c.as_bytes()[0].is_ascii_digit()))).map(|&gid| bx(gid).map(|b| b.y1).unwrap_or(0)).filter(|&v| v > 0).collect();
    tops.sort();
    let h = if tops.is_empty() { 700.0 } else { tops[tops.len() >> 1] as f64 };
    let mut chars: HashMap<u32, Option<String>> = HashMap::new();
    let mut anchor: BTreeMap<u32, i32> = BTreeMap::new(); // gid -> its shift, where sure
    let mut rest = vec![];
    for &gid in uses.keys() {
        if empty(gid) {
            chars.insert(gid, Some(" ".into()));
            continue;
        }
        let c = mac(gid, k);
        if is_alnum(c) {
            chars.insert(gid, c.map(String::from));
            anchor.insert(gid, k);
            continue;
        }
        let b = bx(gid);
        let cls = shape_of(b.as_ref(), h);
        if cls == "space" {
            chars.insert(gid, Some(" ".into()));
            continue;
        }
        if cls != "other" {
            // a mark of the Mac order near the shift with this shape; else (moved far off) the shape's own mark
            let mut best: Option<(&str, i32)> = None;
            for d in -4..=4 {
                if let Some(m) = mac(gid, k + d) {
                    if class_of(m) == cls && best.is_none_or(|(_, bd)| d.abs() < bd.abs()) {
                        best = Some((m, d));
                    }
                }
            }
            match best {
                Some((m, d)) => {
                    chars.insert(gid, Some(m.into()));
                    anchor.insert(gid, k + d);
                }
                None => {
                    chars.insert(gid, Some(class_char(cls).into()));
                }
            }
            continue;
        }
        rest.push(gid);
    }
    // any other mark: the shift of the sure glyphs either side of it, when they agree and it reads as such a mark there
    let sure: Vec<u32> = anchor.keys().copied().collect();
    for gid in rest {
        let (mut lo, mut hi) = (None, None);
        for &a in &sure {
            if a < gid {
                lo = Some(a);
            } else if a > gid && hi.is_none() {
                hi = Some(a);
            }
        }
        let mut ks: Vec<i32> = vec![];
        for a in [lo, hi].into_iter().flatten() {
            let kk = anchor[&a];
            if !ks.contains(&kk) {
                ks.push(kk);
            }
        }
        let cands: Vec<&str> = ks.iter().filter_map(|&kk| mac(gid, kk)).filter(|m| !is_alnum(Some(m)) && class_of(m) == "other").collect();
        chars.insert(gid, if ks.len() == 1 && cands.len() == 1 { Some(cands[0].into()) } else { None });
    }
    Some(Order { k, by, chars: Some(chars) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_letters_score_above_shifted_ones() {
        let (a, n) = letter_score("MECHANICAL FLOOR PLAN NEW WORK");
        let (b, _) = letter_score("O@QSH@K GKNNQ");
        assert!(n >= 24);
        assert!(a > b);
    }

    #[test]
    fn a_shift_is_proven_from_the_letters() {
        // the text "SUPPLY AIR DUCT SCHEDULE TO THE ROOMS ON THE PLAN" written one glyph on (k = +1)
        let text = "SUPPLY AIR DUCT SCHEDULE TO THE ROOMS ON THE PLAN AND THE NOTES";
        let gid_of = |c: char| STANDARD_MAC_CHARS.iter().position(|s| *s == c.to_string()).unwrap() as u32 - 1;
        let mut uses = BTreeMap::new();
        let mut runs = vec![];
        let mut run = vec![];
        for c in text.chars() {
            if c == ' ' {
                run.push(None);
                continue;
            }
            let g = gid_of(c);
            *uses.entry(g).or_insert(0) += 1;
            run.push(Some(g));
        }
        runs.push(run);
        let bx = |_g: u32| Some(GlyphBox { nc: 1, x0: 0, y0: 0, x1: 600, y1: 700 });
        let o = solve_order(&uses, &runs, &bx, &|_| false, None).expect("told");
        assert_eq!(o.k, 1);
        assert_eq!(o.by, "letters");
        let chars = o.chars.unwrap();
        assert_eq!(chars[&gid_of('S')].as_deref(), Some("S"));
    }

    #[test]
    fn too_little_text_tells_nothing() {
        let uses: BTreeMap<u32, usize> = [(40, 1)].into_iter().collect();
        let bx = |_g: u32| Some(GlyphBox { nc: 1, x0: 0, y0: 0, x1: 600, y1: 700 });
        assert!(solve_order(&uses, &[vec![Some(40)]], &bx, &|_| false, None).is_none());
    }
}
