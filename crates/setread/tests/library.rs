//! The glyph library on the made-up glyph set (glyph-set.pdf): its one glyph past the standard order with no name
//! reads as not read, with its fingerprint; taught by hand - or learned from "the same font installed here" (a made-up
//! font file built here from that very glyph, its Unicode cmap naming it) - it reads on every sheet, and the store
//! file reads back as the app writes it; forgotten, it reads as not read again.

use almosttakeoff_fonts::truetype::{read_font, simple_code_to_gid};
use almosttakeoff_fonts::{learn_glyphs, GlyphStore};
use almosttakeoff_pdfread::PdfSet;
use almosttakeoff_setread::read_set;
use std::path::Path;

fn glyph_set() -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/pdf/glyph-set.pdf")).unwrap()
}

/// A TrueType font of two glyphs: an empty one and `glyph` (bytes of a 'glyf' entry), U+03A3 -> glyph 1.
fn one_glyph_font(glyph: &[u8], upem: u16) -> Vec<u8> {
    let be16 = |v: u16| v.to_be_bytes().to_vec();
    let be32 = |v: u32| v.to_be_bytes().to_vec();
    let mut glyf = glyph.to_vec();
    while glyf.len() % 4 != 0 {
        glyf.push(0);
    }
    let loca = [be32(0), be32(0), be32(glyf.len() as u32)].concat();
    let mut head = vec![0u8; 54];
    head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5f0f_3cf5u32.to_be_bytes());
    head[18..20].copy_from_slice(&upem.to_be_bytes());
    head[50..52].copy_from_slice(&1i16.to_be_bytes()); // long offsets
    let maxp = [be32(0x0000_5000), be16(2)].concat();
    // cmap (3, 1) format 4: 0x03A3 -> 1, and the closing segment
    let seg = [(0x03a3u16, 0x03a3u16, 1u16.wrapping_sub(0x03a3)), (0xffff, 0xffff, 1)];
    let mut sub = vec![];
    sub.extend(be16(4));
    sub.extend(be16(16 + 8 * seg.len() as u16));
    sub.extend(be16(0));
    sub.extend(be16(2 * seg.len() as u16));
    sub.extend([be16(4), be16(1), be16(0)].concat());
    for s in seg {
        sub.extend(be16(s.1));
    }
    sub.extend(be16(0));
    for s in seg {
        sub.extend(be16(s.0));
    }
    for s in seg {
        sub.extend(be16(s.2));
    }
    for _ in seg {
        sub.extend(be16(0));
    }
    let cmap = [be16(0), be16(1), be16(3), be16(1), be32(12), sub].concat();
    let tables: Vec<(&[u8; 4], Vec<u8>)> = vec![(b"cmap", cmap), (b"glyf", glyf), (b"head", head), (b"loca", loca), (b"maxp", maxp)];
    let mut out = [be32(0x0001_0000), be16(tables.len() as u16), be16(64), be16(2), be16(16)].concat();
    let mut off = 12 + 16 * tables.len();
    let mut body = vec![];
    for (tag, t) in &tables {
        out.extend_from_slice(*tag);
        out.extend(be32(0));
        out.extend(be32(off as u32));
        out.extend(be32(t.len() as u32));
        let mut t = t.clone();
        while t.len() % 4 != 0 {
            t.push(0);
        }
        off += t.len();
        body.extend(t);
    }
    out.extend(body);
    out
}

#[test]
fn a_glyph_nothing_names_is_learned_taught_and_forgotten() {
    let bytes = glyph_set();
    let set = read_set(&bytes, None).unwrap();
    let p = &set.pages[0];
    let unknown: Vec<_> = p.pg.glyphs.iter().filter(|g| g.ch == "\u{fffd}").collect();
    assert_eq!(unknown.len(), 1, "the sigma: past the standard 258 glyphs, with no name");
    let g = unknown[0];
    let key = g.key.clone().expect("its fingerprint");
    assert!(key.len() == 8 && key.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(p.pg.fonts[&g.f].name, "AAAAAA+TestSans");

    // the same glyph in a font "installed here" that names it through its Unicode cmap
    let mut pdf = PdfSet::open(&bytes).unwrap();
    let (_, raw) = pdf.read_page(1).unwrap();
    let prog = read_font(raw[&g.f].program.as_deref().unwrap(), &almosttakeoff_fonts::tables::STANDARD_MAC_NAMES).unwrap();
    let code = g.c.as_ref().and_then(|v| v.as_u64()).unwrap() as u32;
    let gid = simple_code_to_gid(&prog).get(code).unwrap();
    let installed = one_glyph_font(prog.glyph_data(gid).unwrap(), prog.units_per_em as u16);
    let learned = learn_glyphs(&[key.as_str(), "ffffffff"], &[installed]);
    assert_eq!(learned.len(), 1);
    assert_eq!(learned[&key], "Σ");

    // into the store, kept in its file, read back as the app writes it
    let dir = std::env::temp_dir().join(format!("tk-reading-glyphs-{}", std::process::id()));
    let file = dir.join("glyphs.json");
    let mut lib = GlyphStore::open(&file);
    assert!(lib.is_empty(), "no file yet: an empty library");
    assert_eq!(lib.add(learned.iter().map(|(k, v)| (k.as_str(), v.as_str()))), 1);
    lib.save().unwrap();
    let lib = GlyphStore::open(&file);
    assert_eq!(lib.char_of(&key), Some("Σ"));
    let text = std::fs::read_to_string(&file).unwrap();
    let js: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(js[&key], "Σ", "the app's shape: fingerprint -> character");

    // read with the library: the glyph reads, and says the library read it
    let set2 = read_set(&bytes, Some(&lib)).unwrap();
    let p2 = &set2.pages[0];
    assert!(p2.pg.glyphs.iter().all(|g| g.ch != "\u{fffd}"));
    assert!(p2.lines.iter().any(|l| l.t == "Σ OA = OA 1 + OA 2"), "{:?}", p2.lines.iter().map(|l| &l.t).collect::<Vec<_>>());
    assert!(p2.pg.glyphs.iter().any(|g| g.lib.as_deref() == Some(key.as_str())));

    // taught wrong, by hand: the hand's character reads; forgotten: not read again
    let mut lib = GlyphStore::open(&file);
    assert_eq!(lib.add([(key.as_str(), "S")]), 1);
    let set3 = read_set(&bytes, Some(&lib)).unwrap();
    assert!(set3.pages[0].lines.iter().any(|l| l.t == "S OA = OA 1 + OA 2"));
    assert_eq!(lib.remove([key.as_str()]), 1);
    lib.save().unwrap();
    let lib = GlyphStore::open(&file);
    let set4 = read_set(&bytes, Some(&lib)).unwrap();
    assert_eq!(set4.pages[0].pg.glyphs.iter().filter(|g| g.ch == "\u{fffd}").count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
