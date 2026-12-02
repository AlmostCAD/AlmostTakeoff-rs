//! Air device tags on made-up words and lines (the JS engine's test/jdtakeoff-tags.test.mjs in Rust): a type over a
//! bar over its cfm with its leader, TYP. OF 6, a unit's tag and unlisted types; a type in an oval of chords; cfm
//! labels with no type and their reach; a cfm under a face size and type, TYPICAL OF n, a fan's or an open end's cfm.
use almosttakeoff_geom::SegIndex;
use almosttakeoff_model::{Line, Path, Seg, Word};
use almosttakeoff_plan::tags::{find_cfm_labels, find_type_tags, link_tags};
use almosttakeoff_plan::Device;
use std::collections::HashSet;

const S: f64 = 9.0;

fn word(t: &str, x: f64, y: f64) -> Word {
    let n = t.chars().count() as f64;
    Word { t: t.into(), x0: x, y0: y, x1: x + 0.6 * S * n, y1: y + S, cx: x + 0.3 * S * n, cy: y + S / 2.0, size: S, ..Default::default() }
}
fn line_of(w: &Word, words: Vec<usize>) -> Line {
    Line { t: w.t.clone(), words, x0: w.x0, y0: w.y0, x1: w.x1, y1: w.y1, cx: w.cx, cy: w.cy, size: w.size, ..Default::default() }
}
fn set(v: &[&str]) -> HashSet<String> {
    v.iter().map(|s| s.to_string()).collect()
}

struct Ctx {
    segs: Vec<Seg>,
    paths: Vec<Path>,
    words: Vec<Word>,
}
impl Ctx {
    fn tag(&mut self, t: &str, cfm: &str, x: f64, y: f64, to: Option<[f64; 2]>) {
        let (w, n) = (word(t, x, y), word(cfm, x + 2.0, y - 11.0));
        self.paths.push(Path { w: 1.7, ..Default::default() });
        self.segs.push(Seg::with_path(w.x0 - 1.0, y - 1.5, w.x1 + 1.0, y - 1.5, self.paths.len() - 1));
        if let Some(to) = to {
            self.paths.push(Path { w: 0.5, ..Default::default() });
            let p = self.paths.len() - 1;
            self.segs.push(Seg::with_path(w.x0 - 3.0, y + 4.0, w.x0 - 14.0, y + 4.0, p));
            self.segs.push(Seg::with_path(w.x0 - 14.0, y + 4.0, to[0], to[1], p));
        }
        self.words.push(w);
        self.words.push(n);
    }
}

#[test]
fn a_type_over_a_bar_over_its_cfm_with_typ_of_6_and_no_units_or_unlisted_shapes() {
    let mut c = Ctx { segs: vec![], paths: vec![], words: vec![] };
    c.tag("K2-2", "185", 500.0, 500.0, Some([420.0, 470.0]));
    c.tag("K2-7", "240", 800.0, 500.0, Some([760.0, 440.0]));
    let mut typ = word("(TYP.OF", 735.0, 500.0);
    typ.t = "(TYP.OF 6)".into();
    c.words.push(typ.clone());
    c.tag("VAV-9", "1150", 500.0, 300.0, Some([450.0, 280.0]));
    c.tag("X4-1", "410", 800.0, 300.0, None);
    c.tag("XQ-7", "90", 1100.0, 300.0, None);
    c.words.push(word("12\"", 300.0, 700.0));
    c.words.push(word("SA", 330.0, 700.0));
    let index = SegIndex::new(&c.segs);
    let lines = vec![line_of(&typ, vec![])];
    let letters = ["K2-1", "K2-2", "K2-7", "X4-2", "R5-1"];
    let order: Vec<String> = letters.iter().map(|s| s.to_string()).collect();
    let tags = find_type_tags(&c.words, &c.segs, &index, &set(&letters), &order, None, &HashSet::new(), Some(&c.paths), Some(&lines));
    let got: Vec<(String, Option<f64>, usize, bool)> = tags.iter().map(|t| (t.letter.clone(), t.cfm, t.typ, t.unknown_type)).collect();
    assert_eq!(got, vec![("K2-2".into(), Some(185.0), 1, false), ("K2-7".into(), Some(240.0), 6, false), ("X4-1".into(), Some(410.0), 1, true)]);
    assert_eq!(tags[0].leader, Some([420.0, 470.0]), "the leader followed to its far end");
    assert_eq!(tags[2].leader, None);
    let loose = find_type_tags(&c.words, &c.segs, &index, &HashSet::new(), &[], None, &HashSet::new(), Some(&c.paths), Some(&lines));
    let mut l: Vec<String> = loose.iter().map(|t| t.letter.clone()).collect();
    l.sort();
    assert_eq!(l, vec!["K2-2", "K2-7", "X4-1", "XQ-7"], "with no schedule: any type written so, not a unit's tag");
}

#[test]
fn a_type_in_an_oval_of_chords_with_its_cfm_under_it() {
    let (w, n) = (word("S5", 500.0, 500.0), word("230", 498.0, 488.0));
    let (mut segs, mut paths) = (vec![], vec![]);
    let (cx, cy, rx, ry) = (w.cx, w.cy, 11.0, 8.0);
    for k in 0..20 {
        let (a, b) = ((k as f64 / 20.0) * std::f64::consts::TAU, ((k + 1) as f64 / 20.0) * std::f64::consts::TAU);
        paths.push(Path { w: 0.24, ..Default::default() });
        segs.push(Seg::with_path(cx + rx * a.cos(), cy + ry * a.sin(), cx + rx * b.cos(), cy + ry * b.sin(), paths.len() - 1));
    }
    let words = vec![w, n, word("S3", 700.0, 500.0), word("300", 698.0, 488.0)];
    let letters = ["S1", "S5", "S3"];
    let order: Vec<String> = letters.iter().map(|s| s.to_string()).collect();
    let tags = find_type_tags(&words, &segs, &SegIndex::new(&segs), &set(&letters), &order, None, &HashSet::new(), Some(&paths), None);
    assert_eq!(tags.iter().map(|t| (t.letter.as_str(), t.cfm, t.style.as_deref())).collect::<Vec<_>>(), vec![("S5", Some(230.0), Some("oval"))]);
    assert_eq!(tags[0].leader, None, "no line leaves the oval");
}

#[test]
fn cfm_labels_with_no_type_take_the_device_beside_them_within_their_reach() {
    let (w1, c1, w2, c2) = (word("135", 300.0, 520.0), word("CFM", 300.0, 508.0), word("615", 600.0, 520.0), word("CFM", 625.0, 520.0));
    let words = vec![w1.clone(), c1.clone(), w2.clone(), c2.clone()];
    let l1 = line_of(&c1, vec![1]);
    let mut l2 = line_of(&w2, vec![2, 3]);
    l2.t = "615 CFM".into();
    l2.x1 = c2.x1;
    l2.cx = (w2.x0 + c2.x1) / 2.0;
    let l3 = line_of(&w1, vec![0]);
    let mut labels = find_cfm_labels(&words, &[l1, l2, l3], &HashSet::new(), None, &HashSet::new(), 4.0);
    assert_eq!(labels.iter().map(|t| (t.cfm, t.style.as_deref(), t.letter.as_str())).collect::<Vec<_>>(), vec![(Some(135.0), Some("cfm"), ""), (Some(615.0), Some("cfm"), "")]);
    let dev = |cx: f64, cy: f64| Device { cx, cy, x0: cx - 9.0, y0: cy - 9.0, x1: cx + 9.0, y1: cy + 9.0, w: 18.0, h: 18.0, diag: "x".into(), ..Default::default() };
    let mut devices = vec![dev(318.0, 502.0), dev(681.0, 520.0)];
    link_tags(&mut labels, &mut devices, &[], Some(9.0));
    assert_eq!(devices[0].cfm, Some(135.0));
    assert_eq!(devices[1].cfm, None, "a cfm label reaches only so far");
    assert_eq!(labels[1].flags, vec!["no device found for this tag".to_string()]);
}

#[test]
fn a_cfm_under_a_face_size_and_type_is_that_type_and_a_units_or_open_ends_cfm_is_none() {
    let texts = [("18X14 SR", 100.0, 512.0), ("1650 CFM", 100.0, 500.0), ("TYPICAL OF", 100.0, 488.0), ("EF-6", 400.0, 512.0), ("2800 CFM", 400.0, 500.0), ("VU-7 (E)", 700.0, 512.0), ("5200 CFM", 700.0, 500.0), ("14\"x6\" OA OED", 1000.0, 512.0), ("180 CFM", 1000.0, 500.0), ("615 CFM", 1300.0, 500.0)];
    let mut words = vec![];
    let mut lines = vec![];
    for (t, x, y) in texts {
        let w = word(t, x, y);
        lines.push(line_of(&w, vec![words.len()]));
        words.push(w);
    }
    words.push(word("3.", 100.0 + 0.6 * S * 10.0 + 3.0, 488.0));
    let labels = find_cfm_labels(&words, &lines, &set(&["SR", "RG"]), None, &HashSet::new(), 4.0);
    assert_eq!(labels.iter().map(|t| (t.letter.as_str(), t.cfm, t.typ)).collect::<Vec<_>>(), vec![("SR", Some(1650.0), 3), ("", Some(615.0), 1)]);
    assert_eq!(labels[0].face_in, Some([18.0, 14.0]));
}
