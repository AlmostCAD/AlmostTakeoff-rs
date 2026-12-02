//! AlmostTakeoff's command line: the `almosttakeoff` tool on the new engine.
//!
//!   almosttakeoff-cli run <set> '<json request>' [--automation-read-root DIR]... [--automation-write-root DIR]...
//!       opens the set, answers the request (one { "action": ... } or a list of them), one JSON answer a line; the
//!       review is kept beside the set. The roots default to the set's folder.
//!   almosttakeoff-cli mcp --automation-read-root DIR --automation-write-root DIR
//!       an MCP server over stdio offering the `almosttakeoff` tool (the same name, arguments and answers as
//!       AlmostCAD's): it refuses to start without both roots, and refuses every file outside them.

mod mcp;

use almosttakeoff_review::{Automation, Roots};
use serde_json::{json, Value};
use std::path::PathBuf;

const USAGE: &str = "usage:\n  almosttakeoff-cli run <set> '<json request>' [--automation-read-root DIR]... [--automation-write-root DIR]... [--glyph-library glyphs.json]\n  almosttakeoff-cli mcp --automation-read-root DIR --automation-write-root DIR [--glyph-library glyphs.json]";

/// The words and the roots given on the command line.
struct Args {
    words: Vec<String>,
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
    /// The glyph library the sets are read through (the app's glyphs.json; it is only read here).
    library: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args { words: vec![], read: vec![], write: vec![], library: None };
    let mut i = 0;
    while i < args.len() {
        let w = &args[i];
        let (flag, val) = match w.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (w.clone(), None),
        };
        match flag.as_str() {
            "--glyph-library" => {
                a.library = Some(match val {
                    Some(v) => v.into(),
                    None => {
                        i += 1;
                        args.get(i).cloned().ok_or("--glyph-library needs the library file (glyphs.json)")?.into()
                    }
                });
            }
            "--automation-read-root" | "--automation-write-root" => {
                let v = match val {
                    Some(v) => v,
                    None => {
                        i += 1;
                        args.get(i).cloned().ok_or_else(|| format!("{flag} needs a folder"))?
                    }
                };
                if flag == "--automation-read-root" { a.read.push(v.into()) } else { a.write.push(v.into()) }
            }
            f if f.starts_with("--") => return Err(format!("unknown option {f}")),
            _ => a.words.push(w.clone()),
        }
        i += 1;
    }
    Ok(a)
}

/// The sets read through the glyph library given (an AI only reads it: a character is the person's to teach).
fn with_library(auto: Automation, lib: &Option<PathBuf>) -> Automation {
    match lib {
        Some(p) => auto.with_library(almosttakeoff_fonts::GlyphStore::open(p)),
        None => auto,
    }
}

fn run(a: Args) -> i32 {
    let (Some(set), Some(req)) = (a.words.get(1), a.words.get(2)) else {
        eprintln!("{USAGE}");
        return 2;
    };
    let set_path = PathBuf::from(set);
    let set_path = std::fs::canonicalize(&set_path).unwrap_or(set_path);
    let folder = set_path.parent().map(PathBuf::from).unwrap_or_default();
    let read = if a.read.is_empty() { vec![folder.clone()] } else { a.read };
    let write = if a.write.is_empty() { vec![folder] } else { a.write };
    let roots = match Roots::new(&read, &write) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let requests: Vec<Value> = match serde_json::from_str::<Value>(req) {
        Ok(Value::Array(a)) => a,
        Ok(v @ Value::Object(_)) => vec![v],
        _ => {
            eprintln!("the request is a JSON object ({{\"action\": \"to_check\"}}) or a list of them");
            return 2;
        }
    };
    let mut auto = with_library(Automation::new(Some(roots)), &a.library);
    let mut code = 0;
    if let Err(e) = auto.open_now(&set_path.to_string_lossy()) {
        println!("{}", json!({ "ok": false, "error": e }));
        return 1;
    }
    for r in requests {
        let answer = match auto.call(&r) {
            Ok(result) => json!({ "ok": true, "result": result }),
            Err(error) => {
                code = 1;
                json!({ "ok": false, "error": error })
            }
        };
        println!("{answer}");
    }
    code
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a = match parse(&args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            std::process::exit(2);
        }
    };
    let code = match a.words.first().map(String::as_str) {
        Some("run") => run(a),
        Some("mcp") => {
            if a.read.is_empty() || a.write.is_empty() {
                eprintln!("almosttakeoff-cli mcp refuses to start without --automation-read-root and --automation-write-root: an AI reads and writes files only inside the folders given.");
                std::process::exit(2);
            }
            match Roots::new(&a.read, &a.write) {
                Ok(r) => mcp::serve(with_library(Automation::new(Some(r)), &a.library), std::io::stdin().lock(), std::io::stdout().lock()),
                Err(e) => {
                    eprintln!("{e}");
                    2
                }
            }
        }
        _ => {
            eprintln!("{USAGE}");
            2
        }
    };
    std::process::exit(code);
}
