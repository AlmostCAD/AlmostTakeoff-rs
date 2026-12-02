//! Reads a drawing set and prints its sheet index and schedules (a quick look at what the reading layer reads).
//!
//!   cargo run -p almosttakeoff-setread --example read-set -- set.pdf [--json]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(path) = args.get(1) else {
        eprintln!("usage: read-set <set.pdf> [--json]");
        std::process::exit(2);
    };
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let set = almosttakeoff_setread::read_set(&bytes, None).unwrap_or_else(|e| panic!("{e}"));
    if args.iter().any(|a| a == "--json") {
        let pages: Vec<_> = set.pages.iter().map(|p| serde_json::json!({ "n": p.n, "sheet": p.sheet, "fonts": p.fonts, "words": p.words.iter().map(|w| &w.t).collect::<Vec<_>>() })).collect();
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "pages": pages, "schedules": set.schedules })).unwrap());
        return;
    }
    for p in &set.pages {
        let unknown = p.pg.glyphs.iter().filter(|g| g.ch == "\u{fffd}").count();
        println!("p{} {:<8} {:<10} {}  ({} glyphs, {} unread, {} segments)", p.n, p.sheet.number, p.sheet.kind, p.sheet.title, p.pg.glyphs.len(), unknown, p.pg.segs.len());
        for v in &p.sheet.views {
            println!("      view: {} @ {}", v.title, if v.scale.is_empty() { "-" } else { &v.scale });
        }
    }
    for s in &set.schedules {
        println!("{} ({}, p{} {}): {} rows", s.title, s.kind, s.page, s.sheet, s.rows.len());
        for r in &s.rows {
            println!("   {:<10} {:?}{}", r.tag, r.cells, if r.flags.is_empty() { String::new() } else { format!("  CHECK: {}", r.flags.join("; ")) });
        }
    }
}
