//! Which system (supply, return, exhaust...) each duct run belongs to (systems.js), decided down the tree of taps,
//! main to branch - a branch off a main IS the main's system unless its own label says otherwise - and a plan view's
//! runs settled (exports.js settlePlan): a runout's neck and a VAV box's inlet filled from the schedules, pieces inside
//! fittings, runs turned to start at their source, VAV inlets and outlets, systems, ids.
//!
//! Evidence for one run, strongest first: label > vav > main (up its chain of taps) > device (scheduled service) > tag
//! (the device tag's own letters) > tree (a vote over its tree: devices 2, carried 1; no vote when the runner-up has
//! 3/4 of the winner or more) > carried > symbol > default. Flags, not caps: only two LABELLED systems meeting at a tap
//! are capped.

pub mod settle;

pub use settle::{bind_near_devices, faces_unit, neck_size, settle_plan, turns_into, Settled, SettledRun};

use almosttakeoff_ducts::graph::Link;
use regex::Regex;
use std::collections::HashMap;

/// A system in words.
pub fn sys_word(s: &str) -> &str {
    match s {
        "SA" => "supply",
        "RA" => "return",
        "EA" => "exhaust",
        "TA" => "transfer",
        "OA" => "outside air",
        "" => "?",
        s => s,
    }
}

/// How much a kind of evidence weighs in a tree's vote.
pub fn weight(how: &str) -> f64 {
    match how {
        "device" | "tag" => 2.0,
        "carried" | "symbol" => 1.0,
        _ => 2.0,
    }
}

/// An air device tag's system by its own letters (S, SD, SG, SR, CD, LD supply; R, RG, RR, RD return; E, EG, ER, EX
/// exhaust; T, TG, TR transfer - with a number after), for a tag no schedule line matches.
pub fn sys_of_tag(letter: &str) -> Option<&'static str> {
    let t = letter.to_uppercase();
    let of = |pre: &str| Regex::new(&format!(r"^(?:{pre})(?:-?\d+[A-Z]?(?:-\d+[A-Z]?)?)?$")).unwrap().is_match(&t);
    if of("S|SD|SG|SR|CD|LD") {
        Some("SA")
    } else if of("R|RG|RR|RD") {
        Some("RA")
    } else if of("E|EG|ER|EX") {
        Some("EA")
    } else if of("T|TG|TR") {
        Some("TA")
    } else {
        None
    }
}

/// What a run's air device says of its system: the system, and how it is known ('device', 'tag', 'symbol').
#[derive(Clone, Debug, PartialEq)]
pub struct DevSys {
    pub sys: String,
    pub how: String,
    pub tag: Option<String>,
}

/// Why a run has its system.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SysWhy {
    /// 'label', 'vav', 'main', 'device', 'tag', 'tree', 'carried', 'symbol', 'default'.
    pub from: String,
    pub main_how: Option<String>,
}

/// A run as assignSystems reads and writes it.
#[derive(Clone, Debug, Default)]
pub struct SysRun {
    /// Its own label's system.
    pub sys_l: Option<String>,
    /// What was carried onto it.
    pub sys_c: Option<String>,
    pub start_l: Option<Link>,
    pub end_l: Option<Link>,
    /// Its stretches.
    pub stretches: Vec<usize>,
    pub sys: Option<String>,
    pub sys_strong: Option<String>,
    pub sys_main: Option<usize>,
    pub sys_why: SysWhy,
    pub sys_flags: Vec<String>,
    /// The run it taps into.
    pub parent: Option<usize>,
    pub cross_sys: bool,
}

fn dev_says(d: &DevSys) -> String {
    match d.how.as_str() {
        "device" => format!("its air device is scheduled {}", sys_word(&d.sys)),
        "tag" => format!("its device's tag{} reads {}", d.tag.as_ref().map(|t| format!(" ({t})")).unwrap_or_default(), sys_word(&d.sys)),
        _ => format!("its device's symbol reads {}", sys_word(&d.sys)),
    }
}

fn tap_parent(l: Option<&Link>, run_of_stretch: &HashMap<usize, usize>) -> Option<usize> {
    let l = l?;
    if l.kind != "tap" {
        return None;
    }
    run_of_stretch.get(&l.stretch?).copied()
}

/// Assigns each run its system (runs mutated: sys, sys_strong, sys_why, sys_flags, parent, sys_main; an end tapping
/// a main labelled for another system is capped). dev_sys(i): the air device at run i's end; vav_like(i): run i is a
/// VAV box's inlet or outlet.
pub fn assign_systems(runs: &mut [SysRun], run_of_stretch: &HashMap<usize, usize>, dev_sys: &dyn Fn(usize) -> Option<DevSys>, vav_like: &dyn Fn(usize) -> bool) {
    let n = runs.len();
    for i in 0..n {
        let r = &runs[i];
        let l = if r.start_l.as_ref().is_some_and(|l| l.kind == "tap") {
            r.start_l.as_ref()
        } else if r.end_l.as_ref().is_some_and(|l| l.kind == "tap") {
            r.end_l.as_ref()
        } else {
            None
        };
        let p = tap_parent(l, run_of_stretch);
        runs[i].parent = p.filter(|&p| p != i);
    }
    struct Own {
        label: Option<String>,
        vav: bool,
        dev: Option<DevSys>,
        carried: Option<String>,
    }
    let own: Vec<Own> = (0..n).map(|i| Own { label: runs[i].sys_l.clone(), vav: vav_like(i), dev: dev_sys(i).filter(|d| !d.sys.is_empty()), carried: runs[i].sys_c.clone() }).collect();
    let main_of = |runs: &[SysRun], r: usize| -> Option<(usize, String, &'static str)> {
        let mut q = runs[r].parent;
        let mut seen = vec![r];
        let mut guard = 0;
        while let Some(qi) = q {
            if guard >= 30 || seen.contains(&qi) {
                break;
            }
            guard += 1;
            seen.push(qi);
            let o = &own[qi];
            if let Some(l) = &o.label {
                return Some((qi, l.clone(), "label"));
            }
            if o.vav {
                return Some((qi, "SA".into(), "vav"));
            }
            q = runs[qi].parent;
        }
        None
    };
    let root_of = |runs: &[SysRun], r: usize| -> usize {
        let mut q = r;
        let mut guard = 0;
        let mut seen = vec![];
        while let Some(p) = runs[q].parent {
            if guard >= 30 || seen.contains(&q) {
                break;
            }
            guard += 1;
            seen.push(q);
            q = p;
        }
        q
    };
    // the trees: each root's runs and the vote of their weaker evidence (systems in the order first voted)
    let mut trees: HashMap<usize, (usize, Vec<(String, f64)>)> = HashMap::new();
    for i in 0..n {
        let root = root_of(runs, i);
        let t = trees.entry(root).or_insert((0, vec![]));
        t.0 += 1;
        let mut vote = |s: &str, w: f64| match t.1.iter_mut().find(|e| e.0 == s) {
            Some(e) => e.1 += w,
            None => t.1.push((s.to_string(), w)),
        };
        if let Some(d) = &own[i].dev {
            vote(&d.sys, weight(&d.how));
        }
        if let Some(c) = &own[i].carried {
            vote(c, 1.0);
        }
    }
    let tree_sys = |runs: &[SysRun], r: usize| -> Option<(String, f64, Option<(String, f64)>, usize)> {
        let t = &trees[&root_of(runs, r)];
        let mut sorted = t.1.clone();
        sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
        let first = sorted.first()?.clone();
        Some((first.0, first.1, sorted.get(1).cloned(), t.0))
    };
    for i in 0..n {
        let o = &own[i];
        let mut flags = vec![];
        let (sys, from): (String, &str);
        let (mut main, mut strong): (Option<(usize, String, &str)>, bool) = (None, false);
        if let Some(l) = &o.label {
            sys = l.clone();
            from = "label";
            strong = true;
        } else if o.vav {
            sys = "SA".into();
            from = "vav";
            strong = true;
        } else {
            main = main_of(runs, i);
            if let Some((_, msys, _)) = &main {
                sys = msys.clone();
                from = "main";
                strong = true;
                if let Some(d) = o.dev.as_ref().filter(|d| d.sys != sys) {
                    flags.push(if d.how == "symbol" { format!("{}; it branches off {{main}}, {}", dev_says(d), sys_word(&sys)) } else { format!("{}; it branches off {{main}}, {}: check the tap", dev_says(d), sys_word(&sys)) });
                } else if let Some(c) = o.carried.as_ref().filter(|c| **c != sys) {
                    flags.push(format!("a neighbor carried {}; it branches off {{main}}, {}", sys_word(c), sys_word(&sys)));
                }
            } else if let Some(d) = o.dev.as_ref().filter(|d| d.how == "device" || d.how == "tag") {
                sys = d.sys.clone();
                from = if d.how == "device" { "device" } else { "tag" };
                strong = true;
            } else {
                let t = tree_sys(runs, i);
                let close_call = t.as_ref().is_some_and(|t| t.2.as_ref().is_some_and(|nx| nx.1 >= 0.75 * t.1));
                match &t {
                    Some(t) if t.3 > 1 && t.1 > 0.0 && !close_call => {
                        sys = t.0.clone();
                        from = "tree";
                        strong = t.1 >= 2.0;
                        if let Some(d) = o.dev.as_ref().filter(|d| d.sys != sys) {
                            flags.push(format!("{}; its tree is {}", dev_says(d), sys_word(&sys)));
                        }
                        if let Some(c) = o.carried.as_ref().filter(|c| **c != sys) {
                            flags.push(format!("a neighbor carried {}; its tree is {}", sys_word(c), sys_word(&sys)));
                        }
                    }
                    _ => {
                        if let Some(c) = &o.carried {
                            sys = c.clone();
                            from = "carried";
                        } else if let Some(d) = &o.dev {
                            sys = d.sys.clone();
                            from = "symbol";
                        } else {
                            sys = "SA".into();
                            from = "default";
                        }
                        if let Some(t) = &t {
                            if close_call && t.3 > 1 {
                                let nx = t.2.as_ref().unwrap();
                                let tail = match from {
                                    "carried" => format!("a neighbor carried {}", sys_word(&sys)),
                                    "symbol" => format!("its device's symbol reads {}", sys_word(&sys)),
                                    _ => format!("it is {} by default", sys_word(&sys)),
                                };
                                flags.push(format!("its tree's system is a close call ({} {} to {} {}); {tail}", sys_word(&t.0), fmt(t.1), sys_word(&nx.0), fmt(nx.1)));
                            }
                        }
                    }
                }
            }
        }
        let r = &mut runs[i];
        r.sys_strong = strong.then(|| sys.clone());
        r.sys = Some(sys);
        r.sys_main = main.as_ref().map(|m| m.0);
        r.sys_why = SysWhy { from: from.into(), main_how: main.map(|m| m.2.to_string()) };
        r.sys_flags = flags;
    }
    // two runs each LABELLED for another system meeting at a tap: a join the reading got wrong - capped, to check
    for i in 0..n {
        for side in 0..2 {
            let l = if side == 0 { runs[i].start_l.clone() } else { runs[i].end_l.clone() };
            let Some(p) = tap_parent(l.as_ref(), run_of_stretch) else { continue };
            if p == i {
                continue;
            }
            if let (Some(a), Some(b)) = (&own[i].label, &own[p].label) {
                if a != b {
                    let mut c = l.unwrap();
                    c.kind = "cap".into();
                    c.cross_sys = true;
                    c.cross_run = Some(p);
                    if side == 0 {
                        runs[i].start_l = Some(c);
                    } else {
                        runs[i].end_l = Some(c);
                    }
                    runs[i].cross_sys = true;
                }
            }
        }
    }
}

fn fmt(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// The validator over settled runs: every branch tapped into a main carries the main's system unless labelled
/// otherwise -> (run, parent, got, expected, why) for each that does not.
pub fn system_conflicts(runs: &[SysRun]) -> Vec<(usize, usize, String, String, String)> {
    let mut out = vec![];
    for (i, r) in runs.iter().enumerate() {
        let Some(p) = r.parent else { continue };
        let ps = &runs[p].sys;
        if ps.is_none() || r.sys == *ps {
            continue;
        }
        if r.sys_why.from == "label" || r.sys_why.from == "vav" {
            continue;
        }
        out.push((i, p, r.sys.clone().unwrap_or_default(), ps.clone().unwrap_or_default(), r.sys_why.from.clone()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use almosttakeoff_ducts::graph::End;

    fn run(i: usize, sys_l: Option<&str>, sys_c: Option<&str>) -> SysRun {
        SysRun { sys_l: sys_l.map(String::from), sys_c: sys_c.map(String::from), stretches: vec![i * 10], ..Default::default() }
    }
    fn tap(main: &SysRun) -> Option<Link> {
        let mut l = Link::new("tap", End { s: 0, w: 'a', p: [0.0, 0.0], out: [1.0, 0.0], d: 1.0 }, None, [0.0, 0.0]);
        l.stretch = Some(main.stretches[0]);
        Some(l)
    }
    fn set_up(runs: &mut [SysRun], dev: &HashMap<usize, DevSys>, vav: &[usize]) {
        let mut ros = HashMap::new();
        for (i, r) in runs.iter().enumerate() {
            for &s in &r.stretches {
                ros.insert(s, i);
            }
        }
        assign_systems(runs, &ros, &|i| dev.get(&i).cloned(), &|i| vav.contains(&i));
    }
    fn dev(sys: &str, how: &str) -> DevSys {
        DevSys { sys: sys.into(), how: how.into(), tag: None }
    }

    #[test]
    fn a_branch_off_a_labelled_return_main_is_return_flagged_not_capped() {
        let main = run(1, Some("RA"), None);
        let mut branch = run(2, None, Some("EA"));
        branch.start_l = tap(&main);
        let mut runs = vec![main, branch];
        set_up(&mut runs, &HashMap::from([(1, dev("EA", "device"))]), &[]);
        let b = &runs[1];
        assert_eq!(b.sys.as_deref(), Some("RA"));
        assert_eq!(b.sys_why.from, "main");
        assert_eq!(b.sys_main, Some(0));
        assert_eq!(b.start_l.as_ref().unwrap().kind, "tap", "the tap stays");
        assert!(!b.cross_sys);
        let f = b.sys_flags.join(" ");
        assert!(f.contains("scheduled exhaust") && f.contains("check the tap"), "{f}");
        assert_eq!(b.sys_strong.as_deref(), Some("RA"));
        assert!(system_conflicts(&runs).is_empty());
    }

    #[test]
    fn a_branch_two_taps_down_takes_the_labelled_main_at_the_top() {
        let main = run(1, Some("RA"), None);
        let mut mid = run(2, None, None);
        mid.start_l = tap(&main);
        let mut leaf = run(3, None, None);
        leaf.end_l = tap(&mid);
        let mut runs = vec![main, mid, leaf];
        set_up(&mut runs, &HashMap::new(), &[]);
        assert_eq!(runs[1].sys.as_deref(), Some("RA"));
        assert_eq!(runs[2].sys.as_deref(), Some("RA"));
        assert_eq!(runs[2].sys_main, Some(0));
    }

    #[test]
    fn two_labelled_systems_meeting_at_a_tap_are_capped() {
        let main = run(1, Some("SA"), None);
        let mut riser = run(2, Some("RA"), None);
        riser.start_l = tap(&main);
        let mut runs = vec![main, riser];
        set_up(&mut runs, &HashMap::new(), &[]);
        assert_eq!(runs[1].sys.as_deref(), Some("RA"));
        assert_eq!(runs[1].sys_why.from, "label");
        assert_eq!(runs[1].start_l.as_ref().unwrap().kind, "cap");
        assert!(runs[1].cross_sys);
    }

    #[test]
    fn with_no_label_the_device_decides_else_the_symbol_weakly() {
        let mut runs = vec![run(1, None, None)];
        set_up(&mut runs, &HashMap::from([(0, dev("EA", "device"))]), &[]);
        assert_eq!((runs[0].sys.as_deref(), runs[0].sys_why.from.as_str(), runs[0].sys_strong.as_deref()), (Some("EA"), "device", Some("EA")));
        let mut runs = vec![run(1, None, None)];
        set_up(&mut runs, &HashMap::from([(0, dev("RA", "symbol"))]), &[]);
        assert_eq!((runs[0].sys.as_deref(), runs[0].sys_why.from.as_str(), runs[0].sys_strong.clone()), (Some("RA"), "symbol", None));
    }

    #[test]
    fn a_close_call_tree_decides_nothing() {
        // a tree of supply 2 (two symbols) and return 2 (two carried): a close call - each run keeps its own evidence
        let main = run(1, None, Some("RA"));
        let mut a = run(2, None, None);
        a.start_l = tap(&main);
        let mut b = run(3, None, Some("RA"));
        b.start_l = tap(&main);
        let mut c = run(4, None, None);
        c.start_l = tap(&main);
        let mut runs = vec![main, a, b, c];
        set_up(&mut runs, &HashMap::from([(1, dev("SA", "symbol")), (3, dev("SA", "symbol"))]), &[]);
        assert_eq!(runs[1].sys.as_deref(), Some("SA"), "its own symbol, not the tree's");
        assert!(runs[1].sys_flags.join(" ").contains("close call"));
        assert_eq!(runs[0].sys_why.from, "carried");
    }

    #[test]
    fn a_tags_own_letters_name_its_system() {
        assert_eq!(sys_of_tag("S3"), Some("SA"));
        assert_eq!(sys_of_tag("RG-1"), Some("RA"));
        assert_eq!(sys_of_tag("E1A"), Some("EA"));
        assert_eq!(sys_of_tag("S2-4"), Some("SA"));
        assert_eq!(sys_of_tag("TG"), Some("TA"));
        assert_eq!(sys_of_tag("A"), None);
        assert_eq!(sys_of_tag("VAV-1"), None);
    }
}
